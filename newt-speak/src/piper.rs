//! The `piper` backend: one Piper process that stays loaded, streaming into one player.
//!
//! Loading a Piper voice takes about half a second, and turning a whole paragraph into a WAV
//! before playing it takes seconds more. Here Piper runs once with `--output_raw`, reads one
//! sentence per line on stdin and writes audio as soon as each sentence is ready; a thread
//! copies that audio into `pw-play` (or `aplay`). A short announcement then starts in about a
//! tenth of a second.
//!
//! Raw audio has no sentence boundaries, so a sentence can't be cut off while the pair keeps
//! running. A new sentence that arrives while the last one is still being spoken kills both
//! processes and starts fresh, which costs one voice load. After `piper-unload-after-secs` of
//! silence the pair is stopped to free its memory; the next sentence loads the voice again.

use std::env;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use niri_config::Speech;

use crate::speaker::{remove_record, write_record, Speaker};
use crate::ssip::Priority;

/// Speech that arrives this soon after the audio is expected to end still counts as busy,
/// covering the player's own buffer.
const PLAYER_LATENCY: Duration = Duration::from_millis(200);
/// A sentence that produces no audio for this long is treated as finished.
const STUCK: Duration = Duration::from_secs(5);

pub struct PiperSpeaker {
    voice: Option<PathBuf>,
    rate: i32,
    volume: i32,
    unload_after: Option<Duration>,
    running: Option<Running>,
    /// So a missing voice is reported once, not on every sentence.
    warned: bool,
}

/// The loaded Piper and its player.
struct Running {
    piper: Child,
    player: Child,
    stdin: ChildStdin,
    clock: Arc<Mutex<Clock>>,
    /// What this speaker wrote to the pid file, for `newt-speak stop`.
    record: Option<String>,
    started: Instant,
}

/// What the copying thread knows about the audio.
#[derive(Debug)]
struct Clock {
    bytes_per_sec: f64,
    /// When the audio handed to the player so far is expected to finish.
    end: Option<Instant>,
    /// When the last sentence was sent, if no audio has come back for it yet.
    waiting_since: Option<Instant>,
    /// Piper or the player has gone away.
    dead: bool,
}

impl Clock {
    fn new(bytes_per_sec: f64) -> Self {
        Self {
            bytes_per_sec,
            end: None,
            waiting_since: None,
            dead: false,
        }
    }

    /// Records `bytes` of audio handed to the player at `now`.
    fn played(&mut self, bytes: usize, now: Instant) {
        self.waiting_since = None;
        let secs = bytes as f64 / self.bytes_per_sec;
        let from = self.end.map_or(now, |end| end.max(now));
        self.end = Some(from + Duration::from_secs_f64(secs));
    }

    /// Whether a sentence is still being made or played at `now`.
    fn busy(&self, now: Instant) -> bool {
        if let Some(since) = self.waiting_since {
            if now.saturating_duration_since(since) < STUCK {
                return true;
            }
        }
        self.end.is_some_and(|end| now < end + PLAYER_LATENCY)
    }

    /// When the speaker last made a sound, or was asked to; `started` if neither yet.
    fn last_active(&self, started: Instant) -> Instant {
        [Some(started), self.end, self.waiting_since]
            .into_iter()
            .flatten()
            .max()
            .unwrap()
    }
}

impl PiperSpeaker {
    pub fn new(speech: &Speech) -> Self {
        let mut speaker = Self {
            voice: None,
            rate: 0,
            volume: 0,
            unload_after: None,
            running: None,
            warned: false,
        };
        speaker.configure(speech);
        speaker
    }

    fn start(&mut self) -> anyhow::Result<&mut Running> {
        let Some(voice) = self.voice.clone() else {
            anyhow::bail!(
                "no Piper voice: set `piper-voice` in the speech section, or put an .onnx voice \
                 in ~/.local/share/piper-voices"
            );
        };
        if !voice.is_file() {
            anyhow::bail!("Piper voice {} not found", voice.display());
        }
        let sample_rate = sample_rate(&voice);

        let mut piper = piper_command()
            .arg("--model")
            .arg(&voice)
            .arg("--output_raw")
            .arg("--quiet")
            .arg("--length_scale")
            .arg(format!("{:.3}", length_scale(self.rate)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| anyhow::anyhow!("can't run piper: {err}"))?;
        let stdin = piper.stdin.take().unwrap();
        let mut audio = piper.stdout.take().unwrap();

        let mut player = match player_command(sample_rate, self.volume)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(player) => player,
            Err(err) => {
                let _ = piper.kill();
                let _ = piper.wait();
                anyhow::bail!("can't run pw-play or aplay: {err}");
            }
        };
        let mut sink = player.stdin.take().unwrap();

        // 16-bit mono.
        let clock = Arc::new(Mutex::new(Clock::new(f64::from(sample_rate) * 2.)));
        let thread_clock = clock.clone();
        thread::spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                let n = match audio.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                if sink.write_all(&buf[..n]).is_err() {
                    break;
                }
                thread_clock.lock().unwrap().played(n, Instant::now());
            }
            thread_clock.lock().unwrap().dead = true;
        });

        let record = write_record(player.id());
        Ok(self.running.insert(Running {
            piper,
            player,
            stdin,
            clock,
            record,
            started: Instant::now(),
        }))
    }

    fn stop(&mut self) {
        if let Some(mut running) = self.running.take() {
            let _ = running.piper.kill();
            let _ = running.player.kill();
            let _ = running.piper.wait();
            let _ = running.player.wait();
            remove_record(running.record.take());
        }
    }

    fn send(&mut self, line: &str) -> anyhow::Result<()> {
        let running = match &mut self.running {
            Some(running) => running,
            None => self.start()?,
        };
        running.clock.lock().unwrap().waiting_since = Some(Instant::now());
        writeln!(running.stdin, "{line}")?;
        running.stdin.flush()?;
        Ok(())
    }
}

impl Speaker for PiperSpeaker {
    fn say(&mut self, _priority: Priority, text: &str) {
        // Piper reads one sentence per line.
        let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            return;
        }

        let now = Instant::now();
        if let Some(running) = &self.running {
            let clock = running.clock.lock().unwrap();
            let restart = clock.dead || clock.busy(now);
            drop(clock);
            if restart {
                self.stop();
            }
        }

        // One retry: a pair stopped by `newt-speak stop` only shows up as dead when written to.
        for attempt in 0..2 {
            match self.send(&line) {
                Ok(()) => {
                    self.warned = false;
                    return;
                }
                Err(err) => {
                    self.stop();
                    if attempt == 1 && !self.warned {
                        eprintln!("newt-speak: can't speak with Piper: {err:#}");
                        self.warned = true;
                    }
                }
            }
        }
    }

    fn configure(&mut self, speech: &Speech) {
        let voice = match &speech.piper_voice {
            Some(path) => Some(expand_home(path)),
            None => default_voice(),
        };
        let restart = self.running.is_some()
            && (voice != self.voice || speech.rate != self.rate || speech.volume != self.volume);
        self.voice = voice;
        self.rate = speech.rate;
        self.volume = speech.volume;
        self.unload_after = match speech.piper_unload_after_secs {
            0 => None,
            secs => Some(Duration::from_secs(u64::from(secs))),
        };
        self.warned = false;
        if restart {
            // The next sentence loads the new settings.
            self.stop();
        }
    }

    fn finish(&mut self) {
        let Some(mut running) = self.running.take() else {
            return;
        };
        // Closing stdin lets Piper finish the sentence and exit, then the player drains.
        drop(running.stdin);
        let _ = running.piper.wait();
        let _ = running.player.wait();
        remove_record(running.record.take());
    }

    fn next_deadline(&self) -> Option<Instant> {
        let running = self.running.as_ref()?;
        let unload_after = self.unload_after?;
        Some(running.clock.lock().unwrap().last_active(running.started) + unload_after)
    }

    fn tick(&mut self, now: Instant) {
        let Some(running) = &self.running else {
            return;
        };
        let clock = running.clock.lock().unwrap();
        let unload = clock.dead
            || self.unload_after.is_some_and(|after| {
                !clock.busy(now) && clock.last_active(running.started) + after <= now
            });
        drop(clock);
        if unload {
            self.stop();
        }
    }
}

impl Drop for PiperSpeaker {
    fn drop(&mut self) {
        self.stop();
    }
}

/// `piper`, or `piper-tts` as some packages name it.
fn piper_command() -> Command {
    let name = if find_in_path("piper").is_none() && find_in_path("piper-tts").is_some() {
        "piper-tts"
    } else {
        "piper"
    };
    Command::new(name)
}

fn player_command(sample_rate: u32, volume: i32) -> Command {
    if find_in_path("pw-play").is_some() {
        let mut cmd = Command::new("pw-play");
        cmd.args(["--raw", "--format", "s16", "--channels", "1"])
            .arg("--rate")
            .arg(sample_rate.to_string())
            .arg("--media-role")
            .arg("Accessibility")
            .arg("--volume")
            .arg(format!("{:.2}", player_volume(volume)))
            .arg("-");
        cmd
    } else {
        let mut cmd = Command::new("aplay");
        cmd.args(["-q", "-t", "raw", "-f", "S16_LE", "-c", "1", "-r"])
            .arg(sample_rate.to_string());
        cmd
    }
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|path| path.is_file())
}

/// `rate` -100 to 100 as Piper's phoneme length: 100 speaks twice as fast, -100 half as fast.
fn length_scale(rate: i32) -> f64 {
    2f64.powf(-f64::from(rate.clamp(-100, 100)) / 100.)
}

/// `volume` -100 to 100 as the player's volume. The stream can't go above full, so only
/// negative values change anything.
fn player_volume(volume: i32) -> f64 {
    (1. + f64::from(volume.clamp(-100, 0)) / 100.).max(0.)
}

/// The voice's sample rate, from the `.onnx.json` next to it; Piper's medium voices use 22050.
fn sample_rate(voice: &Path) -> u32 {
    let mut json = voice.as_os_str().to_owned();
    json.push(".json");
    fs::read_to_string(json)
        .ok()
        .and_then(|text| sample_rate_in(&text))
        .unwrap_or(22050)
}

fn sample_rate_in(json: &str) -> Option<u32> {
    let rest = &json[json.find("\"sample_rate\"")? + "\"sample_rate\"".len()..];
    let rest = rest.trim_start().strip_prefix(':')?.trim_start();
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok().filter(|&rate| rate > 0)
}

fn expand_home(path: &str) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => env::var_os("HOME").map_or_else(
            || PathBuf::from(path),
            |home| PathBuf::from(home).join(rest),
        ),
        None => PathBuf::from(path),
    }
}

/// The first `.onnx` voice, by name, in the usual places.
fn default_voice() -> Option<PathBuf> {
    let data = env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))?;
    [data.join("piper-voices"), data.join("piper/voices")]
        .iter()
        .find_map(|dir| first_voice_in(dir))
}

fn first_voice_in(dir: &Path) -> Option<PathBuf> {
    let mut voices: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "onnx") && path.is_file())
        .collect();
    voices.sort();
    voices.into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_maps_to_length_scale() {
        assert!((length_scale(0) - 1.).abs() < 1e-9);
        assert!((length_scale(100) - 0.5).abs() < 1e-9);
        assert!((length_scale(-100) - 2.).abs() < 1e-9);
        assert!((length_scale(500) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn volume_only_turns_down() {
        assert_eq!(player_volume(0), 1.);
        assert_eq!(player_volume(40), 1.);
        assert!((player_volume(-30) - 0.7).abs() < 1e-9);
        assert_eq!(player_volume(-100), 0.);
    }

    #[test]
    fn reads_the_sample_rate() {
        let json = r#"{"audio": {"sample_rate": 16000, "quality": "low"}, "espeak": {}}"#;
        assert_eq!(sample_rate_in(json), Some(16000));
        assert_eq!(sample_rate_in(r#"{"audio": {}}"#), None);
        assert_eq!(sample_rate_in(r#"{"sample_rate": 0}"#), None);
    }

    #[test]
    fn clock_tracks_playback() {
        let t0 = Instant::now();
        // 1000 bytes a second, so 500 bytes is half a second of audio.
        let mut clock = Clock::new(1000.);
        assert!(!clock.busy(t0));

        clock.waiting_since = Some(t0);
        assert!(clock.busy(t0 + Duration::from_secs(1)), "waiting for Piper");
        assert!(!clock.busy(t0 + STUCK), "Piper made no sound at all");

        clock.played(500, t0 + Duration::from_millis(100));
        clock.played(500, t0 + Duration::from_millis(150));
        assert_eq!(clock.end, Some(t0 + Duration::from_millis(1100)));
        assert!(clock.busy(t0 + Duration::from_millis(1200)));
        assert!(!clock.busy(t0 + Duration::from_millis(1100) + PLAYER_LATENCY));
        assert_eq!(clock.last_active(t0), t0 + Duration::from_millis(1100));
    }

    #[test]
    fn picks_the_first_voice_by_name() {
        let dir = env::temp_dir().join(format!("newt-speak-voices-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for name in [
            "en_US-ryan-high.onnx",
            "en_US-lessac-medium.onnx",
            "notes.txt",
        ] {
            fs::write(dir.join(name), "").unwrap();
        }
        fs::write(dir.join("en_US-lessac-medium.onnx.json"), "").unwrap();
        assert_eq!(
            first_voice_in(&dir),
            Some(dir.join("en_US-lessac-medium.onnx"))
        );
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(first_voice_in(&dir), None);
    }

    #[test]
    fn expands_home() {
        let home = env::var_os("HOME").map(PathBuf::from).unwrap();
        assert_eq!(expand_home("~/v.onnx"), home.join("v.onnx"));
        assert_eq!(expand_home("/abs/v.onnx"), PathBuf::from("/abs/v.onnx"));
    }
}

/// Runs the real Piper. `cargo test -p newt-speak -- --ignored live_piper` on a machine with
/// `piper` and a voice; point `PATH` at a fake `pw-play` to keep it quiet.
#[cfg(test)]
mod live {
    use super::*;

    fn pid(speaker: &PiperSpeaker) -> u32 {
        speaker.running.as_ref().unwrap().piper.id()
    }

    fn wait_until_quiet(speaker: &PiperSpeaker) {
        let start = Instant::now();
        while speaker
            .running
            .as_ref()
            .is_some_and(|r| r.clock.lock().unwrap().busy(Instant::now()))
        {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "never went quiet"
            );
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    #[ignore]
    fn live_piper() {
        let speech = Speech {
            piper_unload_after_secs: 2,
            ..Speech::default()
        };
        let mut speaker = PiperSpeaker::new(&speech);
        assert!(speaker.voice.is_some(), "no voice found");

        let t = Instant::now();
        speaker.say(Priority::Message, "Workspace two.");
        let first = pid(&speaker);
        while speaker
            .running
            .as_ref()
            .unwrap()
            .clock
            .lock()
            .unwrap()
            .end
            .is_none()
        {
            assert!(t.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(5));
        }
        eprintln!("cold: audio after {:?}", t.elapsed());
        wait_until_quiet(&speaker);

        let t = Instant::now();
        speaker.say(Priority::Message, "Workspace three.");
        assert_eq!(pid(&speaker), first, "a quiet speaker is reused");
        while speaker
            .running
            .as_ref()
            .unwrap()
            .clock
            .lock()
            .unwrap()
            .waiting_since
            .is_some()
        {
            assert!(t.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(5));
        }
        eprintln!("warm: audio after {:?}", t.elapsed());

        speaker.say(Priority::Message, "Interrupted straight away.");
        assert_ne!(pid(&speaker), first, "speaking over a sentence restarts");
        wait_until_quiet(&speaker);

        let deadline = speaker.next_deadline().unwrap();
        thread::sleep(deadline.saturating_duration_since(Instant::now()));
        speaker.tick(Instant::now());
        assert!(speaker.running.is_none(), "unloaded after the idle time");
    }
}

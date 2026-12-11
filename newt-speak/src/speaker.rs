//! Where sentences go: Speech Dispatcher, Piper, or any command.

use std::fs;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Instant;

use niri_config::{Speech, SpeechBackend};

use crate::piper::PiperSpeaker;
use crate::runtime_dir;
use crate::ssip::{Priority, Ssip};

pub trait Speaker {
    fn say(&mut self, priority: Priority, text: &str);
    /// Applies changed settings (volume, rate).
    fn configure(&mut self, speech: &Speech);
    /// Waits until the last sentence has been handed over, for one-shot commands that exit
    /// right after speaking.
    fn finish(&mut self) {}
    /// When the speaker next wants [`Speaker::tick`], such as to unload a voice.
    fn next_deadline(&self) -> Option<Instant> {
        None
    }
    fn tick(&mut self, _now: Instant) {}
}

pub fn from_config(speech: &Speech) -> Box<dyn Speaker> {
    match speech.backend {
        SpeechBackend::SpeechDispatcher => Box::new(SpeechDispatcher::new(speech)),
        SpeechBackend::Command => Box::new(CommandSpeaker::new(speech)),
        SpeechBackend::Piper => Box::new(PiperSpeaker::new(speech)),
    }
}

/// Records `pid` in the pid file so `newt-speak stop` can stop it, and returns the record.
pub fn write_record(pid: u32) -> Option<String> {
    let path = CommandSpeaker::pid_file()?;
    let record = format!("{pid} {}", process_start_time(pid)?);
    fs::write(path, &record).ok()?;
    Some(record)
}

/// Removes the pid file if it still holds `record`. Another newt-speak may have started a newer
/// program since, and `newt-speak stop` needs that one's record.
pub fn remove_record(record: Option<String>) {
    let (Some(record), Some(path)) = (record, CommandSpeaker::pid_file()) else {
        return;
    };
    if fs::read_to_string(&path).is_ok_and(|content| content == record) {
        let _ = fs::remove_file(path);
    }
}

pub struct SpeechDispatcher {
    conn: Option<Ssip>,
    volume: i32,
    rate: i32,
}

impl SpeechDispatcher {
    pub fn new(speech: &Speech) -> Self {
        Self {
            conn: None,
            volume: speech.volume,
            rate: speech.rate,
        }
    }

    fn connection(&mut self) -> anyhow::Result<&mut Ssip> {
        if self.conn.is_none() {
            let mut conn = Ssip::connect_or_spawn()?;
            conn.set_volume(self.volume)?;
            conn.set_rate(self.rate)?;
            self.conn = Some(conn);
        }
        Ok(self.conn.as_mut().unwrap())
    }

    pub fn stop_all(&mut self) -> anyhow::Result<()> {
        self.connection()?.cancel_all()
    }
}

impl Speaker for SpeechDispatcher {
    fn say(&mut self, priority: Priority, text: &str) {
        // One retry: Speech Dispatcher exits when idle, so a stale connection is normal.
        for attempt in 0..2 {
            let res = self.connection().and_then(|c| c.speak(priority, text));
            match res {
                Ok(()) => return,
                Err(err) => {
                    self.conn = None;
                    if attempt == 1 {
                        eprintln!("newt-speak: can't speak: {err:#}");
                    }
                }
            }
        }
    }

    fn configure(&mut self, speech: &Speech) {
        if (self.volume, self.rate) == (speech.volume, speech.rate) {
            return;
        }
        self.volume = speech.volume;
        self.rate = speech.rate;
        if let Some(conn) = &mut self.conn {
            if conn
                .set_volume(self.volume)
                .and_then(|()| conn.set_rate(self.rate))
                .is_err()
            {
                self.conn = None;
            }
        }
    }
}

/// Runs a program with the text as its last argument. A new sentence stops the previous one.
pub struct CommandSpeaker {
    command: Option<String>,
    child: Option<Child>,
    /// What this speaker wrote to the pid file, so it only removes its own record.
    record: Option<String>,
}

impl CommandSpeaker {
    pub fn new(speech: &Speech) -> Self {
        Self {
            command: speech.command.clone(),
            child: None,
            record: None,
        }
    }

    /// Where the running child's pid is kept, so `newt-speak stop` can stop it.
    pub fn pid_file() -> Option<PathBuf> {
        Some(runtime_dir()?.join("command.pid"))
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
            self.remove_own_record();
        }
    }

    fn remove_own_record(&mut self) {
        remove_record(self.record.take());
    }

    /// Stops the speech program a daemon started, as recorded in the pid file.
    ///
    /// The file holds the pid and the process start time; a pid whose start time differs now
    /// belongs to some other process and is left alone.
    pub fn stop_recorded() {
        let Some(path) = Self::pid_file() else {
            return;
        };
        let Ok(content) = fs::read_to_string(&path) else {
            return;
        };
        let mut parts = content.split_whitespace();
        let (Some(pid), Some(start)) = (parts.next(), parts.next()) else {
            return;
        };
        let Ok(pid) = pid.parse::<u32>() else {
            return;
        };
        if process_start_time(pid).is_some_and(|now| now.to_string() == start) {
            let _ = Command::new("kill").arg(pid.to_string()).status();
        }
        let _ = fs::remove_file(path);
    }
}

/// Start time of a process in clock ticks since boot (field 22 of `/proc/PID/stat`).
pub fn process_start_time(pid: u32) -> Option<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The command name can hold spaces and parentheses; the fields after it can't.
    let rest = &stat[stat.rfind(')')? + 1..];
    rest.split_whitespace().nth(19)?.parse().ok()
}

impl Speaker for CommandSpeaker {
    fn say(&mut self, _priority: Priority, text: &str) {
        self.stop();
        let Some(command) = &self.command else {
            eprintln!("newt-speak: backend \"command\" needs a `command` in the speech section");
            return;
        };
        // Through sh, so `~/…` paths and extra arguments work; `exec` so stopping it stops the
        // program itself.
        match Command::new("sh")
            .arg("-c")
            .arg(format!("exec {command} \"$1\""))
            .arg("newt-speak")
            .arg(text)
            .stdin(Stdio::null())
            .spawn()
        {
            Ok(child) => {
                self.record = write_record(child.id());
                self.child = Some(child);
            }
            Err(err) => eprintln!("newt-speak: can't run {command:?}: {err}"),
        }
    }

    fn configure(&mut self, speech: &Speech) {
        self.command.clone_from(&speech.command);
    }

    fn finish(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.wait();
            self.remove_own_record();
        }
    }
}

impl Drop for CommandSpeaker {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_backend_passes_the_text_and_arguments() {
        let dir = std::env::temp_dir().join(format!("newt-speak-cmd-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let script = dir.join("say.sh");
        let out = dir.join("out.txt");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\nprintf '%s|%s' \"$1\" \"$2\" > {}\n",
                out.display()
            ),
        )
        .unwrap();
        let speech = Speech {
            backend: SpeechBackend::Command,
            command: Some(format!("sh {} --fast", script.display())),
            ..Speech::default()
        };
        let mut speaker = CommandSpeaker::new(&speech);
        speaker.say(Priority::Message, "Workspace 2, it's \"quoted\"");
        // One-shot commands wait for the program instead of killing it on drop.
        speaker.finish();
        assert!(speaker.child.is_none());
        assert_eq!(
            fs::read_to_string(&out).unwrap(),
            "--fast|Workspace 2, it's \"quoted\""
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn start_time_tells_processes_apart() {
        let me = std::process::id();
        let start = process_start_time(me).unwrap();
        assert_eq!(process_start_time(me), Some(start));
        assert_eq!(process_start_time(u32::MAX), None);
    }
}

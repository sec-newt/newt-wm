//! newt-speak: short spoken announcements for newt-wm.
//!
//! Run with no arguments, it listens to newt-wm's event stream and speaks what the `speech`
//! config section asks for. The other subcommands are one-shot helpers to bind to keys.

mod announcer;
mod speaker;
mod ssip;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Context as _;
use clap::{Parser, Subcommand};
use niri_config::{Config, Speech, SpeechBackend};
use niri_ipc::socket::Socket;
use niri_ipc::{Event, Request, Response};

use crate::announcer::{Announcement, Announcer, Context};
use crate::speaker::{CommandSpeaker, Speaker, SpeechDispatcher};
use crate::ssip::Priority;

#[derive(Parser)]
#[command(version, about = "Spoken announcements for newt-wm")]
struct Cli {
    /// Config file to read the `speech` section from. Defaults to the one newt-wm loaded.
    #[arg(short, long, global = true)]
    config: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Speak the focused window.
    Window,
    /// Stop speaking at once.
    Stop,
    /// Turn focus announcements on or off until the next login.
    ToggleFocus,
    /// Speak some text, to test the voice.
    Say { text: Vec<String> },
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let config_path = config_path(cli.config);
    let speech = load_speech(config_path.as_deref());

    match cli.command {
        None => run_daemon(config_path, speech),
        Some(Cmd::Window) => {
            let mut socket = Socket::connect().context("can't reach newt-wm")?;
            let reply = socket.send(Request::FocusedWindow)?;
            let text = match reply {
                Ok(Response::FocusedWindow(Some(w))) => {
                    announcer::window_sentence(&w, speech.max_title_length)
                }
                Ok(_) => "No window".to_owned(),
                Err(err) => anyhow::bail!("newt-wm: {err}"),
            };
            speaker::from_config(&speech).say(Priority::Message, &text);
            Ok(())
        }
        Some(Cmd::Stop) => {
            if let Some(pid) = CommandSpeaker::pid_file().and_then(|p| fs::read_to_string(p).ok()) {
                let _ = std::process::Command::new("kill").arg(pid.trim()).status();
            }
            if speech.backend == SpeechBackend::SpeechDispatcher {
                SpeechDispatcher::new(&speech).stop_all()?;
            }
            Ok(())
        }
        Some(Cmd::ToggleFocus) => {
            let on = !focus_on(&speech);
            set_focus_override(on)?;
            let text = if on {
                "Focus announcements on"
            } else {
                "Focus announcements off"
            };
            speaker::from_config(&speech).say(Priority::Message, text);
            Ok(())
        }
        Some(Cmd::Say { text }) => {
            speaker::from_config(&speech).say(Priority::Message, &text.join(" "));
            Ok(())
        }
    }
}

/// `-c`, else the file newt-wm loaded (`NEWT_CONFIG`), else `NIRI_CONFIG`, else the default.
fn config_path(cli: Option<PathBuf>) -> Option<PathBuf> {
    let from_env = |name| {
        env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    cli.or_else(|| from_env("NEWT_CONFIG"))
        .or_else(|| from_env("NIRI_CONFIG"))
        .or_else(|| {
            let base = from_env("XDG_CONFIG_HOME")
                .or_else(|| from_env("HOME").map(|h| h.join(".config")))?;
            let user = base.join("niri/config.kdl");
            let system = PathBuf::from("/etc/niri/config.kdl");
            Some(if !user.exists() && system.exists() {
                system
            } else {
                user
            })
        })
}

/// The `speech` section, or the defaults if the config can't be read.
fn load_speech(path: Option<&Path>) -> Speech {
    let Some(path) = path else {
        return Speech::default();
    };
    match Config::load(path).config {
        Ok(config) => config.speech,
        Err(err) => {
            eprintln!("newt-speak: can't load {}: {err:?}", path.display());
            Speech::default()
        }
    }
}

pub fn runtime_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(env::var_os("XDG_RUNTIME_DIR")?).join("newt-speak");
    fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

fn focus_override_file() -> Option<PathBuf> {
    Some(runtime_dir()?.join("focus"))
}

/// Focus announcements: the runtime toggle if set, else the config.
fn focus_on(speech: &Speech) -> bool {
    let file = focus_override_file().and_then(|p| fs::read_to_string(p).ok());
    match file.as_deref().map(str::trim) {
        Some("on") => true,
        Some("off") => false,
        _ => speech.announce_focus,
    }
}

fn set_focus_override(on: bool) -> anyhow::Result<()> {
    let path = focus_override_file().context("XDG_RUNTIME_DIR is not set")?;
    fs::write(path, if on { "on" } else { "off" })?;
    Ok(())
}

/// Whether an `orca` process is running.
fn orca_running() -> bool {
    let Ok(dir) = fs::read_dir("/proc") else {
        return false;
    };
    dir.flatten().any(|entry| {
        fs::read_to_string(entry.path().join("comm")).is_ok_and(|comm| comm.trim() == "orca")
    })
}

/// The daemon's decisions, separate from sockets and clocks so tests can drive it.
pub struct Daemon {
    announcer: Announcer,
    pub speech: Speech,
    /// A focus sentence waiting for focus to settle.
    pending_focus: Option<(u64, String, Instant)>,
}

impl Daemon {
    pub fn new(speech: Speech) -> Self {
        Self {
            announcer: Announcer::new(),
            speech,
            pending_focus: None,
        }
    }

    pub fn on_event(
        &mut self,
        event: Event,
        ctx: Context,
        now: Instant,
        speaker: &mut dyn Speaker,
    ) {
        for announcement in self.announcer.handle(event, &self.speech, ctx) {
            match announcement {
                Announcement::Status(text) => speaker.say(Priority::Message, &text),
                Announcement::Focus { window_id, text } => {
                    let delay = Duration::from_millis(u64::from(self.speech.focus_delay_ms));
                    self.pending_focus = Some((window_id, text, now + delay));
                }
            }
        }
    }

    /// When the daemon next needs to wake up without an event.
    pub fn next_deadline(&self) -> Option<Instant> {
        self.pending_focus.as_ref().map(|(_, _, at)| *at)
    }

    /// Speaks the pending focus sentence once its time comes, if focus is still there.
    pub fn tick(&mut self, now: Instant, speaker: &mut dyn Speaker) {
        let Some((_, _, at)) = &self.pending_focus else {
            return;
        };
        if now < *at {
            return;
        }
        let (id, text, _) = self.pending_focus.take().unwrap();
        if self.announcer.focused_window().map(|w| w.id) == Some(id) {
            speaker.say(Priority::Text, &text);
        }
    }
}

fn run_daemon(config_path: Option<PathBuf>, speech: Speech) -> anyhow::Result<()> {
    let socket = Socket::connect().context("can't reach newt-wm (is NIRI_SOCKET set?)")?;
    let mut socket = socket;
    match socket.send(Request::EventStream)? {
        Ok(Response::Handled) => {}
        other => anyhow::bail!("newt-wm refused the event stream: {other:?}"),
    }

    // Events arrive on a thread so the main loop can also wait for the focus delay.
    let (tx, rx) = mpsc::channel();
    let mut read_event = socket.read_events();
    thread::spawn(move || loop {
        let event = read_event();
        let stop = event.is_err();
        if tx.send(event).is_err() || stop {
            return;
        }
    });

    let mut speaker = speaker::from_config(&speech);
    let mut daemon = Daemon::new(speech);

    loop {
        let received = match daemon.next_deadline() {
            Some(at) => rx.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match received {
            Ok(Ok(event)) => {
                if let Event::ConfigLoaded { failed: false } = event {
                    let new = load_speech(config_path.as_deref());
                    if new.backend != daemon.speech.backend {
                        speaker = speaker::from_config(&new);
                    } else {
                        speaker.configure(&new);
                    }
                    daemon.speech = new;
                }
                let ctx = Context {
                    focus_on: focus_on(&daemon.speech),
                    orca_running: daemon.speech.quiet_when_orca
                        && matches!(event, Event::WorkspaceActivated { .. })
                        && orca_running(),
                };
                daemon.on_event(event, ctx, Instant::now(), speaker.as_mut());
            }
            // newt-wm went away: nothing left to announce.
            Ok(Err(_)) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
            Err(RecvTimeoutError::Timeout) => {}
        }
        daemon.tick(Instant::now(), speaker.as_mut());
    }
}

#[cfg(test)]
mod tests {
    use niri_ipc::{Window, WindowLayout};

    use super::*;

    #[derive(Default)]
    struct Recorder(Vec<(Priority, String)>);

    impl Speaker for Recorder {
        fn say(&mut self, priority: Priority, text: &str) {
            self.0.push((priority, text.to_owned()));
        }
        fn configure(&mut self, _speech: &Speech) {}
    }

    fn window(id: u64, app_id: &str) -> Window {
        Window {
            id,
            title: None,
            app_id: Some(app_id.to_owned()),
            pid: None,
            workspace_id: Some(1),
            is_focused: false,
            is_floating: false,
            is_urgent: false,
            is_minimized: false,
            scratchpad: None,
            layout: WindowLayout {
                pos_in_scrolling_layout: None,
                tile_size: (1., 1.),
                window_size: (1, 1),
                tile_pos_in_workspace_view: None,
                window_offset_in_tile: (0., 0.),
            },
            focus_timestamp: None,
        }
    }

    #[test]
    fn rapid_focus_speaks_only_where_it_lands() {
        let mut d = Daemon::new(Speech::default());
        let mut rec = Recorder::default();
        let on = Context {
            focus_on: true,
            ..Context::default()
        };
        let t0 = Instant::now();
        let windows = vec![window(1, "alpha"), window(2, "beta"), window(3, "gamma")];
        d.on_event(Event::WindowsChanged { windows }, on, t0, &mut rec);

        for (i, id) in [1, 2, 3].into_iter().enumerate() {
            let at = t0 + Duration::from_millis(40 * i as u64);
            d.on_event(Event::WindowFocusChanged { id: Some(id) }, on, at, &mut rec);
            d.tick(at, &mut rec);
        }
        assert!(rec.0.is_empty());

        // 150 ms after the last move.
        d.tick(t0 + Duration::from_millis(80 + 150), &mut rec);
        assert_eq!(rec.0, [(Priority::Text, "Gamma".to_owned())]);
        assert_eq!(d.next_deadline(), None);
    }

    #[test]
    fn focus_that_moved_away_before_the_delay_says_nothing() {
        let mut d = Daemon::new(Speech::default());
        let mut rec = Recorder::default();
        let on = Context {
            focus_on: true,
            ..Context::default()
        };
        let t0 = Instant::now();
        let windows = vec![window(1, "alpha")];
        d.on_event(Event::WindowsChanged { windows }, on, t0, &mut rec);
        d.on_event(Event::WindowFocusChanged { id: Some(1) }, on, t0, &mut rec);
        // Focus leaves, without focus announcements (so nothing new is queued).
        d.on_event(
            Event::WindowFocusChanged { id: None },
            Context::default(),
            t0,
            &mut rec,
        );
        d.tick(t0 + Duration::from_secs(1), &mut rec);
        assert!(rec.0.is_empty());
    }

    #[test]
    fn status_is_spoken_at_once_as_a_message() {
        let mut d = Daemon::new(Speech::default());
        let mut rec = Recorder::default();
        let ctx = Context::default();
        let t0 = Instant::now();
        d.on_event(Event::ModeChanged { mode: None }, ctx, t0, &mut rec);
        d.on_event(
            Event::ModeChanged {
                mode: Some("launch".into()),
            },
            ctx,
            t0,
            &mut rec,
        );
        assert_eq!(rec.0, [(Priority::Message, "Launch mode".to_owned())]);
    }

    #[test]
    fn config_path_order() {
        assert_eq!(
            config_path(Some(PathBuf::from("/x.kdl"))),
            Some(PathBuf::from("/x.kdl"))
        );
        // Only this test touches these variables.
        env::set_var("NIRI_CONFIG", "/niri.kdl");
        env::set_var("NEWT_CONFIG", "/newt.kdl");
        assert_eq!(config_path(None), Some(PathBuf::from("/newt.kdl")));
        env::remove_var("NEWT_CONFIG");
        assert_eq!(config_path(None), Some(PathBuf::from("/niri.kdl")));
        env::remove_var("NIRI_CONFIG");
    }
}

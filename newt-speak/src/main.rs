//! newt-speak: short spoken announcements for newt-wm.
//!
//! Run with no arguments, it listens to newt-wm's event stream and speaks what the `speech`
//! config section asks for. The other subcommands are one-shot helpers to bind to keys.

mod announcer;
mod piper;
mod selection;
mod speaker;
mod ssip;
mod turn;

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
    /// Read the highlighted text aloud, or the clipboard if nothing is highlighted. Stops any
    /// reading already going.
    ReadSelection {
        /// Read the clipboard, even when something is highlighted.
        #[arg(long)]
        clipboard: bool,
    },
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
            say_once(&speech, &text);
            Ok(())
        }
        // A stop takes a turn too, so a reading still fetching its text stays quiet.
        Some(Cmd::Stop) => turn::with_turn(|n| {
            *n += 1;
            stop_speaking(&speech)
        }),
        Some(Cmd::ReadSelection { clipboard }) => {
            if speech.off {
                return Ok(());
            }
            // Stop first: fetching the selection can be slow, and the old reading should end
            // the moment the key is pressed. Pressing it again starts over.
            let turn = turn::with_turn(|n| {
                *n += 1;
                stop_speaking(&speech).map(|()| *n)
            })
            .context("can't stop the reading before")?;
            let selection = selection::read(&["wl-paste"], clipboard);
            let mut speaker = speaker::from_config(&speech);
            // Speak only if no newer reading or stop came while the text was on its way.
            let current = turn::with_turn(|n| {
                let current = *n == turn;
                if current {
                    speaker.say(Priority::Message, selection.spoken());
                }
                current
            });
            if current {
                speaker.finish();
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
            say_once(&speech, text);
            Ok(())
        }
        Some(Cmd::Say { text }) => {
            say_once(&speech, &text.join(" "));
            Ok(())
        }
    }
}

/// Stops whatever newt-speak is saying, the daemon's speech included.
fn stop_speaking(speech: &Speech) -> anyhow::Result<()> {
    CommandSpeaker::stop_recorded();
    if speech.backend == SpeechBackend::SpeechDispatcher {
        SpeechDispatcher::new(speech).stop_all()?;
    }
    Ok(())
}

/// Speaks one sentence and waits until it's handed over, for the one-shot commands.
fn say_once(speech: &Speech, text: &str) {
    let mut speaker = speaker::from_config(speech);
    speaker.say(Priority::Message, text);
    speaker.finish();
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

/// Whether Orca is running, looked up at most every few seconds: scanning `/proc` on every
/// window title change would be wasteful.
#[derive(Default)]
struct OrcaCheck {
    checked: Option<(Instant, bool)>,
}

impl OrcaCheck {
    const MAX_AGE: Duration = Duration::from_secs(3);

    fn get(&mut self, now: Instant) -> bool {
        match self.checked {
            Some((at, running)) if now.duration_since(at) < Self::MAX_AGE => running,
            _ => {
                let running = orca_running();
                self.checked = Some((now, running));
                running
            }
        }
    }
}

/// How long a workspace sentence waits for the window updates that follow the switch.
const WORKSPACE_SETTLE: Duration = Duration::from_millis(40);

/// The daemon's decisions, separate from sockets and clocks so tests can drive it.
pub struct Daemon {
    announcer: Announcer,
    pub speech: Speech,
    /// A focus sentence waiting for focus to settle.
    pending_focus: Option<(u64, String, Instant)>,
    /// A focused workspace waiting for its window updates.
    pending_workspace: Option<(u64, Instant)>,
}

impl Daemon {
    pub fn new(speech: Speech) -> Self {
        Self {
            announcer: Announcer::new(),
            speech,
            pending_focus: None,
            pending_workspace: None,
        }
    }

    /// Applies new settings, dropping waiting sentences if speech is now off.
    pub fn set_speech(&mut self, speech: Speech) {
        if speech.off {
            self.pending_focus = None;
            self.pending_workspace = None;
        }
        self.speech = speech;
    }

    pub fn on_event(
        &mut self,
        event: Event,
        ctx: Context,
        now: Instant,
        speaker: &mut dyn Speaker,
    ) {
        // Window updates for a switch can trail it; each one gives the workspace sentence
        // another moment, so its window count includes them.
        let window_update = matches!(
            event,
            Event::WindowsChanged { .. } | Event::WindowOpenedOrChanged { .. }
        );
        if let (true, Some((_, at))) = (window_update, &mut self.pending_workspace) {
            *at = (*at).max(now + WORKSPACE_SETTLE);
        }
        for announcement in self.announcer.handle(event, &self.speech, ctx) {
            match announcement {
                Announcement::Status(text) => speaker.say(Priority::Message, &text),
                Announcement::Focus { window_id, text } => {
                    let delay = Duration::from_millis(u64::from(self.speech.focus_delay_ms));
                    self.pending_focus = Some((window_id, text, now + delay));
                }
                Announcement::Workspace { id } => {
                    self.pending_workspace = Some((id, now + WORKSPACE_SETTLE));
                }
            }
        }
    }

    /// When the daemon next needs to wake up without an event.
    pub fn next_deadline(&self) -> Option<Instant> {
        let focus = self.pending_focus.as_ref().map(|(_, _, at)| *at);
        let workspace = self.pending_workspace.as_ref().map(|(_, at)| *at);
        focus.into_iter().chain(workspace).min()
    }

    /// Speaks waiting sentences once their time comes: the workspace if it still has focus and
    /// workspace announcements are still on, then the focus sentence if that window still has focus and focus announcements are still on.
    /// `focus_on` is asked only when a focus sentence is due.
    pub fn tick(
        &mut self,
        now: Instant,
        focus_on: impl FnOnce(&Speech) -> bool,
        speaker: &mut dyn Speaker,
    ) {
        if self.pending_workspace.is_some_and(|(_, at)| now >= at) {
            let (id, _) = self.pending_workspace.take().unwrap();
            let wanted = !self.speech.off && self.speech.announce_workspace;
            if wanted && self.announcer.focused_workspace_id() == Some(id) {
                if let Some(text) = self.announcer.workspace_text(id) {
                    speaker.say(Priority::Message, &text);
                }
            }
        }

        if self
            .pending_focus
            .as_ref()
            .is_some_and(|(_, _, at)| now >= *at)
        {
            let (id, text, _) = self.pending_focus.take().unwrap();
            let still_focused = self.announcer.focused_window().map(|w| w.id) == Some(id);
            if still_focused && !self.speech.off && focus_on(&self.speech) {
                speaker.say(Priority::Text, &text);
            }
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
    let mut orca = OrcaCheck::default();

    loop {
        let deadline = match (daemon.next_deadline(), speaker.next_deadline()) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let received = match deadline {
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
                    daemon.set_speech(new);
                }
                let ctx = Context {
                    focus_on: focus_on(&daemon.speech),
                    orca_running: daemon.speech.quiet_when_orca && orca.get(Instant::now()),
                };
                daemon.on_event(event, ctx, Instant::now(), speaker.as_mut());
            }
            // newt-wm went away: nothing left to announce.
            Ok(Err(_)) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
            Err(RecvTimeoutError::Timeout) => {}
        }
        daemon.tick(Instant::now(), focus_on, speaker.as_mut());
        speaker.tick(Instant::now());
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
            is_scratchpad_hidden: false,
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
            d.tick(at, |_| true, &mut rec);
        }
        assert!(rec.0.is_empty());

        // 150 ms after the last move.
        d.tick(t0 + Duration::from_millis(80 + 150), |_| true, &mut rec);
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
        d.tick(t0 + Duration::from_secs(1), |_| true, &mut rec);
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

    fn workspace(id: u64, idx: u8, focused: bool) -> niri_ipc::Workspace {
        niri_ipc::Workspace {
            id,
            idx,
            name: None,
            output: Some("DP-1".to_owned()),
            is_urgent: false,
            is_active: focused,
            is_focused: focused,
            active_window_id: None,
        }
    }

    #[test]
    fn workspace_count_includes_a_window_moved_there() {
        let mut d = Daemon::new(Speech::default());
        let mut rec = Recorder::default();
        let ctx = Context::default();
        let t0 = Instant::now();
        let workspaces = vec![workspace(1, 1, true), workspace(2, 2, false)];
        d.on_event(Event::WorkspacesChanged { workspaces }, ctx, t0, &mut rec);
        let mut moved = window(1, "alpha");
        let mut other = window(2, "beta");
        other.workspace_id = Some(2);
        let windows = vec![moved.clone(), other];
        d.on_event(Event::WindowsChanged { windows }, ctx, t0, &mut rec);

        // newt-wm sends the workspace switch before the moved window's update.
        let e = Event::WorkspaceActivated {
            id: 2,
            focused: true,
        };
        d.on_event(e, ctx, t0, &mut rec);
        moved.workspace_id = Some(2);
        let e = Event::WindowOpenedOrChanged { window: moved };
        d.on_event(e, ctx, t0, &mut rec);
        assert!(rec.0.is_empty());

        d.tick(t0 + WORKSPACE_SETTLE, |_| true, &mut rec);
        assert_eq!(
            rec.0,
            [(Priority::Message, "Workspace 2, 2 windows".to_owned())]
        );
    }

    #[test]
    fn workspace_count_waits_for_a_late_window_update() {
        let mut d = Daemon::new(Speech::default());
        let mut rec = Recorder::default();
        let ctx = Context::default();
        let t0 = Instant::now();
        let workspaces = vec![workspace(1, 1, true), workspace(2, 2, false)];
        d.on_event(Event::WorkspacesChanged { workspaces }, ctx, t0, &mut rec);
        let mut moved = window(1, "alpha");
        let mut other = window(2, "beta");
        other.workspace_id = Some(2);
        let windows = vec![moved.clone(), other.clone()];
        d.on_event(Event::WindowsChanged { windows }, ctx, t0, &mut rec);

        let e = Event::WorkspaceActivated {
            id: 2,
            focused: true,
        };
        d.on_event(e, ctx, t0, &mut rec);
        // Another window update arrives just before the deadline...
        let t1 = t0 + WORKSPACE_SETTLE - Duration::from_millis(1);
        let e = Event::WindowOpenedOrChanged { window: other };
        d.on_event(e, ctx, t1, &mut rec);
        d.tick(t0 + WORKSPACE_SETTLE, |_| true, &mut rec);
        assert!(rec.0.is_empty());
        // ...and the moved window's own update comes after the first deadline.
        moved.workspace_id = Some(2);
        let t2 = t0 + WORKSPACE_SETTLE + Duration::from_millis(5);
        let e = Event::WindowOpenedOrChanged { window: moved };
        d.on_event(e, ctx, t2, &mut rec);
        d.tick(t2 + WORKSPACE_SETTLE, |_| true, &mut rec);
        assert_eq!(
            rec.0,
            [(Priority::Message, "Workspace 2, 2 windows".to_owned())]
        );
    }

    #[test]
    fn workspace_switch_without_moves_is_spoken_after_the_settle() {
        let mut d = Daemon::new(Speech::default());
        let mut rec = Recorder::default();
        let ctx = Context::default();
        let t0 = Instant::now();
        let workspaces = vec![workspace(1, 1, true), workspace(2, 2, false)];
        d.on_event(Event::WorkspacesChanged { workspaces }, ctx, t0, &mut rec);
        let e = Event::WorkspaceActivated {
            id: 2,
            focused: true,
        };
        d.on_event(e, ctx, t0, &mut rec);
        assert_eq!(d.next_deadline(), Some(t0 + WORKSPACE_SETTLE));
        d.tick(t0 + WORKSPACE_SETTLE, |_| true, &mut rec);
        assert_eq!(rec.0, [(Priority::Message, "Workspace 2".to_owned())]);
    }

    #[test]
    fn waiting_workspace_is_dropped_when_workspace_speech_turns_off() {
        let mut d = Daemon::new(Speech::default());
        let mut rec = Recorder::default();
        let ctx = Context::default();
        let t0 = Instant::now();
        let workspaces = vec![workspace(1, 1, true), workspace(2, 2, false)];
        d.on_event(Event::WorkspacesChanged { workspaces }, ctx, t0, &mut rec);
        let e = Event::WorkspaceActivated {
            id: 2,
            focused: true,
        };
        d.on_event(e, ctx, t0, &mut rec);
        d.set_speech(Speech {
            announce_workspace: false,
            ..Speech::default()
        });
        d.tick(t0 + WORKSPACE_SETTLE, |_| true, &mut rec);
        assert!(rec.0.is_empty());
    }

    #[test]
    fn waiting_focus_is_dropped_when_focus_speech_turns_off() {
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
        // Toggled off before the delay ran out.
        d.tick(t0 + Duration::from_secs(1), |_| false, &mut rec);
        assert!(rec.0.is_empty());

        d.on_event(Event::WindowFocusChanged { id: None }, on, t0, &mut rec);
        d.on_event(Event::WindowFocusChanged { id: Some(1) }, on, t0, &mut rec);
        d.set_speech(Speech {
            off: true,
            ..Speech::default()
        });
        assert_eq!(d.next_deadline(), None);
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

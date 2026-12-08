//! Turns newt-wm's IPC events into short sentences.
//!
//! The compositor tells Orca the same mode, minimize and scratchpad sentences (`src/a11y.rs`);
//! keep the wording in step.

use std::collections::HashMap;

use niri_config::Speech;
use niri_ipc::state::{EventStreamState, EventStreamStatePart as _};
use niri_ipc::{Event, Window};

/// Something to say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Announcement {
    /// A status change: say it now, and don't let a focus sentence cut it off.
    Status(String),
    /// Focus moved. Say it after the focus delay, if focus is still on this window then.
    Focus { window_id: u64, text: String },
    /// A workspace took focus. Say it once the window updates that follow have arrived, so the
    /// window count includes a window that moved there.
    Workspace { id: u64 },
}

/// What the announcer needs to know beyond the config.
#[derive(Debug, Clone, Copy, Default)]
pub struct Context {
    /// Focus announcements on (the config, or the runtime toggle).
    pub focus_on: bool,
    /// Orca is running.
    pub orca_running: bool,
}

#[derive(Default)]
pub struct Announcer {
    state: EventStreamState,
    /// The mode is reported once on connect; that first report isn't a change.
    mode_known: bool,
}

impl Announcer {
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(test)]
    pub fn state(&self) -> &EventStreamState {
        &self.state
    }

    pub fn handle(&mut self, event: Event, speech: &Speech, ctx: Context) -> Vec<Announcement> {
        let mut out = Vec::new();
        let focus_before = self.focused_window().map(|w| w.id);
        if speech.off {
            self.state.apply(event);
            return out;
        }

        let workspace_before = self.focused_workspace_id();

        match &event {
            Event::ModeChanged { mode } => {
                let changed = self.mode_known && self.state.mode.mode != *mode;
                self.mode_known = true;
                if changed && speech.announce_mode {
                    out.push(Announcement::Status(mode_text(mode.as_deref())));
                }
                self.state.apply(event);
            }
            Event::WindowOpenedOrChanged { window } => {
                let old = self.state.windows.windows.get(&window.id).cloned();
                let pads_before = scratchpad_states(&self.state.windows.windows);
                let window = window.clone();
                self.state.apply(event);

                if let Some(old) = old {
                    if speech.announce_minimize {
                        if !old.is_minimized && window.is_minimized {
                            let count = self
                                .state
                                .windows
                                .windows
                                .values()
                                .filter(|w| w.is_minimized)
                                .count();
                            out.push(Announcement::Status(format!(
                                "Minimized {}, {count} minimized",
                                spoken_name(&window)
                            )));
                        } else if old.is_minimized && !window.is_minimized {
                            out.push(Announcement::Status(format!(
                                "Restored {}",
                                spoken_name(&window)
                            )));
                        }
                    }
                }

                // Focus can arrive here instead of as WindowFocusChanged: newt-wm reports a window
                // that changed and took focus in one event.
                self.push_focus_change(focus_before, speech, ctx, &mut out);

                if speech.announce_scratchpad {
                    let pads_after = scratchpad_states(&self.state.windows.windows);
                    let mut names: Vec<_> = pads_after.keys().collect();
                    names.sort();
                    for name in names {
                        let (shown, has_hidden) = pads_after[name];
                        let was_shown = pads_before.get(name).is_some_and(|(s, _)| *s);
                        if shown && !was_shown {
                            out.push(Announcement::Status(format!("Scratchpad {name} shown")));
                        } else if !shown && was_shown && has_hidden {
                            out.push(Announcement::Status(format!("Scratchpad {name} hidden")));
                        }
                    }
                }
            }
            Event::WorkspaceActivated { id, focused } => {
                let (id, focused) = (*id, *focused);
                self.state.apply(event);
                if focused && speech.announce_workspace {
                    out.push(Announcement::Workspace { id });
                }
            }
            // newt-wm sends a whole new list instead of WorkspaceActivated when the same refresh
            // also added or removed a workspace.
            Event::WorkspacesChanged { .. } => {
                self.state.apply(event);
                let now = self.focused_workspace_id();
                // The first list after connecting isn't a switch.
                if speech.announce_workspace
                    && workspace_before.is_some()
                    && now != workspace_before
                {
                    if let Some(id) = now {
                        out.push(Announcement::Workspace { id });
                    }
                }
            }
            Event::WindowFocusChanged { .. } => {
                self.state.apply(event);
                self.push_focus_change(focus_before, speech, ctx, &mut out);
            }
            _ => {
                self.state.apply(event);
            }
        }

        // Orca already hears these from newt-wm.
        if speech.quiet_when_orca && ctx.orca_running {
            out.retain(|a| matches!(a, Announcement::Focus { .. }));
        }
        out
    }

    /// The focused workspace, if any.
    pub fn focused_workspace_id(&self) -> Option<u64> {
        self.state
            .workspaces
            .workspaces
            .values()
            .find(|ws| ws.is_focused)
            .map(|ws| ws.id)
    }

    fn push_focus_change(
        &self,
        before: Option<u64>,
        speech: &Speech,
        ctx: Context,
        out: &mut Vec<Announcement>,
    ) {
        let Some(now) = self.focused_window().map(|w| w.id) else {
            return;
        };
        if ctx.focus_on && before != Some(now) {
            if let Some(text) = self.window_text(now, speech) {
                out.push(Announcement::Focus {
                    window_id: now,
                    text,
                });
            }
        }
    }

    /// The focused window, if any.
    pub fn focused_window(&self) -> Option<&Window> {
        self.state.windows.windows.values().find(|w| w.is_focused)
    }

    /// "Nautilus. Downloads" for a window.
    pub fn window_text(&self, id: u64, speech: &Speech) -> Option<String> {
        let window = self.state.windows.windows.get(&id)?;
        Some(window_sentence(window, speech.max_title_length))
    }

    /// "Workspace 2, mail, 3 windows".
    pub fn workspace_text(&self, id: u64) -> Option<String> {
        let ws = self.state.workspaces.workspaces.get(&id)?;
        let mut text = format!("Workspace {}", ws.idx);
        if let Some(name) = &ws.name {
            text.push_str(", ");
            text.push_str(name);
        }
        let count = self
            .state
            .windows
            .windows
            .values()
            .filter(|w| w.workspace_id == Some(id))
            .count();
        match count {
            0 => {}
            1 => text.push_str(", 1 window"),
            n => text.push_str(&format!(", {n} windows")),
        }
        Some(text)
    }
}

/// "Nautilus. Downloads": the tidied app name, then the title cut to `max_title` characters.
pub fn window_sentence(window: &Window, max_title: u16) -> String {
    let app = spoken_app(window.app_id.as_deref());
    let title = window
        .title
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| truncate(t, usize::from(max_title)));
    match (app, title) {
        (Some(app), Some(title)) if !title.eq_ignore_ascii_case(&app) => format!("{app}. {title}"),
        (Some(app), _) => app,
        (None, Some(title)) => title,
        (None, None) => "Window".to_owned(),
    }
}

fn spoken_name(window: &Window) -> String {
    spoken_app(window.app_id.as_deref())
        .or_else(|| window.title.clone().filter(|t| !t.is_empty()))
        .unwrap_or_else(|| "Window".to_owned())
}

/// The last part of a dotted app ID, with `-` and `_` read as spaces: `org.gnome.Nautilus` is
/// "Nautilus".
pub fn spoken_app(app_id: Option<&str>) -> Option<String> {
    let app_id = app_id?;
    let last = app_id.rsplit('.').next().unwrap_or(app_id);
    let tidy = last.replace(['-', '_'], " ");
    let tidy = tidy.trim();
    (!tidy.is_empty()).then(|| capitalize(tidy))
}

fn mode_text(mode: Option<&str>) -> String {
    match mode {
        Some(name) => format!("{} mode", capitalize(name)),
        None => "Mode off".to_owned(),
    }
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let cut: String = s.chars().take(max).collect();
    // Cut at a word boundary when there is one, so a word isn't read half.
    match cut.rfind(' ') {
        Some(i) if i > max / 2 => cut[..i].to_owned(),
        _ => cut,
    }
}

/// For each scratchpad: whether any of its windows is shown, and whether any is hidden.
fn scratchpad_states(windows: &HashMap<u64, Window>) -> HashMap<String, (bool, bool)> {
    let mut pads: HashMap<String, (bool, bool)> = HashMap::new();
    for w in windows.values() {
        if let Some(name) = &w.scratchpad {
            let entry = pads.entry(name.clone()).or_default();
            // Not `workspace_id`: a window being dragged has none, yet stays shown.
            if w.is_scratchpad_hidden {
                entry.1 = true;
            } else {
                entry.0 = true;
            }
        }
    }
    pads
}

#[cfg(test)]
mod tests {
    use niri_ipc::{WindowLayout, Workspace};

    use super::*;

    fn window(id: u64, app_id: &str, title: &str, ws: Option<u64>) -> Window {
        Window {
            id,
            title: Some(title.to_owned()),
            app_id: Some(app_id.to_owned()),
            pid: None,
            workspace_id: ws,
            is_focused: false,
            is_floating: false,
            is_urgent: false,
            is_minimized: false,
            scratchpad: None,
            is_scratchpad_hidden: false,
            layout: WindowLayout {
                pos_in_scrolling_layout: None,
                tile_size: (100., 100.),
                window_size: (100, 100),
                tile_pos_in_workspace_view: None,
                window_offset_in_tile: (0., 0.),
            },
            focus_timestamp: None,
        }
    }

    fn workspace(id: u64, idx: u8, name: Option<&str>) -> Workspace {
        Workspace {
            id,
            idx,
            name: name.map(str::to_owned),
            output: Some("DP-1".to_owned()),
            is_urgent: false,
            is_active: idx == 1,
            is_focused: idx == 1,
            active_window_id: None,
        }
    }

    /// Two workspaces, three windows (Nautilus and Firefox on 1, Brave on 2), mode off.
    fn primed() -> Announcer {
        let mut a = Announcer::new();
        let s = Speech::default();
        let ctx = Context::default();
        let events = [
            Event::WorkspacesChanged {
                workspaces: vec![workspace(1, 1, None), workspace(2, 2, Some("Brave"))],
            },
            Event::WindowsChanged {
                windows: vec![
                    window(10, "org.gnome.Nautilus", "Downloads", Some(1)),
                    window(11, "firefox", "GitHub - newt-wm", Some(1)),
                    window(12, "brave-browser", "Brave", Some(2)),
                ],
            },
            Event::ModeChanged { mode: None },
        ];
        for e in events {
            assert_eq!(a.handle(e, &s, ctx), []);
        }
        a
    }

    fn status(text: &str) -> Vec<Announcement> {
        vec![Announcement::Status(text.to_owned())]
    }

    fn changed(a: &Announcer, id: u64, f: impl FnOnce(&mut Window)) -> Event {
        let mut w = a.state().windows.windows[&id].clone();
        f(&mut w);
        Event::WindowOpenedOrChanged { window: w }
    }

    #[test]
    fn first_mode_report_is_silent_then_changes_speak() {
        let mut a = Announcer::new();
        let s = Speech::default();
        let ctx = Context::default();
        assert_eq!(
            a.handle(
                Event::ModeChanged {
                    mode: Some("a11y".into())
                },
                &s,
                ctx
            ),
            []
        );
        assert_eq!(
            a.handle(
                Event::ModeChanged {
                    mode: Some("window".into())
                },
                &s,
                ctx
            ),
            status("Window mode")
        );
        assert_eq!(
            a.handle(Event::ModeChanged { mode: None }, &s, ctx),
            status("Mode off")
        );
        // Same mode again: nothing.
        assert_eq!(a.handle(Event::ModeChanged { mode: None }, &s, ctx), []);
    }

    #[test]
    fn workspace_switch() {
        let mut a = primed();
        let s = Speech::default();
        let ctx = Context::default();
        let e = Event::WorkspaceActivated {
            id: 2,
            focused: true,
        };
        assert_eq!(a.handle(e, &s, ctx), [Announcement::Workspace { id: 2 }]);
        assert_eq!(a.workspace_text(2).unwrap(), "Workspace 2, Brave, 1 window");
        let e = Event::WorkspaceActivated {
            id: 1,
            focused: true,
        };
        assert_eq!(a.handle(e, &s, ctx), [Announcement::Workspace { id: 1 }]);
        assert_eq!(a.workspace_text(1).unwrap(), "Workspace 1, 2 windows");

        // Activated on another output without focus: nothing.
        let e = Event::WorkspaceActivated {
            id: 2,
            focused: false,
        };
        assert_eq!(a.handle(e, &s, ctx), []);
    }

    #[test]
    fn workspace_switch_in_a_new_list() {
        let mut a = primed();
        let s = Speech::default();
        let ctx = Context::default();
        // Focus moved to workspace 2 and the emptied workspace 1 went away, in one refresh.
        let mut ws = workspace(2, 1, Some("Brave"));
        ws.is_focused = true;
        let e = Event::WorkspacesChanged {
            workspaces: vec![ws.clone()],
        };
        assert_eq!(a.handle(e, &s, ctx), [Announcement::Workspace { id: 2 }]);
        // The same list again: no switch.
        let e = Event::WorkspacesChanged {
            workspaces: vec![ws],
        };
        assert_eq!(a.handle(e, &s, ctx), []);
    }

    #[test]
    fn workspace_switch_quiet_while_orca_runs() {
        let mut a = primed();
        let mut s = Speech::default();
        let orca = Context {
            orca_running: true,
            ..Context::default()
        };
        let e = Event::WorkspaceActivated {
            id: 2,
            focused: true,
        };
        assert_eq!(a.handle(e.clone(), &s, orca), []);
        // Orca hears modes, minimize and scratchpads from newt-wm too.
        let mode = Event::ModeChanged {
            mode: Some("window".into()),
        };
        assert_eq!(a.handle(mode, &s, orca), []);
        let e2 = changed(&a, 11, |w| {
            w.is_minimized = true;
            w.workspace_id = None;
        });
        assert_eq!(a.handle(e2, &s, orca), []);

        s.quiet_when_orca = false;
        assert_eq!(a.handle(e, &s, orca).len(), 1);
    }

    #[test]
    fn minimize_and_restore() {
        let mut a = primed();
        let s = Speech::default();
        let ctx = Context::default();

        let e = changed(&a, 11, |w| {
            w.is_minimized = true;
            w.workspace_id = None;
        });
        assert_eq!(
            a.handle(e, &s, ctx),
            status("Minimized Firefox, 1 minimized")
        );

        let e = changed(&a, 10, |w| {
            w.is_minimized = true;
            w.workspace_id = None;
        });
        assert_eq!(
            a.handle(e, &s, ctx),
            status("Minimized Nautilus, 2 minimized")
        );

        let e = changed(&a, 11, |w| {
            w.is_minimized = false;
            w.workspace_id = Some(1);
        });
        assert_eq!(a.handle(e, &s, ctx), status("Restored Firefox"));

        // A title change on a minimized window says nothing.
        let e = changed(&a, 10, |w| w.title = Some("Other".into()));
        assert_eq!(a.handle(e, &s, ctx), []);
    }

    #[test]
    fn opening_minimized_is_silent() {
        let mut a = primed();
        let mut w = window(20, "mail-bridge", "Bridge", None);
        w.is_minimized = true;
        let e = Event::WindowOpenedOrChanged { window: w };
        assert_eq!(a.handle(e, &Speech::default(), Context::default()), []);
    }

    #[test]
    fn scratchpad_show_and_hide_speak_once() {
        let mut a = primed();
        let s = Speech::default();
        let ctx = Context::default();

        // Two windows hidden in "magic".
        let hide = |w: &mut Window| {
            w.workspace_id = None;
            w.is_scratchpad_hidden = true;
        };
        let show = |w: &mut Window| {
            w.workspace_id = Some(1);
            w.is_scratchpad_hidden = false;
        };
        for id in [10, 11] {
            let e = changed(&a, id, |w| {
                w.scratchpad = Some("magic".into());
                hide(w);
            });
            assert_eq!(a.handle(e, &s, ctx), []);
        }

        // Shown: the first window shown says it, the second doesn't.
        let e = changed(&a, 10, show);
        assert_eq!(a.handle(e, &s, ctx), status("Scratchpad magic shown"));
        let e = changed(&a, 11, show);
        assert_eq!(a.handle(e, &s, ctx), []);

        // Hidden: only once the last one is hidden.
        let e = changed(&a, 10, hide);
        assert_eq!(a.handle(e, &s, ctx), []);
        let e = changed(&a, 11, hide);
        assert_eq!(a.handle(e, &s, ctx), status("Scratchpad magic hidden"));
    }

    #[test]
    fn dragging_a_scratchpad_window_is_not_hiding_it() {
        let mut a = primed();
        let s = Speech::default();
        let ctx = Context::default();
        let e = changed(&a, 10, |w| w.scratchpad = Some("magic".into()));
        assert_eq!(a.handle(e, &s, ctx), status("Scratchpad magic shown"));
        // While dragged, the window has no workspace but is still shown.
        let e = changed(&a, 10, |w| w.workspace_id = None);
        assert_eq!(a.handle(e, &s, ctx), []);
        let e = changed(&a, 10, |w| w.workspace_id = Some(1));
        assert_eq!(a.handle(e, &s, ctx), []);
    }

    #[test]
    fn focus_only_when_on() {
        let mut a = primed();
        let s = Speech::default();
        let e = Event::WindowFocusChanged { id: Some(10) };
        assert_eq!(a.handle(e, &s, Context::default()), []);
        let e = Event::WindowFocusChanged { id: Some(11) };

        let on = Context {
            focus_on: true,
            ..Context::default()
        };
        assert_eq!(
            a.handle(e, &s, on),
            [Announcement::Focus {
                window_id: 11,
                text: "Firefox. GitHub - newt-wm".to_owned()
            }]
        );
        assert_eq!(a.handle(Event::WindowFocusChanged { id: None }, &s, on), []);
    }

    #[test]
    fn focus_carried_by_a_window_change() {
        let mut a = primed();
        let on = Context {
            focus_on: true,
            ..Context::default()
        };
        // A scratchpad window shown and focused in one event.
        let e = changed(&a, 12, |w| {
            w.is_focused = true;
            w.workspace_id = Some(1);
        });
        assert_eq!(
            a.handle(e, &Speech::default(), on),
            [Announcement::Focus {
                window_id: 12,
                text: "Brave browser. Brave".to_owned()
            }]
        );
        // The same window changing again while focused: no repeat.
        let e = changed(&a, 12, |w| w.title = Some("New tab".into()));
        assert_eq!(a.handle(e, &Speech::default(), on), []);
    }

    #[test]
    fn switches_turn_things_off() {
        let mut a = primed();
        let s = Speech {
            announce_workspace: false,
            announce_mode: false,
            announce_minimize: false,
            ..Speech::default()
        };
        let ctx = Context::default();
        let e = Event::WorkspaceActivated {
            id: 2,
            focused: true,
        };
        assert_eq!(a.handle(e, &s, ctx), []);
        let e = Event::ModeChanged {
            mode: Some("window".into()),
        };
        assert_eq!(a.handle(e, &s, ctx), []);
        let e = changed(&a, 11, |w| w.is_minimized = true);
        assert_eq!(a.handle(e, &s, ctx), []);

        let off = Speech {
            off: true,
            ..Speech::default()
        };
        let e = Event::ModeChanged { mode: None };
        assert_eq!(a.handle(e, &off, ctx), []);
        // State still tracks while off.
        assert_eq!(a.state().mode.mode, None);
    }

    #[test]
    fn sentences() {
        let w = window(1, "org.gnome.Nautilus", "Downloads", None);
        assert_eq!(window_sentence(&w, 80), "Nautilus. Downloads");

        let w = window(1, "firefox", "Firefox", None);
        assert_eq!(window_sentence(&w, 80), "Firefox");

        let w = window(1, "brave-browser", "a very long title that goes on", None);
        assert_eq!(window_sentence(&w, 16), "Brave browser. a very long");

        let mut w = window(1, "", "Only title", None);
        w.app_id = None;
        assert_eq!(window_sentence(&w, 80), "Only title");
        w.title = None;
        assert_eq!(window_sentence(&w, 80), "Window");
    }
}

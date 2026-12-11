use std::sync::mpsc;
use std::thread;

use accesskit::{
    ActionHandler, ActionRequest, ActivationHandler, DeactivationHandler, Live, Node, NodeId, Role,
    Tree, TreeUpdate,
};
use accesskit_unix::Adapter;
use calloop::LoopHandle;
use niri_config::MruScope;

use crate::layout::workspace::WorkspaceId;
use crate::niri::{KeyboardFocus, Niri, State};
use crate::utils::with_toplevel_role;
use crate::window::mapped::MappedId;

const ID_ROOT: NodeId = NodeId(0);
const ID_ANNOUNCEMENT: NodeId = NodeId(1);
const ID_SCREENSHOT_UI: NodeId = NodeId(2);
const ID_EXIT_CONFIRM_DIALOG: NodeId = NodeId(3);
const ID_OVERVIEW: NodeId = NodeId(4);
const ID_MRU: NodeId = NodeId(5);

pub struct A11y {
    event_loop: LoopHandle<'static, State>,
    focus: NodeId,
    workspace_id: Option<WorkspaceId>,
    mru_selection: Option<MappedId>,
    mru_scope: Option<MruScope>,
    last_mru_title: String,
    last_announcement: String,
    /// Modes, minimized windows and scratchpads as of the last refresh, to announce changes.
    hidden: Option<HiddenSnapshot>,
    to_accesskit: Option<mpsc::SyncSender<TreeUpdate>>,
}

enum Msg {
    InitialTree,
    Deactivate,
    Action(ActionRequest),
}

impl A11y {
    pub fn new(event_loop: LoopHandle<'static, State>) -> Self {
        Self {
            event_loop,
            focus: ID_ROOT,
            workspace_id: None,
            mru_selection: None,
            mru_scope: None,
            last_mru_title: String::new(),
            last_announcement: String::new(),
            hidden: None,
            to_accesskit: None,
        }
    }

    pub fn start(&mut self) {
        let (tx, rx) = calloop::channel::channel();
        let (to_accesskit, from_main) = mpsc::sync_channel::<TreeUpdate>(8);

        // The adapter has a tendency to deadlock, so put it on a thread for now...
        let handler = Handler { tx };
        let res = thread::Builder::new()
            .name("AccessKit Adapter".to_owned())
            .spawn(move || {
                let mut adapter = Adapter::new(handler.clone(), handler.clone(), handler);
                while let Ok(tree) = from_main.recv() {
                    let is_focused = tree.focus != ID_ROOT;
                    adapter.update_if_active(move || tree);
                    adapter.update_window_focus_state(is_focused);
                }
            });

        match res {
            Ok(_handle) => {}
            Err(err) => {
                warn!("error spawning the AccessKit adapter thread: {err:?}");
                return;
            }
        }

        self.event_loop
            .insert_source(rx, |e, _, state| match e {
                calloop::channel::Event::Msg(msg) => state.niri.on_a11y_msg(msg),
                calloop::channel::Event::Closed => (),
            })
            .unwrap();

        self.to_accesskit = Some(to_accesskit);
    }

    fn update_tree(&mut self, tree: TreeUpdate) {
        trace!("updating tree: {tree:?}");
        self.focus = tree.focus;

        let Some(tx) = &mut self.to_accesskit else {
            return;
        };
        match tx.try_send(tree) {
            Ok(()) => {}
            Err(mpsc::TrySendError::Full(_)) => {
                warn!("AccessKit channel is full, it probably deadlocked; disconnecting");
                self.to_accesskit = None;
            }
            Err(mpsc::TrySendError::Disconnected(_)) => {
                warn!("AccessKit channel disconnected");
                self.to_accesskit = None;
            }
        }
    }
}

impl Niri {
    pub fn refresh_a11y(&mut self) {
        if self.a11y.to_accesskit.is_none() {
            return;
        }

        let _span = tracy_client::span!("refresh_a11y");

        let mut announcement = None;
        let ws_id = self.layout.active_workspace().map(|ws| ws.id());
        if let Some(ws_id) = ws_id {
            if self.a11y.workspace_id != Some(ws_id) {
                let (_, idx, ws) = self
                    .layout
                    .workspaces()
                    .find(|(_, _, ws)| ws.id() == ws_id)
                    .unwrap();

                let mut buf = format!("Workspace {}", idx + 1);
                if let Some(name) = ws.name() {
                    buf.push(' ');
                    buf.push_str(name);
                }

                announcement = Some(buf);
            }
        }
        self.a11y.workspace_id = ws_id;

        // newt-wm: announce modes, minimize and scratchpads, which Orca can't see otherwise.
        let hidden = self.hidden_snapshot();
        if let Some(old) = &self.a11y.hidden {
            if let Some(text) = hidden_changes_text(old, &hidden) {
                announcement = Some(match announcement {
                    Some(ws) => format!("{ws}. {text}"),
                    None => text,
                });
            }
        }
        self.a11y.hidden = Some(hidden);

        let focus = self.a11y_focus();

        // Check if the MRU selection changed.
        let mut update_mru_selection = false;
        if focus == ID_MRU {
            let current = self.window_mru_ui.current_window_id();
            if self.a11y.mru_selection != current {
                update_mru_selection = true;
                self.a11y.mru_selection = current;
            }

            // If there's no window title to announce, check if there's a scope change.
            let scope = self.window_mru_ui.scope();
            if !update_mru_selection && self.a11y.mru_scope != Some(scope) {
                announcement = Some(self.window_mru_ui.a11y_scope_text());
            }
            self.a11y.mru_scope = Some(scope);
        } else {
            self.a11y.mru_scope = None;
            self.a11y.mru_selection = None;
        }

        let update_focus = self.a11y.focus != focus;

        if !(announcement.is_some() || update_focus || update_mru_selection) {
            return;
        }

        let mut nodes = Vec::new();

        if let Some(mut announcement) = announcement {
            // Work around having to change node value for it to get announced.
            if announcement == self.a11y.last_announcement {
                announcement.push(' ');
            }
            self.a11y.last_announcement = announcement.clone();

            let mut node = Node::new(Role::Label);
            node.set_value(announcement);
            node.set_live(Live::Polite);
            nodes.push((ID_ANNOUNCEMENT, node));
        }

        if focus == ID_MRU {
            // Ideally MRU would be a Group with a child Button for a window, but I've no idea how
            // to make it work reliably. When I did it that way, there were two issues:
            //
            // 1. Alt-Tab would always start reading from "Recent windows grouping" instead of the
            //    window title.
            // 2. When Alt-Tab became empty (e.g. switching scope to something empty), Orca would
            //    completely stop reading any child buttons for the remainder of the session.
            //
            // I've no idea what to do about these and where they even come from. So, just flip the
            // MRU node between Group and Button, which seems to work fine.
            if update_mru_selection {
                if let Some(id) = self.a11y.mru_selection {
                    if let Some((_, mapped)) = self.layout.windows().find(|(_, m)| m.id() == id) {
                        with_toplevel_role(mapped.toplevel(), |role| {
                            let mut title = role.title.as_deref().unwrap_or("Unknown").to_owned();
                            // Change title on match to ensure we announce same-titled windows.
                            if self.a11y.last_mru_title == title {
                                title.push(' ');
                            }
                            self.a11y.last_mru_title = title;

                            let mut mru = Node::new(Role::Button);
                            mru.set_label(&*self.a11y.last_mru_title);
                            nodes.push((ID_MRU, mru));
                        });
                    }
                } else {
                    let mut mru = Node::new(Role::Group);
                    // Announce the current scope in the empty text to make it clear.
                    let scope = self.window_mru_ui.a11y_scope_text();
                    mru.set_label(format!("Recent windows empty, {scope}"));
                    nodes.push((ID_MRU, mru));
                }
            }
        }

        let update = TreeUpdate {
            nodes,
            tree: None,
            focus,
        };

        self.a11y.update_tree(update);
    }

    fn hidden_snapshot(&self) -> HiddenSnapshot {
        let mut snapshot = HiddenSnapshot {
            mode: self.active_mode.as_ref().map(|m| m.name.clone()),
            ..HiddenSnapshot::default()
        };
        for (_, mapped) in self.layout.windows() {
            snapshot.windows.push(mapped.id());
        }
        for mapped in self.layout.minimized_windows() {
            let name = with_toplevel_role(mapped.toplevel(), |role| {
                spoken_window_name(role.app_id.as_deref(), role.title.as_deref())
            });
            snapshot.minimized.push((mapped.id(), name));
        }
        for (name, shown, has_hidden) in self.layout.scratchpad_states() {
            snapshot
                .scratchpads
                .push((name.to_owned(), shown, has_hidden));
        }
        snapshot
    }

    pub fn a11y_announce(&mut self, mut announcement: String) {
        if self.a11y.to_accesskit.is_none() {
            return;
        }

        let _span = tracy_client::span!("a11y_announce");

        // Work around having to change node value for it to get announced.
        if announcement == self.a11y.last_announcement {
            announcement.push(' ');
        }
        self.a11y.last_announcement = announcement.clone();

        let mut node = Node::new(Role::Label);
        node.set_value(announcement);
        node.set_live(Live::Polite);

        let update = TreeUpdate {
            nodes: vec![(ID_ANNOUNCEMENT, node)],
            tree: None,
            focus: self.a11y.focus,
        };

        self.a11y.update_tree(update);
    }

    pub fn a11y_announce_config_error(&mut self) {
        if self.a11y.to_accesskit.is_none() {
            return;
        }

        self.a11y_announce(crate::ui::config_error_notification::error_text(false));
    }

    pub fn a11y_announce_hotkey_overlay(&mut self) {
        if self.a11y.to_accesskit.is_none() {
            return;
        }

        self.a11y_announce(self.hotkey_overlay.a11y_text());
    }

    fn a11y_focus(&self) -> NodeId {
        match self.keyboard_focus {
            KeyboardFocus::ScreenshotUi => ID_SCREENSHOT_UI,
            KeyboardFocus::ExitConfirmDialog => ID_EXIT_CONFIRM_DIALOG,
            KeyboardFocus::Overview => ID_OVERVIEW,
            KeyboardFocus::Mru => ID_MRU,
            _ => ID_ROOT,
        }
    }

    fn on_a11y_msg(&mut self, msg: Msg) {
        match msg {
            Msg::InitialTree => {
                let tree = self.a11y_build_full_tree();
                trace!("sending initial tree: {tree:?}");
                self.a11y.update_tree(tree);
            }
            Msg::Deactivate => {
                trace!("deactivate");
            }
            Msg::Action(request) => {
                trace!("request: {request:?}");
            }
        }
    }

    fn a11y_build_full_tree(&self) -> TreeUpdate {
        let mut node = Node::new(Role::Label);
        node.set_live(Live::Polite);

        let mut screenshot_ui = Node::new(Role::Group);
        screenshot_ui.set_label("Screenshot UI");

        let exit_confirm_dialog = crate::ui::exit_confirm_dialog::a11y_node();

        let mut overview = Node::new(Role::Group);
        overview.set_label("Overview");

        let mut mru = Node::new(Role::Group);
        mru.set_label("Recent windows");

        let mut root = Node::new(Role::Window);
        root.set_children(vec![
            ID_ANNOUNCEMENT,
            ID_SCREENSHOT_UI,
            ID_EXIT_CONFIRM_DIALOG,
            ID_OVERVIEW,
            ID_MRU,
        ]);

        let tree = Tree {
            root: ID_ROOT,
            toolkit_name: Some(String::from("niri")),
            toolkit_version: None,
        };

        let focus = self.a11y_focus();

        // NOTE: we don't fill in current MRU selection here to avoid duplicating code; it should
        // get updated right away anyway.

        TreeUpdate {
            nodes: vec![
                (ID_ROOT, root),
                (ID_ANNOUNCEMENT, node),
                (ID_SCREENSHOT_UI, screenshot_ui),
                (ID_EXIT_CONFIRM_DIALOG, exit_confirm_dialog),
                (ID_OVERVIEW, overview),
                (ID_MRU, mru),
            ],
            tree: Some(tree),
            focus,
        }
    }
}

#[derive(Clone)]
struct Handler {
    tx: calloop::channel::Sender<Msg>,
}

impl ActivationHandler for Handler {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        let _ = self.tx.send(Msg::InitialTree);
        None
    }
}

impl DeactivationHandler for Handler {
    fn deactivate_accessibility(&mut self) {
        let _ = self.tx.send(Msg::Deactivate);
    }
}

impl ActionHandler for Handler {
    fn do_action(&mut self, request: ActionRequest) {
        let _ = self.tx.send(Msg::Action(request));
    }
}

/// The parts of newt-wm state that get announced when they change.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HiddenSnapshot {
    pub mode: Option<String>,
    /// Every window, to tell a restored window from a closed one.
    pub windows: Vec<MappedId>,
    /// Minimized windows and their spoken names.
    pub minimized: Vec<(MappedId, String)>,
    /// Scratchpad name, whether it is shown, whether it has hidden windows.
    pub scratchpads: Vec<(String, bool, bool)>,
}

/// A short sentence for what changed between two snapshots, if anything worth saying did.
///
/// newt-speak says the same sentences; keep the wording in step with its announcer.
pub fn hidden_changes_text(old: &HiddenSnapshot, new: &HiddenSnapshot) -> Option<String> {
    let mut parts = Vec::new();

    if old.mode != new.mode {
        parts.push(match &new.mode {
            Some(name) => format!("{} mode", capitalize(name)),
            None => "Mode off".to_owned(),
        });
    }

    let was_minimized = |id: &MappedId| old.minimized.iter().any(|(m, _)| m == id);
    let is_minimized = |id: &MappedId| new.minimized.iter().any(|(m, _)| m == id);

    let mut minimized_any = false;
    // Oldest first, so several at once are read in the order they happened.
    for (id, name) in new.minimized.iter().rev() {
        // A window that opens minimized (a background app) isn't news.
        if !was_minimized(id) && old.windows.contains(id) {
            parts.push(format!("Minimized {name}"));
            minimized_any = true;
        }
    }
    if minimized_any {
        let count = new.minimized.len();
        if let Some(last) = parts.last_mut() {
            last.push_str(&format!(", {count} minimized"));
        }
    }
    for (id, name) in &old.minimized {
        if !is_minimized(id) && new.windows.contains(id) {
            parts.push(format!("Restored {name}"));
        }
    }

    for (name, shown, has_hidden) in &new.scratchpads {
        let was_shown = old.scratchpads.iter().any(|(n, s, _)| n == name && *s);
        if *shown && !was_shown {
            parts.push(format!("Scratchpad {name} shown"));
        } else if !*shown && was_shown && *has_hidden {
            parts.push(format!("Scratchpad {name} hidden"));
        }
    }

    (!parts.is_empty()).then(|| parts.join(". "))
}

/// How a window is named aloud: its app, tidied (`org.gnome.Nautilus` reads "Nautilus"), or its
/// title when it has no app ID.
pub fn spoken_window_name(app_id: Option<&str>, title: Option<&str>) -> String {
    if let Some(app_id) = app_id.filter(|a| !a.is_empty()) {
        let last = app_id.rsplit('.').next().unwrap_or(app_id);
        let tidy = last.replace(['-', '_'], " ");
        let tidy = tidy.trim();
        if !tidy.is_empty() {
            return capitalize(tidy);
        }
    }
    title
        .filter(|t| !t.is_empty())
        .unwrap_or("Window")
        .to_owned()
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: usize) -> MappedId {
        static IDS: std::sync::OnceLock<Vec<MappedId>> = std::sync::OnceLock::new();
        IDS.get_or_init(|| (0..4).map(|_| MappedId::next()).collect())[n]
    }

    fn snapshot() -> HiddenSnapshot {
        HiddenSnapshot {
            mode: None,
            windows: vec![id(1), id(2), id(3)],
            minimized: Vec::new(),
            scratchpads: Vec::new(),
        }
    }

    #[test]
    fn nothing_changed_says_nothing() {
        assert_eq!(hidden_changes_text(&snapshot(), &snapshot()), None);
    }

    #[test]
    fn modes() {
        let old = snapshot();
        let mut new = snapshot();
        new.mode = Some("window".to_owned());
        assert_eq!(
            hidden_changes_text(&old, &new).as_deref(),
            Some("Window mode")
        );
        assert_eq!(hidden_changes_text(&new, &old).as_deref(), Some("Mode off"));

        let mut other = snapshot();
        other.mode = Some("a11y".to_owned());
        assert_eq!(
            hidden_changes_text(&new, &other).as_deref(),
            Some("A11y mode")
        );
    }

    #[test]
    fn minimize_and_restore() {
        let old = snapshot();
        let mut new = snapshot();
        new.minimized = vec![
            (id(2), "Firefox".to_owned()),
            (id(1), "Nautilus".to_owned()),
        ];
        let mut one = snapshot();
        one.minimized = vec![(id(1), "Nautilus".to_owned())];

        assert_eq!(
            hidden_changes_text(&one, &new).as_deref(),
            Some("Minimized Firefox, 2 minimized")
        );
        // Two at once are read oldest first; the count goes on the last one.
        assert_eq!(
            hidden_changes_text(&old, &new).as_deref(),
            Some("Minimized Nautilus. Minimized Firefox, 2 minimized")
        );
        assert_eq!(
            hidden_changes_text(&new, &one).as_deref(),
            Some("Restored Firefox")
        );
    }

    #[test]
    fn opening_minimized_is_not_announced() {
        let mut old = snapshot();
        old.windows.retain(|w| *w != id(3));
        let mut new = snapshot();
        new.minimized = vec![(id(3), "Mail".to_owned())];
        assert_eq!(hidden_changes_text(&old, &new), None);
    }

    #[test]
    fn closing_a_minimized_window_is_not_a_restore() {
        let mut old = snapshot();
        old.minimized = vec![(id(2), "Firefox".to_owned())];
        let mut new = snapshot();
        new.windows.retain(|w| *w != id(2));
        assert_eq!(hidden_changes_text(&old, &new), None);
    }

    #[test]
    fn scratchpads() {
        let mut hidden = snapshot();
        hidden.scratchpads = vec![("magic".to_owned(), false, true)];
        let mut shown = snapshot();
        shown.scratchpads = vec![("magic".to_owned(), true, false)];

        assert_eq!(
            hidden_changes_text(&hidden, &shown).as_deref(),
            Some("Scratchpad magic shown")
        );
        assert_eq!(
            hidden_changes_text(&shown, &hidden).as_deref(),
            Some("Scratchpad magic hidden")
        );

        // Its last shown window closing is not "hidden".
        let mut empty = snapshot();
        empty.scratchpads = vec![("magic".to_owned(), false, false)];
        assert_eq!(hidden_changes_text(&shown, &empty), None);

        // A new scratchpad created hidden says nothing.
        assert_eq!(hidden_changes_text(&snapshot(), &hidden), None);
    }

    #[test]
    fn spoken_names() {
        assert_eq!(
            spoken_window_name(Some("org.gnome.Nautilus"), None),
            "Nautilus"
        );
        assert_eq!(
            spoken_window_name(Some("brave-browser"), Some("x")),
            "Brave browser"
        );
        assert_eq!(spoken_window_name(Some("firefox"), Some("x")), "Firefox");
        assert_eq!(spoken_window_name(None, Some("My title")), "My title");
        assert_eq!(spoken_window_name(Some(""), None), "Window");
    }
}

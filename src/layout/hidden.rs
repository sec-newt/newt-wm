//! Hidden windows: minimize and named scratchpads.
//!
//! A hidden window is taken out of its workspace and kept here as a [`RemovedTile`], so it keeps
//! its size, its tiled/floating state and its floating position. Hidden windows live on the
//! [`Layout`] itself, not on a monitor, so they survive outputs coming and going.
//!
//! Hidden windows still count as being in the layout: `windows()`, `with_windows()`,
//! `has_window()` and friends report them, with no output and no workspace.

use std::mem;

use super::monitor::MonitorAddWindowTarget;
use super::tile::Tile;
use super::workspace::WorkspaceId;
use super::{ActivateWindow, InteractiveMoveState, Layout, LayoutElement, MonitorSet, RemovedTile};
use crate::utils::transaction::Transaction;

/// A minimized window.
#[derive(Debug)]
pub struct MinimizedTile<W: LayoutElement> {
    removed: RemovedTile<W>,
    /// The workspace the window was minimized from.
    origin: Option<WorkspaceId>,
}

/// A named scratchpad.
///
/// At most one of `hidden` and `shown` is non-empty: a scratchpad is either hidden or shown.
#[derive(Debug)]
pub struct Scratchpad<W: LayoutElement> {
    pub name: String,
    /// Hidden windows, most recently focused last.
    hidden: Vec<RemovedTile<W>>,
    /// Ids of the windows shown as floating on some workspace.
    ///
    /// Updated lazily: windows that stopped floating are dropped the next time the scratchpad is
    /// used (see `prune_scratchpads()`). Windows that close are dropped right away.
    shown: Vec<W::Id>,
}

impl<W: LayoutElement> Layout<W> {
    /// Minimizes a window, or the active window when `None`.
    ///
    /// Focus moves the way it would if the window closed. Minimizing a hidden window does
    /// nothing. A window shown in a scratchpad leaves the scratchpad.
    pub fn minimize_window(&mut self, window: Option<&W::Id>) {
        let Some(id) = self.resolve_window(window) else {
            return;
        };
        if self.is_hidden(&id) {
            return;
        }

        let Some((removed, origin)) = self.hide_window(&id) else {
            return;
        };
        self.minimized.push(MinimizedTile {
            removed,
            origin: Some(origin),
        });
    }

    /// Restores the most recently minimized window and returns its id.
    pub fn restore_minimized(&mut self) -> Option<W::Id> {
        let id = self.minimized.last()?.removed.tile.window().id().clone();
        self.restore_window(&id).then_some(id)
    }

    /// Restores a minimized window and focuses it.
    ///
    /// It goes to the active monitor's active workspace, or, with
    /// `restore_to_original_workspace`, back to the workspace it came from if that still exists.
    /// A tiled window becomes a new column right of the active column. A floating window goes back
    /// to its floating position.
    ///
    /// Returns `false` if the window is not minimized or there are no outputs.
    pub fn restore_window(&mut self, window: &W::Id) -> bool {
        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &mut self.monitor_set
        else {
            return false;
        };

        let Some(idx) = self
            .minimized
            .iter()
            .position(|m| m.removed.tile.window().id() == window)
        else {
            return false;
        };
        let MinimizedTile { removed, origin } = self.minimized.remove(idx);

        let original = origin
            .filter(|_| self.options.restore_to_original_workspace)
            .and_then(|ws_id| {
                monitors
                    .iter()
                    .position(|mon| mon.workspaces.iter().any(|ws| ws.id() == ws_id))
                    .map(|mon_idx| (mon_idx, ws_id))
            });
        let (mon_idx, ws_id) = original.unwrap_or_else(|| {
            let mon = &monitors[*active_monitor_idx];
            (
                *active_monitor_idx,
                mon.workspaces[mon.active_workspace_idx].id(),
            )
        });

        // A floating window that was fullscreen or maximized comes out of the scrolling layout
        // with `is_floating == false`; keep it floating once it is unfullscreened.
        let is_floating = removed.is_floating || removed.tile.restore_to_floating;
        monitors[mon_idx].add_tile(
            removed.tile,
            MonitorAddWindowTarget::Workspace {
                id: ws_id,
                column_idx: None,
            },
            ActivateWindow::Yes,
            true,
            removed.width,
            removed.is_full_width,
            is_floating,
        );
        *active_monitor_idx = mon_idx;

        true
    }

    pub fn is_minimized(&self, window: &W::Id) -> bool {
        self.minimized
            .iter()
            .any(|m| m.removed.tile.window().id() == window)
    }

    /// Minimized windows, most recently minimized first.
    pub fn minimized_windows(&self) -> impl Iterator<Item = &W> {
        self.minimized.iter().rev().map(|m| m.removed.tile.window())
    }

    /// Puts a window, or the active window when `None`, into the named scratchpad.
    ///
    /// If the scratchpad is hidden, the window is hidden with it. If it is shown, the window
    /// joins it as a floating window in place. Hidden windows are left alone.
    pub fn move_window_to_scratchpad(&mut self, window: Option<&W::Id>, name: &str) {
        let Some(id) = self.resolve_window(window) else {
            return;
        };
        if self.is_hidden(&id) || self.is_interactively_moving(&id) {
            return;
        }

        self.prune_scratchpads();
        let idx = self.scratchpad_idx_or_create(name);
        let pad = &self.scratchpads[idx];
        if pad.shown.contains(&id) {
            return;
        }

        if pad.shown.is_empty() {
            let Some((mut removed, _)) = self.hide_window(&id) else {
                return;
            };
            removed.is_floating = true;
            self.scratchpads[idx].hidden.push(removed);
        } else {
            self.set_window_floating(Some(&id), true);
            if self.is_floating_in_workspace(&id) {
                self.forget_shown(&id);
                self.scratchpads[idx].shown.push(id);
            }
        }
    }

    /// Shows, hides, or brings over the named scratchpad.
    ///
    /// - Hidden: shows its windows as floating on the active workspace and focuses the most
    ///   recently focused one.
    /// - Shown with all its windows on the active workspace: hides them.
    /// - Shown elsewhere: brings its windows to the active workspace and focuses them.
    pub fn toggle_scratchpad(&mut self, name: &str) {
        if matches!(self.monitor_set, MonitorSet::NoOutputs { .. }) {
            return;
        }

        self.prune_scratchpads();
        let Some(idx) = self.scratchpads.iter().position(|pad| pad.name == name) else {
            return;
        };

        let shown = self.scratchpads[idx].shown.clone();
        // Hiding or moving a window mid-drag is not possible; wait for the drop.
        if shown.iter().any(|id| self.is_interactively_moving(id)) {
            return;
        }
        if shown.is_empty() {
            self.show_scratchpad(idx);
            return;
        }

        let active_ws = self.active_workspace().map(|ws| ws.id());
        let all_here = shown
            .iter()
            .all(|id| self.workspace_id_of(id) == active_ws && active_ws.is_some());
        if all_here {
            self.hide_scratchpad(idx);
        } else {
            self.bring_scratchpad_here(&shown);
        }
    }

    /// Shows the scratchpad that holds this window hidden, so that the window can be activated.
    ///
    /// Does nothing for a window that is not hidden in a scratchpad.
    pub(super) fn show_scratchpad_of(&mut self, window: &W::Id) {
        let idx = self.scratchpads.iter().position(|pad| {
            pad.hidden
                .iter()
                .any(|removed| removed.tile.window().id() == window)
        });
        if let Some(idx) = idx {
            self.show_scratchpad(idx);
        }
    }

    /// The scratchpad a window is in, and whether it is hidden.
    pub fn scratchpad_of(&self, window: &W::Id) -> Option<(&str, bool)> {
        for pad in &self.scratchpads {
            if pad.hidden.iter().any(|r| r.tile.window().id() == window) {
                return Some((&pad.name, true));
            }
            if pad.shown.contains(window)
                && (self.is_floating_in_workspace(window) || self.is_interactively_moving(window))
            {
                return Some((&pad.name, false));
            }
        }
        None
    }

    /// Tells every window which scratchpad it's in, so `in-scratchpad` window rules follow
    /// membership changes (moving in, floating out, closing) and not only the state at map time.
    pub(super) fn sync_scratchpad_membership(&mut self) {
        if self.scratchpads.is_empty() {
            return;
        }

        let mut members: Vec<(W::Id, String)> = Vec::new();
        for pad in &self.scratchpads {
            for id in &pad.shown {
                if self.is_floating_in_workspace(id) || self.is_interactively_moving(id) {
                    members.push((id.clone(), pad.name.clone()));
                }
            }
            for removed in &pad.hidden {
                members.push((removed.tile.window().id().clone(), pad.name.clone()));
            }
        }

        self.with_windows_mut(|win, _| {
            let name = members
                .iter()
                .find(|(id, _)| id == win.id())
                .map(|(_, name)| name.as_str());
            win.set_scratchpad(name);
        });
    }

    /// Each scratchpad's name, whether any of its windows is shown, and whether any is hidden.
    pub fn scratchpad_states(&self) -> impl Iterator<Item = (&str, bool, bool)> {
        self.scratchpads.iter().map(|pad| {
            let shown = pad
                .shown
                .iter()
                .any(|id| self.is_floating_in_workspace(id) || self.is_interactively_moving(id));
            (pad.name.as_str(), shown, !pad.hidden.is_empty())
        })
    }

    pub(super) fn hidden_tiles(&self) -> impl Iterator<Item = &Tile<W>> {
        let minimized = self.minimized.iter().map(|m| &m.removed.tile);
        let scratchpads = self
            .scratchpads
            .iter()
            .flat_map(|pad| pad.hidden.iter().map(|r| &r.tile));
        minimized.chain(scratchpads)
    }

    pub(super) fn hidden_tiles_mut(&mut self) -> impl Iterator<Item = &mut Tile<W>> {
        let minimized = self.minimized.iter_mut().map(|m| &mut m.removed.tile);
        let scratchpads = self
            .scratchpads
            .iter_mut()
            .flat_map(|pad| pad.hidden.iter_mut().map(|r| &mut r.tile));
        minimized.chain(scratchpads)
    }

    /// Whether the window is minimized or hidden in a scratchpad.
    pub fn is_hidden(&self, window: &W::Id) -> bool {
        self.hidden_tiles().any(|tile| tile.window().id() == window)
    }

    /// Removes a hidden window from hidden storage, for when it closes.
    pub(super) fn take_hidden(&mut self, window: &W::Id) -> Option<RemovedTile<W>> {
        if let Some(idx) = self
            .minimized
            .iter()
            .position(|m| m.removed.tile.window().id() == window)
        {
            return Some(self.minimized.remove(idx).removed);
        }

        for pad in &mut self.scratchpads {
            if let Some(idx) = pad
                .hidden
                .iter()
                .position(|r| r.tile.window().id() == window)
            {
                return Some(pad.hidden.remove(idx));
            }
        }

        None
    }

    /// Drops a window from every scratchpad's shown list.
    pub(super) fn forget_shown(&mut self, window: &W::Id) {
        for pad in &mut self.scratchpads {
            pad.shown.retain(|id| id != window);
        }
    }

    #[cfg(test)]
    pub(super) fn verify_hidden_invariants(&self, workspace_window_ids: &[W::Id]) {
        let mut seen = workspace_window_ids.to_vec();
        for tile in self.hidden_tiles() {
            assert_eq!(
                self.clock, tile.clock,
                "hidden tile must share the layout clock"
            );

            let id = tile.window().id();
            assert!(
                !seen.contains(id),
                "window id must be unique across the layout"
            );
            seen.push(id.clone());
        }

        let mut seen_names = Vec::new();
        let mut seen_shown = Vec::new();
        for pad in &self.scratchpads {
            assert!(
                !seen_names.contains(&&pad.name),
                "scratchpad names must be unique"
            );
            seen_names.push(&pad.name);

            assert!(
                pad.hidden.is_empty() || pad.shown.is_empty(),
                "a scratchpad is either hidden or shown"
            );

            for removed in &pad.hidden {
                assert!(removed.is_floating, "scratchpad windows must be floating");
            }

            for id in &pad.shown {
                assert!(
                    !seen_shown.contains(&id),
                    "a window can be shown in only one scratchpad"
                );
                seen_shown.push(id);

                assert!(
                    workspace_window_ids.contains(id),
                    "shown scratchpad window must be present in a workspace \
                     or the interactive move"
                );
            }
        }
    }

    /// Takes a window out of its workspace, without a close animation.
    ///
    /// Returns the removed tile and the id of the workspace it was on. Does nothing for windows
    /// that aren't on a workspace, including one being interactively moved.
    fn hide_window(&mut self, window: &W::Id) -> Option<(RemovedTile<W>, WorkspaceId)> {
        if self.is_interactively_moving(window) {
            return None;
        }

        let ws_id = self.workspace_id_of(window)?;
        let mut removed = self.remove_window_from_workspaces(window, Transaction::new())?;
        removed.tile.stop_move_animations();
        self.forget_shown(window);

        Some((removed, ws_id))
    }

    /// Shows a hidden scratchpad on the active workspace.
    fn show_scratchpad(&mut self, idx: usize) {
        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &mut self.monitor_set
        else {
            return;
        };

        let mon = &mut monitors[*active_monitor_idx];
        let ws_id = mon.workspaces[mon.active_workspace_idx].id();

        let hidden = mem::take(&mut self.scratchpads[idx].hidden);
        let count = hidden.len();
        let mut shown = Vec::with_capacity(count);
        for (i, removed) in hidden.into_iter().enumerate() {
            // Focus the most recently focused one, which is last.
            let activate = if i + 1 == count {
                ActivateWindow::Yes
            } else {
                ActivateWindow::No
            };

            // Scratchpad windows float, so a window that went in fullscreen or maximized comes
            // back out windowed, at its floating size.
            let mut removed = removed;
            if !removed.tile.window().pending_sizing_mode().is_normal() {
                let size = removed.tile.floating_window_size.unwrap_or_default();
                removed.tile.window_mut().request_size_once(size, false);
            }

            shown.push(removed.tile.window().id().clone());
            mon.add_tile(
                removed.tile,
                MonitorAddWindowTarget::Workspace {
                    id: ws_id,
                    column_idx: None,
                },
                activate,
                true,
                removed.width,
                removed.is_full_width,
                true,
            );
        }

        // A window pending fullscreen or maximize goes to the scrolling layout instead of floating,
        // and so leaves the scratchpad.
        let ws = mon.workspaces.iter().find(|ws| ws.id() == ws_id).unwrap();
        shown.retain(|id| ws.is_floating(id));
        self.scratchpads[idx].shown = shown;
    }

    /// Hides all shown windows of a scratchpad.
    fn hide_scratchpad(&mut self, idx: usize) {
        let mut ids = mem::take(&mut self.scratchpads[idx].shown);

        // Keep the focused window last, so that it is focused when shown again.
        if let Some(focus) = self.focus().map(|win| win.id().clone()) {
            if let Some(pos) = ids.iter().position(|id| *id == focus) {
                let id = ids.remove(pos);
                ids.push(id);
            }
        }

        for id in ids {
            if let Some((mut removed, _)) = self.hide_window(&id) {
                removed.is_floating = true;
                self.scratchpads[idx].hidden.push(removed);
            }
        }
    }

    /// Moves shown scratchpad windows to the active workspace and focuses them.
    fn bring_scratchpad_here(&mut self, shown: &[W::Id]) {
        for id in shown {
            // Moving a window may clean up workspaces, so look up the target every time.
            let (Some(output), Some(mon)) =
                (self.active_output().cloned(), self.active_monitor_ref())
            else {
                return;
            };
            let ws_idx = mon.active_workspace_idx;
            self.move_to_output(Some(id), &output, Some(ws_idx), ActivateWindow::No);
        }

        if let Some(last) = shown.last() {
            self.activate_window(last);
        }
    }

    /// Drops windows that are no longer floating on a workspace from the shown scratchpads.
    fn prune_scratchpads(&mut self) {
        let mut scratchpads = mem::take(&mut self.scratchpads);
        for pad in &mut scratchpads {
            // A window being dragged is in no workspace for now; it stays a member until it is
            // dropped somewhere that is not floating.
            pad.shown
                .retain(|id| self.is_floating_in_workspace(id) || self.is_interactively_moving(id));
        }
        self.scratchpads = scratchpads;
    }

    fn scratchpad_idx_or_create(&mut self, name: &str) -> usize {
        if let Some(idx) = self.scratchpads.iter().position(|pad| pad.name == name) {
            return idx;
        }

        self.scratchpads.push(Scratchpad {
            name: name.to_owned(),
            hidden: Vec::new(),
            shown: Vec::new(),
        });
        self.scratchpads.len() - 1
    }

    fn resolve_window(&self, window: Option<&W::Id>) -> Option<W::Id> {
        match window {
            Some(id) => Some(id.clone()),
            None => self.focus().map(|win| win.id().clone()),
        }
    }

    pub(super) fn is_interactively_moving(&self, window: &W::Id) -> bool {
        matches!(
            &self.interactive_move,
            Some(InteractiveMoveState::Moving(move_)) if move_.tile.window().id() == window
        )
    }

    fn workspace_id_of(&self, window: &W::Id) -> Option<WorkspaceId> {
        self.workspaces()
            .find(|(_, _, ws)| ws.has_window(window))
            .map(|(_, _, ws)| ws.id())
    }

    fn is_floating_in_workspace(&self, window: &W::Id) -> bool {
        self.workspaces().any(|(_, _, ws)| ws.is_floating(window))
    }
}

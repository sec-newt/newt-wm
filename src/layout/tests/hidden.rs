//! Hidden windows: minimize and named scratchpads.

use super::*;

fn window(id: usize) -> Op {
    Op::AddWindow {
        params: TestWindowParams::new(id),
    }
}

fn floating_window(id: usize) -> Op {
    Op::AddWindow {
        params: TestWindowParams {
            is_floating: true,
            ..TestWindowParams::new(id)
        },
    }
}

fn restore_to_original() -> Options {
    Options {
        restore_to_original_workspace: true,
        ..Default::default()
    }
}

/// The workspace that holds this window, if it is on one.
fn ws_of(layout: &Layout<TestWindow>, id: usize) -> Option<WorkspaceId> {
    layout
        .workspaces()
        .find(|(_, _, ws)| ws.has_window(&id))
        .map(|(_, _, ws)| ws.id())
}

fn active_ws(layout: &Layout<TestWindow>) -> WorkspaceId {
    layout.active_workspace().unwrap().id()
}

fn focused(layout: &Layout<TestWindow>) -> Option<usize> {
    layout.focus().map(|win| *win.id())
}

fn is_floating(layout: &Layout<TestWindow>, id: usize) -> bool {
    layout.workspaces().any(|(_, _, ws)| ws.is_floating(&id))
}

fn output_of(layout: &Layout<TestWindow>, id: usize) -> Option<String> {
    layout
        .windows()
        .find(|(_, win)| *win.id() == id)
        .and_then(|(mon, _)| mon.map(|mon| mon.output_name().clone()))
}

// Minimize.

#[test]
fn minimize_hides_and_keeps_window() {
    let layout = check_ops([
        Op::AddOutput(1),
        window(1),
        window(2),
        Op::MinimizeWindow(None),
    ]);

    assert_eq!(ws_of(&layout, 2), None);
    assert!(layout.has_window(&2));
    assert!(layout.is_minimized(&2));
    assert_eq!(focused(&layout), Some(1));
    assert_eq!(
        layout
            .minimized_windows()
            .map(|w| *w.id())
            .collect::<Vec<_>>(),
        [2]
    );
}

#[test]
fn restore_minimized_brings_back_tiled_here() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        window(1),
        window(2),
        Op::MinimizeWindow(None),
        Op::FocusWorkspaceDown,
    ]);
    let here = active_ws(&layout);
    assert_ne!(ws_of(&layout, 1), Some(here));

    assert_eq!(layout.restore_minimized(), Some(2));
    layout.verify_invariants();

    assert_eq!(ws_of(&layout, 2), Some(here));
    assert!(!is_floating(&layout, 2));
    assert!(!layout.is_minimized(&2));
    assert_eq!(focused(&layout), Some(2));

    // With restore-to-original-workspace, it goes back where it came from.
    let mut layout = check_ops_with_options(
        restore_to_original(),
        [
            Op::AddOutput(1),
            window(1),
            window(2),
            Op::MinimizeWindow(None),
            Op::FocusWorkspaceDown,
        ],
    );
    let original = ws_of(&layout, 1).unwrap();
    assert_ne!(active_ws(&layout), original);

    assert_eq!(layout.restore_minimized(), Some(2));
    layout.verify_invariants();

    assert_eq!(ws_of(&layout, 2), Some(original));
    assert_eq!(active_ws(&layout), original);
    assert_eq!(focused(&layout), Some(2));
}

#[test]
fn restore_order_is_most_recent_first() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        window(1),
        window(2),
        Op::MinimizeWindow(Some(1)),
        Op::MinimizeWindow(Some(2)),
    ]);

    assert_eq!(layout.restore_minimized(), Some(2));
    layout.verify_invariants();
    assert_eq!(layout.restore_minimized(), Some(1));
    layout.verify_invariants();
    assert_eq!(layout.restore_minimized(), None);
}

#[test]
fn floating_restores_floating() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        window(1),
        floating_window(2),
        Op::MoveFloatingWindow {
            id: Some(2),
            x: PositionChange::SetFixed(100.),
            y: PositionChange::SetFixed(50.),
            animate: false,
        },
        Op::CompleteAnimations,
    ]);

    let pos = |layout: &Layout<TestWindow>| {
        let mut pos = None;
        layout.with_windows(|win, _, _, layout| {
            if *win.id() == 2 {
                pos = layout.tile_pos_in_workspace_view;
            }
        });
        pos
    };
    let before = pos(&layout);
    assert!(before.is_some());

    check_ops_on_layout(
        &mut layout,
        [Op::MinimizeWindow(Some(2)), Op::RestoreMinimized],
    );

    assert!(is_floating(&layout, 2));
    assert_eq!(pos(&layout), before);
    assert_eq!(focused(&layout), Some(2));
}

#[test]
fn activate_restores_minimized() {
    let layout = check_ops([
        Op::AddOutput(1),
        window(1),
        window(2),
        Op::MinimizeWindow(Some(2)),
        Op::FocusWindow(2),
    ]);

    assert!(!layout.is_minimized(&2));
    assert_eq!(ws_of(&layout, 2), Some(active_ws(&layout)));
    assert_eq!(focused(&layout), Some(2));
}

#[test]
fn closing_minimized_window_removes_it() {
    let layout = check_ops([
        Op::AddOutput(1),
        window(1),
        window(2),
        Op::MinimizeWindow(Some(2)),
        Op::CloseWindow(2),
    ]);

    assert!(!layout.has_window(&2));
    assert!(!layout.is_minimized(&2));
    assert_eq!(layout.minimized_windows().count(), 0);
    assert_eq!(
        layout.windows().map(|(_, w)| *w.id()).collect::<Vec<_>>(),
        [1]
    );

    // Restoring afterwards does nothing.
    let mut layout = layout;
    assert_eq!(layout.restore_minimized(), None);
    layout.verify_invariants();
}

#[test]
fn restore_to_vanished_workspace_falls_back() {
    let mut layout = check_ops_with_options(
        restore_to_original(),
        [
            Op::AddOutput(1),
            window(1),
            Op::FocusWorkspaceDown,
            window(2),
        ],
    );
    let vanishing = ws_of(&layout, 2).unwrap();

    check_ops_on_layout(
        &mut layout,
        [
            Op::MinimizeWindow(Some(2)),
            Op::FocusWorkspaceUp,
            Op::CompleteAnimations,
        ],
    );
    assert!(layout.find_workspace_by_id(vanishing).is_none());

    assert_eq!(layout.restore_minimized(), Some(2));
    layout.verify_invariants();

    assert_eq!(ws_of(&layout, 2), Some(active_ws(&layout)));
    assert_eq!(ws_of(&layout, 1), Some(active_ws(&layout)));
    assert_eq!(focused(&layout), Some(2));
}

#[test]
fn minimizing_hidden_window_is_noop() {
    let layout = check_ops([
        Op::AddOutput(1),
        window(1),
        window(2),
        window(3),
        Op::MinimizeWindow(Some(2)),
        Op::MinimizeWindow(Some(2)),
        Op::MoveWindowToScratchpad {
            id: Some(1),
            name: "s",
        },
        Op::MinimizeWindow(Some(1)),
    ]);

    assert_eq!(
        layout
            .minimized_windows()
            .map(|w| *w.id())
            .collect::<Vec<_>>(),
        [2]
    );
    assert!(!layout.is_minimized(&1));
    assert_eq!(layout.scratchpad_of(&1), Some(("s", true)));
}

#[test]
fn add_window_next_to_hidden_window_goes_auto() {
    let mut layout = check_ops([Op::AddOutput(1), window(1), Op::MinimizeWindow(Some(1))]);

    layout.add_window(
        TestWindow::new(TestWindowParams::new(2)),
        AddWindowTarget::NextTo(&1),
        None,
        None,
        false,
        false,
        ActivateWindow::default(),
    );
    layout.verify_invariants();

    assert_eq!(ws_of(&layout, 2), Some(active_ws(&layout)));
}

// Scratchpads.

fn two_windows_one_in_scratchpad() -> [Op; 4] {
    [
        Op::AddOutput(1),
        window(1),
        window(2),
        Op::MoveWindowToScratchpad {
            id: Some(1),
            name: "s",
        },
    ]
}

#[test]
fn move_to_scratchpad_hides() {
    let layout = check_ops(two_windows_one_in_scratchpad());

    assert_eq!(ws_of(&layout, 1), None);
    assert!(layout.has_window(&1));
    assert_eq!(layout.scratchpad_of(&1), Some(("s", true)));
    assert_eq!(layout.scratchpad_of(&2), None);
    assert_eq!(focused(&layout), Some(2));
}

#[test]
fn toggle_shows_floating_and_focuses() {
    let mut layout = check_ops(two_windows_one_in_scratchpad());
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad { name: "s" }]);

    assert_eq!(ws_of(&layout, 1), Some(active_ws(&layout)));
    assert!(is_floating(&layout, 1));
    assert_eq!(focused(&layout), Some(1));
    assert_eq!(layout.scratchpad_of(&1), Some(("s", false)));
}

#[test]
fn toggle_again_hides() {
    let mut layout = check_ops(two_windows_one_in_scratchpad());
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleScratchpad { name: "s" },
            Op::ToggleScratchpad { name: "s" },
        ],
    );

    assert_eq!(ws_of(&layout, 1), None);
    assert_eq!(layout.scratchpad_of(&1), Some(("s", true)));
    assert_eq!(focused(&layout), Some(2));
}

#[test]
fn move_into_shown_scratchpad_stays_visible() {
    let mut layout = check_ops(two_windows_one_in_scratchpad());
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleScratchpad { name: "s" },
            Op::MoveWindowToScratchpad {
                id: Some(2),
                name: "s",
            },
        ],
    );

    assert_eq!(ws_of(&layout, 2), Some(active_ws(&layout)));
    assert!(is_floating(&layout, 2));
    assert_eq!(layout.scratchpad_of(&2), Some(("s", false)));

    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad { name: "s" }]);

    assert_eq!(ws_of(&layout, 1), None);
    assert_eq!(ws_of(&layout, 2), None);
    assert_eq!(layout.scratchpad_of(&1), Some(("s", true)));
    assert_eq!(layout.scratchpad_of(&2), Some(("s", true)));
}

#[test]
fn tiling_a_shown_window_leaves_scratchpad() {
    let mut layout = check_ops(two_windows_one_in_scratchpad());
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleScratchpad { name: "s" },
            Op::ToggleWindowFloating { id: Some(1) },
        ],
    );

    assert!(!is_floating(&layout, 1));
    assert_eq!(layout.scratchpad_of(&1), None);

    // Toggling no longer hides it.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad { name: "s" }]);
    assert_eq!(ws_of(&layout, 1), Some(active_ws(&layout)));
    assert_eq!(layout.scratchpad_of(&1), None);
}

#[test]
fn minimizing_shown_scratchpad_window_leaves_scratchpad() {
    let mut layout = check_ops(two_windows_one_in_scratchpad());
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleScratchpad { name: "s" },
            Op::MinimizeWindow(Some(1)),
        ],
    );

    assert!(layout.is_minimized(&1));
    assert_eq!(layout.scratchpad_of(&1), None);

    check_ops_on_layout(&mut layout, [Op::RestoreMinimized]);
    assert_eq!(ws_of(&layout, 1), Some(active_ws(&layout)));
    assert_eq!(layout.scratchpad_of(&1), None);
}

#[test]
fn closing_hidden_scratchpad_window_removes_it() {
    let mut layout = check_ops(two_windows_one_in_scratchpad());
    check_ops_on_layout(&mut layout, [Op::CloseWindow(1)]);

    assert!(!layout.has_window(&1));
    assert_eq!(layout.scratchpad_of(&1), None);
    assert_eq!(
        layout.windows().map(|(_, w)| *w.id()).collect::<Vec<_>>(),
        [2]
    );

    // Toggling the now-empty scratchpad is harmless.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad { name: "s" }]);
    assert_eq!(layout.windows().count(), 1);
    assert_eq!(focused(&layout), Some(2));
}

#[test]
fn toggle_brings_scratchpad_from_other_monitor() {
    let layout = check_ops([
        Op::AddOutput(1),
        Op::AddOutput(2),
        Op::FocusOutput(1),
        window(1),
        Op::MoveWindowToScratchpad {
            id: Some(1),
            name: "s",
        },
        Op::ToggleScratchpad { name: "s" },
    ]);
    assert_eq!(output_of(&layout, 1).as_deref(), Some("output1"));

    let mut layout = layout;
    check_ops_on_layout(
        &mut layout,
        [Op::FocusOutput(2), Op::ToggleScratchpad { name: "s" }],
    );

    assert_eq!(output_of(&layout, 1).as_deref(), Some("output2"));
    assert_eq!(ws_of(&layout, 1), Some(active_ws(&layout)));
    assert!(is_floating(&layout, 1));
    assert_eq!(layout.scratchpad_of(&1), Some(("s", false)));
    assert_eq!(focused(&layout), Some(1));
}

#[test]
fn hidden_windows_survive_output_removal() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        window(1),
        window(2),
        window(3),
        Op::MinimizeWindow(Some(1)),
        Op::MoveWindowToScratchpad {
            id: Some(2),
            name: "s",
        },
        Op::RemoveOutput(1),
    ]);

    assert!(layout.is_minimized(&1));
    assert_eq!(layout.scratchpad_of(&2), Some(("s", true)));

    check_ops_on_layout(&mut layout, [Op::AddOutput(1)]);

    assert!(layout.is_minimized(&1));
    assert_eq!(layout.scratchpad_of(&2), Some(("s", true)));
    assert_eq!(ws_of(&layout, 1), None);
    assert_eq!(ws_of(&layout, 2), None);

    // And they come back on the new output.
    check_ops_on_layout(
        &mut layout,
        [Op::RestoreMinimized, Op::ToggleScratchpad { name: "s" }],
    );
    assert_eq!(output_of(&layout, 1).as_deref(), Some("output1"));
    assert_eq!(output_of(&layout, 2).as_deref(), Some("output1"));
}

#[test]
fn fullscreen_floating_window_restores_to_floating() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        window(1),
        floating_window(2),
        Op::FullscreenWindow(2),
        Op::MinimizeWindow(Some(2)),
        Op::RestoreMinimized,
    ]);
    assert!(!is_floating(&layout, 2));

    check_ops_on_layout(
        &mut layout,
        [Op::SetFullscreenWindow {
            window: 2,
            is_fullscreen: false,
        }],
    );
    assert!(is_floating(&layout, 2));
}

#[test]
fn fullscreen_window_shows_floating_from_scratchpad() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        window(1),
        window(2),
        Op::FullscreenWindow(2),
        Op::MoveWindowToScratchpad {
            id: Some(2),
            name: "s",
        },
        Op::ToggleScratchpad { name: "s" },
    ]);
    assert!(is_floating(&layout, 2));
    assert_eq!(layout.scratchpad_of(&2), Some(("s", false)));

    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad { name: "s" }]);
    assert_eq!(layout.scratchpad_of(&2), Some(("s", true)));
}

#[test]
fn dragging_shown_member_keeps_membership() {
    let mut layout = check_ops(two_windows_one_in_scratchpad());
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleScratchpad { name: "s" },
            Op::InteractiveMoveBegin {
                window: 1,
                output_idx: 1,
                px: 0.,
                py: 0.,
            },
            Op::InteractiveMoveUpdate {
                window: 1,
                dx: 1000.,
                dy: 0.,
                output_idx: 1,
                px: 0.,
                py: 0.,
            },
        ],
    );
    assert!(layout.is_interactively_moving(&1));

    // Toggling any scratchpad prunes membership; the dragged window must survive it, and toggling
    // its own scratchpad waits for the drop.
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleScratchpad { name: "t" },
            Op::ToggleScratchpad { name: "s" },
        ],
    );
    assert_eq!(layout.scratchpad_of(&1), Some(("s", false)));

    check_ops_on_layout(&mut layout, [Op::InteractiveMoveEnd { window: 1 }]);
    assert_eq!(layout.scratchpad_of(&1), Some(("s", false)));
    assert!(is_floating(&layout, 1));
}

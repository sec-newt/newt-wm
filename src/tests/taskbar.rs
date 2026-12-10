//! A taskbar (like Waybar's `wlr/taskbar`) talking to newt-wm through
//! wlr-foreign-toplevel-management: what it lists, and minimize, restore, focus and close from it.

use client::ClientId;
use niri_config::binds::Action;
use niri_config::Config;
use smithay::reexports::wayland_protocols_wlr::foreign_toplevel::v1::client::zwlr_foreign_toplevel_handle_v1::State as TaskbarState;
use wayland_client::protocol::wl_surface::WlSurface;

use super::*;
use crate::window::mapped::MappedId;

fn add_window(f: &mut Fixture, id: ClientId, app_id: &str) -> (WlSurface, MappedId) {
    let before: Vec<_> = f.niri().layout.windows().map(|(_, m)| m.id()).collect();

    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.set_app_id(app_id);
    window.set_title(&format!("{app_id} title"));
    window.commit();
    f.roundtrip(id);

    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.set_size(100, 100);
    window.ack_last_and_commit();
    f.double_roundtrip(id);

    let new = f
        .niri()
        .layout
        .windows()
        .map(|(_, m)| m.id())
        .find(|w| !before.contains(w))
        .expect("the new window is in the layout");
    (surface, new)
}

/// One output, an app client and a taskbar client that has bound the manager.
fn set_up(config: &str) -> (Fixture, ClientId, ClientId) {
    let mut f = Fixture::with_config(Config::parse_mem(config).unwrap());
    f.add_output(1, (1920, 1080));
    let app = f.add_client();
    let bar = add_taskbar(&mut f);
    (f, app, bar)
}

fn add_taskbar(f: &mut Fixture) -> ClientId {
    let bar = f.add_client();
    f.client(bar).bind_taskbar();
    f.double_roundtrip(bar);
    bar
}

fn focused_id(f: &mut Fixture) -> Option<MappedId> {
    f.niri().layout.focus().map(|m| m.id())
}

fn is_minimized(f: &mut Fixture, id: MappedId) -> bool {
    let layout = &f.niri().layout;
    let window = layout.windows().find(|(_, m)| m.id() == id).unwrap().1;
    layout.is_minimized(&window.window)
}

#[test]
fn lists_windows_with_title_app_id_output_and_focus() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    let app = f.add_client();

    // One window opens before the taskbar starts, one after.
    add_window(&mut f, app, "early");
    let bar = add_taskbar(&mut f);
    add_window(&mut f, app, "late");
    f.double_roundtrip(bar);

    let bar = f.client(bar);
    for app_id in ["early", "late"] {
        let entry = &bar.taskbar_entry(app_id).current;
        assert_eq!(entry.title.as_deref(), Some(&*format!("{app_id} title")));
        assert_eq!(bar.taskbar_outputs(app_id), ["headless-1"]);
    }
    // Only the focused window is activated.
    assert_eq!(bar.taskbar_states("late"), [TaskbarState::Activated]);
    assert_eq!(bar.taskbar_states("early"), []);
}

#[test]
fn minimize_from_taskbar() {
    let (mut f, app, bar) = set_up("");
    add_window(&mut f, app, "a");
    let (_, b) = add_window(&mut f, app, "b");
    f.double_roundtrip(bar);
    assert_eq!(focused_id(&mut f), Some(b));

    f.client(bar).taskbar_set_minimized("b");
    f.double_roundtrip(bar);

    assert!(is_minimized(&mut f, b));
    assert_ne!(focused_id(&mut f), Some(b));

    // Still listed, on the same output, minimized and no longer activated.
    let bar = f.client(bar);
    assert_eq!(bar.taskbar_states("b"), [TaskbarState::Minimized]);
    assert_eq!(bar.taskbar_outputs("b"), ["headless-1"]);
    assert_eq!(bar.taskbar_states("a"), [TaskbarState::Activated]);
}

#[test]
fn unset_minimized_from_taskbar_restores_and_focuses() {
    let (mut f, app, bar) = set_up("");
    add_window(&mut f, app, "a");
    let (_, b) = add_window(&mut f, app, "b");
    f.niri_state()
        .do_action(Action::MinimizeWindow(Some(b.get())), false);
    f.double_roundtrip(bar);
    assert_eq!(f.client(bar).taskbar_states("b"), [TaskbarState::Minimized]);

    f.client(bar).taskbar_unset_minimized("b");
    f.double_roundtrip(bar);

    assert!(!is_minimized(&mut f, b));
    assert_eq!(focused_id(&mut f), Some(b));
    assert_eq!(f.client(bar).taskbar_states("b"), [TaskbarState::Activated]);
    assert_eq!(f.client(bar).taskbar_outputs("b"), ["headless-1"]);
}

#[test]
fn unset_minimized_on_a_shown_window_does_nothing() {
    let (mut f, app, bar) = set_up("");
    let (_, a) = add_window(&mut f, app, "a");
    let (_, b) = add_window(&mut f, app, "b");
    assert_eq!(focused_id(&mut f), Some(b));

    f.client(bar).taskbar_unset_minimized("a");
    f.double_roundtrip(bar);

    assert!(!is_minimized(&mut f, a));
    assert_eq!(focused_id(&mut f), Some(b));
}

#[test]
fn activate_from_taskbar_restores_minimized() {
    let (mut f, app, bar) = set_up("");
    add_window(&mut f, app, "a");
    let (_, b) = add_window(&mut f, app, "b");
    f.niri_state()
        .do_action(Action::MinimizeWindow(Some(b.get())), false);
    f.double_roundtrip(bar);

    // Clicking a minimized window's button sends activate, not unset_minimized, in Waybar.
    f.client(bar).taskbar_activate("b");
    f.double_roundtrip(bar);

    assert!(!is_minimized(&mut f, b));
    assert_eq!(focused_id(&mut f), Some(b));
    assert_eq!(f.client(bar).taskbar_states("b"), [TaskbarState::Activated]);
}

#[test]
fn activate_from_taskbar_focuses_shown_window() {
    let (mut f, app, bar) = set_up("");
    let (_, a) = add_window(&mut f, app, "a");
    add_window(&mut f, app, "b");

    f.client(bar).taskbar_activate("a");
    f.double_roundtrip(bar);

    assert_eq!(focused_id(&mut f), Some(a));
    let bar = f.client(bar);
    assert_eq!(bar.taskbar_states("a"), [TaskbarState::Activated]);
    assert_eq!(bar.taskbar_states("b"), []);
}

#[test]
fn app_and_key_minimize_show_on_taskbar() {
    let (mut f, app, bar) = set_up("");
    let (a_surface, a) = add_window(&mut f, app, "a");
    add_window(&mut f, app, "b");

    // The app's own minimize button.
    let window = f.client(app).window(&a_surface);
    window.set_minimized();
    window.commit();
    f.double_roundtrip(app);
    f.double_roundtrip(bar);
    assert!(is_minimized(&mut f, a));
    assert_eq!(f.client(bar).taskbar_states("a"), [TaskbarState::Minimized]);

    // The minimize key on the focused window.
    f.niri_state()
        .do_action(Action::MinimizeWindow(None), false);
    f.double_roundtrip(bar);
    assert_eq!(f.client(bar).taskbar_states("b"), [TaskbarState::Minimized]);
}

#[test]
fn open_minimized_window_is_listed_on_an_output() {
    let config = r#"
        window-rule {
            match app-id="bg"
            open-minimized true
        }
    "#;
    let (mut f, app, bar) = set_up(config);
    add_window(&mut f, app, "a");
    let (_, bg) = add_window(&mut f, app, "bg");
    f.double_roundtrip(bar);
    assert!(is_minimized(&mut f, bg));

    // It was never on an output, but per-output taskbars must still list it.
    let bar = f.client(bar);
    assert_eq!(bar.taskbar_states("bg"), [TaskbarState::Minimized]);
    assert_eq!(bar.taskbar_outputs("bg"), ["headless-1"]);
}

#[test]
fn open_in_scratchpad_window_is_listed_but_not_minimized() {
    let config = r#"
        window-rule {
            match app-id="scratch"
            open-in-scratchpad "terminal"
        }
    "#;
    let (mut f, app, bar) = set_up(config);
    add_window(&mut f, app, "a");
    add_window(&mut f, app, "scratch");
    f.double_roundtrip(bar);

    let taskbar = f.client(bar);
    assert_eq!(taskbar.taskbar_states("scratch"), []);
    assert_eq!(taskbar.taskbar_outputs("scratch"), ["headless-1"]);

    // Activating it from the taskbar shows the scratchpad with it focused.
    f.client(bar).taskbar_activate("scratch");
    f.double_roundtrip(bar);
    assert_eq!(
        f.client(bar).taskbar_states("scratch"),
        [TaskbarState::Activated]
    );
}

#[test]
fn minimized_window_keeps_its_output_until_unplugged() {
    let (mut f, app, bar) = set_up("");
    f.add_output(2, (1280, 720));
    f.double_roundtrip(bar);

    f.niri_focus_output(2);
    let (_, a) = add_window(&mut f, app, "a");
    f.double_roundtrip(bar);
    assert_eq!(f.client(bar).taskbar_outputs("a"), ["headless-2"]);

    f.niri_state()
        .do_action(Action::MinimizeWindow(Some(a.get())), false);
    f.niri_focus_output(1);
    f.double_roundtrip(bar);

    // The active output is now 1, but the window still belongs on 2's taskbar.
    assert!(is_minimized(&mut f, a));
    assert_eq!(f.client(bar).taskbar_outputs("a"), ["headless-2"]);

    // Unplug output 2: the window moves to a taskbar that still exists.
    let output = f.niri_output(2);
    f.niri().remove_output(&output);
    f.double_roundtrip(bar);
    assert_eq!(f.client(bar).taskbar_outputs("a"), ["headless-1"]);
    assert_eq!(f.client(bar).taskbar_states("a"), [TaskbarState::Minimized]);
}

#[test]
fn closing_a_minimized_window_removes_it_from_the_taskbar() {
    let (mut f, app, bar) = set_up("");
    let (a_surface, a) = add_window(&mut f, app, "a");
    add_window(&mut f, app, "b");
    f.niri_state()
        .do_action(Action::MinimizeWindow(Some(a.get())), false);
    f.double_roundtrip(bar);
    assert!(f.client(bar).taskbar_lists("a"));

    let window = f.client(app).window(&a_surface);
    window.destroy_toplevel();
    f.double_roundtrip(app);
    f.double_roundtrip(bar);

    assert!(!f.client(bar).taskbar_lists("a"));
    assert!(f.client(bar).taskbar_lists("b"));
}

#[test]
fn close_from_taskbar_reaches_a_minimized_app() {
    let (mut f, app, bar) = set_up("");
    let (a_surface, a) = add_window(&mut f, app, "a");
    f.niri_state()
        .do_action(Action::MinimizeWindow(Some(a.get())), false);
    f.double_roundtrip(bar);

    f.client(bar).taskbar_close("a");
    f.double_roundtrip(bar);
    f.double_roundtrip(app);

    assert!(f.client(app).window(&a_surface).close_requested);
}

use client::ClientId;
use niri_config::binds::Action;
use niri_config::Config;
use wayland_client::protocol::wl_surface::WlSurface;

use super::*;
use crate::ipc::server::ipc_windows;
use crate::window::mapped::MappedId;

fn add_window(f: &mut Fixture, id: ClientId, app_id: Option<&str>) -> WlSurface {
    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    if let Some(app_id) = app_id {
        window.set_app_id(app_id);
    }
    window.commit();
    f.roundtrip(id);

    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.set_size(100, 100);
    window.ack_last_and_commit();
    f.double_roundtrip(id);
    surface
}

fn window_ids(f: &mut Fixture) -> Vec<MappedId> {
    f.niri().layout.windows().map(|(_, m)| m.id()).collect()
}

/// Adds a window and returns its client surface and its id.
fn add_new_window(f: &mut Fixture, id: ClientId, app_id: Option<&str>) -> (WlSurface, MappedId) {
    let before = window_ids(f);
    let surface = add_window(f, id, app_id);
    let new = window_ids(f).into_iter().find(|w| !before.contains(w));
    (surface, new.expect("the new window is in the layout"))
}

fn focused_id(f: &mut Fixture) -> Option<MappedId> {
    f.niri().layout.focus().map(|m| m.id())
}

fn ipc_window(f: &mut Fixture, id: MappedId) -> niri_ipc::Window {
    ipc_windows(&f.niri().layout)
        .into_iter()
        .find(|w| w.id == id.get())
        .unwrap()
}

fn to_scratchpad(name: &str, id: Option<u64>) -> Action {
    Action::MoveWindowToScratchpad(name.to_owned(), id)
}

fn toggle(f: &mut Fixture, name: &str) {
    f.niri_state()
        .do_action(Action::ToggleScratchpad(name.to_owned()), false);
}

#[test]
fn scratchpad_round_trip() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    let id = f.add_client();
    add_new_window(&mut f, id, None);
    let (_, second) = add_new_window(&mut f, id, None);
    assert_eq!(focused_id(&mut f), Some(second));

    f.niri_state()
        .do_action(to_scratchpad("magic", None), false);

    let ipc = ipc_window(&mut f, second);
    assert_eq!(ipc.scratchpad.as_deref(), Some("magic"));
    assert_eq!(ipc.workspace_id, None);
    assert_ne!(focused_id(&mut f), Some(second));

    toggle(&mut f, "magic");

    let ipc = ipc_window(&mut f, second);
    assert_eq!(ipc.scratchpad.as_deref(), Some("magic"));
    assert!(ipc.workspace_id.is_some());
    assert_eq!(focused_id(&mut f), Some(second));

    // Toggling again hides it.
    toggle(&mut f, "magic");
    assert_eq!(ipc_window(&mut f, second).workspace_id, None);
}

#[test]
fn open_in_scratchpad_rule() {
    let config = r#"
        window-rule {
            match app-id="scratch"
            open-in-scratchpad "terminal"
        }
    "#;
    let mut f = Fixture::with_config(Config::parse_mem(config).unwrap());
    f.add_output(1, (1920, 1080));
    let id = f.add_client();
    let (_, first) = add_new_window(&mut f, id, None);
    let before = focused_id(&mut f);
    assert_eq!(before, Some(first));

    let (_, scratch) = add_new_window(&mut f, id, Some("scratch"));

    let ipc = ipc_window(&mut f, scratch);
    assert_eq!(ipc.scratchpad.as_deref(), Some("terminal"));
    assert_eq!(ipc.workspace_id, None);
    assert_eq!(focused_id(&mut f), before);

    let niri = f.niri();
    let surface = niri
        .layout
        .windows()
        .find(|(_, m)| m.id() == scratch)
        .map(|(_, m)| m.toplevel().wl_surface().clone())
        .unwrap();
    assert_ne!(niri.keyboard_focus.surface(), Some(&surface));

    toggle(&mut f, "terminal");
    assert_eq!(focused_id(&mut f), Some(scratch));
}

#[test]
fn open_minimized_wins_over_open_in_scratchpad() {
    let config = r#"
        window-rule {
            match app-id="both"
            open-in-scratchpad "terminal"
            open-minimized true
        }
    "#;
    let mut f = Fixture::with_config(Config::parse_mem(config).unwrap());
    f.add_output(1, (1920, 1080));
    let id = f.add_client();
    let (_, win) = add_new_window(&mut f, id, Some("both"));

    let ipc = ipc_window(&mut f, win);
    assert!(ipc.is_minimized);
    assert_eq!(ipc.scratchpad, None);
}

#[test]
fn hidden_window_can_close() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    let id = f.add_client();
    add_new_window(&mut f, id, None);
    let (surface, second) = add_new_window(&mut f, id, None);

    f.niri_state()
        .do_action(to_scratchpad("magic", None), false);
    assert_eq!(ipc_window(&mut f, second).workspace_id, None);

    f.client(id).window(&surface).destroy_toplevel();
    f.double_roundtrip(id);

    assert!(!window_ids(&mut f).contains(&second));
    assert!(ipc_windows(&f.niri().layout)
        .iter()
        .all(|w| w.id != second.get()));
}

#[test]
fn focus_window_shows_hidden_scratchpad() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    let id = f.add_client();
    let (_, a) = add_new_window(&mut f, id, None);
    let (_, b) = add_new_window(&mut f, id, None);
    let (_, c) = add_new_window(&mut f, id, None);

    // Hide a, then b, so b is the most recently focused window of the scratchpad.
    f.niri_state()
        .do_action(to_scratchpad("magic", Some(a.get())), false);
    f.niri_state()
        .do_action(to_scratchpad("magic", Some(b.get())), false);
    assert_eq!(focused_id(&mut f), Some(c));
    assert_eq!(ipc_window(&mut f, a).workspace_id, None);

    // Activating the hidden window shows its scratchpad and focuses that window.
    f.niri_state()
        .do_action(niri_ipc::Action::FocusWindow { id: a.get() }.into(), false);
    assert_eq!(focused_id(&mut f), Some(a));
    assert!(ipc_window(&mut f, a).workspace_id.is_some());
    assert!(ipc_window(&mut f, b).workspace_id.is_some());
    assert_eq!(ipc_window(&mut f, a).scratchpad.as_deref(), Some("magic"));
}

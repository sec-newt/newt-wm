use client::ClientId;
use niri_config::binds::Action;
use niri_config::{Config, MruDirection};
use wayland_client::protocol::wl_surface::WlSurface;

use super::*;
use crate::ipc::server::ipc_windows;
use crate::ui::mru::WindowMru;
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

/// Two windows in two columns, the second one focused.
fn set_up(config: &str) -> (Fixture, ClientId) {
    let mut f = Fixture::with_config(Config::parse_mem(config).unwrap());
    f.add_output(1, (1920, 1080));
    let id = f.add_client();
    add_window(&mut f, id, None);
    add_window(&mut f, id, None);
    (f, id)
}

fn focused_id(f: &mut Fixture) -> Option<MappedId> {
    f.niri().layout.focus().map(|m| m.id())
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

fn ipc_window(f: &mut Fixture, id: MappedId) -> niri_ipc::Window {
    ipc_windows(&f.niri().layout)
        .into_iter()
        .find(|w| w.id == id.get())
        .unwrap()
}

fn is_minimized(f: &mut Fixture, id: MappedId) -> bool {
    let layout = &f.niri().layout;
    let window = layout.windows().find(|(_, m)| m.id() == id).unwrap().1;
    layout.is_minimized(&window.window)
}

#[test]
fn minimize_action_and_restore() {
    let (mut f, _) = set_up("");
    let second = focused_id(&mut f).unwrap();

    f.niri_state()
        .do_action(Action::MinimizeWindow(None), false);
    assert!(is_minimized(&mut f, second));
    assert_ne!(focused_id(&mut f), Some(second));

    let ipc = ipc_window(&mut f, second);
    assert!(ipc.is_minimized);
    assert_eq!(ipc.workspace_id, None);

    f.niri_state().do_action(Action::RestoreMinimized, false);
    assert!(!is_minimized(&mut f, second));
    assert_eq!(focused_id(&mut f), Some(second));

    let ipc = ipc_window(&mut f, second);
    assert!(!ipc.is_minimized);
    assert!(ipc.workspace_id.is_some());
}

#[test]
fn client_minimize_request_minimizes() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    let id = f.add_client();
    let (surface, win) = add_new_window(&mut f, id, None);

    f.client(id).window(&surface).set_minimized();
    f.client(id).window(&surface).commit();
    f.double_roundtrip(id);

    assert!(is_minimized(&mut f, win));
    assert_eq!(focused_id(&mut f), None);
}

#[test]
fn focus_window_restores() {
    let (mut f, _) = set_up("");
    let second = focused_id(&mut f).unwrap();
    f.niri_state()
        .do_action(Action::MinimizeWindow(Some(second.get())), false);
    assert!(is_minimized(&mut f, second));

    f.niri_state().do_action(
        niri_ipc::Action::FocusWindow { id: second.get() }.into(),
        false,
    );
    assert!(!is_minimized(&mut f, second));
    assert_eq!(focused_id(&mut f), Some(second));
}

#[test]
fn open_minimized_rule() {
    let config = r#"
        window-rule {
            match app-id="bg"
            open-minimized true
            open-focused true
        }
    "#;
    let (mut f, id) = set_up(config);
    let before = focused_id(&mut f);
    assert!(before.is_some());

    let (_, bg) = add_new_window(&mut f, id, Some("bg"));

    assert!(is_minimized(&mut f, bg));
    assert_eq!(focused_id(&mut f), before);

    let niri = f.niri();
    let bg_surface = niri
        .layout
        .windows()
        .find(|(_, m)| m.id() == bg)
        .map(|(_, m)| m.toplevel().wl_surface().clone())
        .unwrap();
    assert_ne!(niri.keyboard_focus.surface(), Some(&bg_surface));
}

#[test]
fn mru_lists_minimized() {
    let (mut f, _) = set_up("");
    let second = focused_id(&mut f).unwrap();
    f.niri_state()
        .do_action(Action::MinimizeWindow(None), false);

    let wmru = WindowMru::new(f.niri());
    assert!(wmru.thumbnail_ids().contains(&second));

    // Open the switcher and move to the minimized window, then confirm.
    let advance = Action::MruAdvance {
        direction: MruDirection::Forward,
        scope: None,
        filter: None,
    };
    f.niri_state().do_action(advance.clone(), false);
    assert!(f.niri().window_mru_ui.is_open());
    for _ in 0..3 {
        if f.niri().window_mru_ui.current_window_id() == Some(second) {
            break;
        }
        f.niri_state().do_action(advance.clone(), false);
    }
    assert_eq!(f.niri().window_mru_ui.current_window_id(), Some(second));

    f.niri_state().do_action(Action::MruConfirm, false);
    assert!(!is_minimized(&mut f, second));
    assert_eq!(focused_id(&mut f), Some(second));
}

use client::ClientId;
use niri_config::binds::Action;
use niri_config::Config;

use super::*;
use crate::window::mapped::MappedId;

// Maps a window for client `id` and returns the id of the newly mapped window.
fn map_window(f: &mut Fixture, id: ClientId) -> MappedId {
    let before: Vec<MappedId> = f.niri().layout.windows().map(|(_, w)| w.id()).collect();

    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.commit();
    f.roundtrip(id);

    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.set_size(100, 100);
    window.ack_last_and_commit();
    f.double_roundtrip(id);

    f.niri()
        .layout
        .windows()
        .map(|(_, w)| w.id())
        .find(|w| !before.contains(w))
        .unwrap()
}

// Sets up output 1 with windows A then B mapped (B focused), using the default config.
fn set_up() -> (Fixture, MappedId, MappedId) {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));

    let id = f.add_client();
    let a = map_window(&mut f, id);
    let b = map_window(&mut f, id);

    (f, a, b)
}

fn refresh(f: &mut Fixture) {
    f.niri_complete_animations();
    f.niri().update_render_elements(None);
}

fn dim_alpha(f: &mut Fixture, window: MappedId) -> Option<f32> {
    f.niri()
        .layout
        .workspaces()
        .flat_map(|(_, _, ws)| ws.tiles())
        .find(|tile| tile.window().id() == window)
        .unwrap()
        .dim_alpha()
}

#[test]
fn only_the_focused_window_is_undimmed() {
    let (mut f, a, b) = set_up();

    refresh(&mut f);
    assert_eq!(dim_alpha(&mut f, b), None);
    assert_eq!(dim_alpha(&mut f, a), Some(0.3));

    f.niri_state().do_action(Action::FocusColumnLeft, false);
    refresh(&mut f);
    assert_eq!(dim_alpha(&mut f, a), None);
    assert_eq!(dim_alpha(&mut f, b), Some(0.3));
}

#[test]
fn toggle_dim_inactive_turns_dimming_off_and_on() {
    let (mut f, a, _b) = set_up();

    f.niri_state().do_action(Action::ToggleDimInactive, false);
    refresh(&mut f);
    assert_eq!(dim_alpha(&mut f, a), None);

    f.niri_state().do_action(Action::ToggleDimInactive, false);
    refresh(&mut f);
    assert_eq!(dim_alpha(&mut f, a), Some(0.3));
}

#[test]
fn dim_inactive_toggle_survives_config_reload() {
    let (mut f, a, _b) = set_up();

    f.niri_state().do_action(Action::ToggleDimInactive, false);
    let config = Config::parse_mem("layout {\n dim-inactive { strength 0.5; }\n}").unwrap();
    f.niri_state().reload_config(Ok(config));
    refresh(&mut f);
    assert!(f.niri().visuals_override.dim_inactive_disabled);
    assert_eq!(dim_alpha(&mut f, a), None);

    f.niri_state().do_action(Action::ToggleDimInactive, false);
    refresh(&mut f);
    assert_eq!(dim_alpha(&mut f, a), Some(0.5));
}

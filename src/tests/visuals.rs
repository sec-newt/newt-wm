use client::ClientId;
use niri_config::binds::Action;
use niri_config::Config;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;

use super::*;
use crate::layout::tile::overlays_visible;
use crate::niri::screenshot_ui_capture_ctx;
use crate::render_helpers::RenderTarget;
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
    assert!(f.niri().visuals_override.dim_inactive_toggled);
    assert_eq!(dim_alpha(&mut f, a), None);

    f.niri_state().do_action(Action::ToggleDimInactive, false);
    refresh(&mut f);
    assert_eq!(dim_alpha(&mut f, a), Some(0.5));
}

fn focus_flash_alpha(f: &mut Fixture, window: MappedId) -> Option<f32> {
    f.niri()
        .layout
        .workspaces()
        .flat_map(|(_, _, ws)| ws.tiles())
        .find(|tile| tile.window().id() == window)
        .unwrap()
        .focus_flash_alpha()
}

// Runs the compositor refresh (which updates keyboard focus) without completing animations.
fn refresh_focus(f: &mut Fixture) {
    f.niri_state().refresh_and_flush_clients();
}

// Like set_up(), but with the given config and with all animations (including the focus flashes
// from mapping the windows) completed.
fn set_up_flash(config: Config) -> (Fixture, MappedId, MappedId) {
    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));

    let id = f.add_client();
    let a = map_window(&mut f, id);
    let b = map_window(&mut f, id);

    f.niri_complete_animations();
    (f, a, b)
}

#[test]
fn keyboard_focus_change_flashes_new_window() {
    let (mut f, a, b) = set_up_flash(Config::default());
    assert_eq!(focus_flash_alpha(&mut f, a), None);
    assert_eq!(focus_flash_alpha(&mut f, b), None);

    f.niri_state().do_action(Action::FocusColumnLeft, false);
    refresh_focus(&mut f);
    assert!(focus_flash_alpha(&mut f, a).is_some());
    assert_eq!(focus_flash_alpha(&mut f, b), None);

    f.niri_complete_animations();
    assert_eq!(focus_flash_alpha(&mut f, a), None);
}

fn keyboard_focus(f: &mut Fixture) -> Option<WlSurface> {
    f.niri().keyboard_focus.surface().cloned()
}

fn wl_surface(f: &mut Fixture, window: MappedId) -> WlSurface {
    f.niri()
        .layout
        .windows()
        .find(|(_, w)| w.id() == window)
        .unwrap()
        .1
        .toplevel()
        .wl_surface()
        .clone()
}

#[test]
fn pointer_focus_change_does_not_flash() {
    let (mut f, a, _b) = set_up_flash(Config::default());
    let a_surface = wl_surface(&mut f, a);
    assert_ne!(keyboard_focus(&mut f), Some(a_surface.clone()));

    f.niri().focus_change_from_pointer = true;
    let window = f
        .niri()
        .layout
        .windows()
        .find(|(_, w)| w.id() == a)
        .unwrap()
        .1
        .window
        .clone();
    f.niri().layout.activate_window(&window);
    refresh_focus(&mut f);
    // Focus really moved to A, so the lack of a flash is down to it coming from the pointer.
    assert_eq!(keyboard_focus(&mut f), Some(a_surface));
    assert_eq!(focus_flash_alpha(&mut f, a), None);
    assert!(!f.niri().focus_change_from_pointer);
}

#[test]
fn keyboard_action_after_pointer_focus_still_flashes() {
    let (mut f, a, _b) = set_up_flash(Config::default());

    // A pointer focus change and a keyboard focus action land before the same refresh.
    f.niri().focus_change_from_pointer = true;
    f.niri_state().do_action(Action::FocusColumnLeft, false);
    refresh_focus(&mut f);
    assert_eq!(keyboard_focus(&mut f), Some(wl_surface(&mut f, a)));
    assert!(focus_flash_alpha(&mut f, a).is_some());
}

#[test]
fn toggle_focus_flash_stops_flashing() {
    let (mut f, a, _b) = set_up_flash(Config::default());

    f.niri_state().do_action(Action::ToggleFocusFlash, false);
    f.niri_state().do_action(Action::FocusColumnLeft, false);
    refresh_focus(&mut f);
    assert_eq!(focus_flash_alpha(&mut f, a), None);
}

#[test]
fn focus_flash_toggle_survives_config_reload() {
    let (mut f, a, b) = set_up_flash(Config::default());

    f.niri_state().do_action(Action::ToggleFocusFlash, false);
    let config = Config::parse_mem("layout {\n dim-inactive { strength 0.5; }\n}").unwrap();
    f.niri_state().reload_config(Ok(config));
    assert!(f.niri().visuals_override.focus_flash_toggled);
    f.niri_state().do_action(Action::FocusColumnLeft, false);
    refresh_focus(&mut f);
    assert_eq!(focus_flash_alpha(&mut f, a), None);

    f.niri_state().do_action(Action::ToggleFocusFlash, false);
    f.niri_state().do_action(Action::FocusColumnRight, false);
    refresh_focus(&mut f);
    assert!(focus_flash_alpha(&mut f, b).is_some());
}

#[test]
fn toggle_dim_inactive_turns_dimming_on_when_off_in_config() {
    let config = Config::parse_mem("layout {\n dim-inactive { off; }\n}").unwrap();
    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));
    let id = f.add_client();
    let a = map_window(&mut f, id);
    let _b = map_window(&mut f, id);

    refresh(&mut f);
    assert_eq!(dim_alpha(&mut f, a), None);

    f.niri_state().do_action(Action::ToggleDimInactive, false);
    refresh(&mut f);
    assert_eq!(dim_alpha(&mut f, a), Some(0.3));

    f.niri_state().do_action(Action::ToggleDimInactive, false);
    refresh(&mut f);
    assert_eq!(dim_alpha(&mut f, a), None);
}

#[test]
fn toggle_focus_flash_turns_flashing_on_when_off_in_config() {
    let config = Config::parse_mem("layout {\n focus-flash { off; }\n}").unwrap();
    let (mut f, a, b) = set_up_flash(config);

    f.niri_state().do_action(Action::ToggleFocusFlash, false);
    f.niri_state().do_action(Action::FocusColumnLeft, false);
    refresh_focus(&mut f);
    assert!(focus_flash_alpha(&mut f, a).is_some());

    f.niri_complete_animations();
    f.niri_state().do_action(Action::ToggleFocusFlash, false);
    f.niri_state().do_action(Action::FocusColumnRight, false);
    refresh_focus(&mut f);
    assert_eq!(focus_flash_alpha(&mut f, b), None);
}

#[test]
fn screenshot_ui_capture_has_no_overlays() {
    // The screenshot UI saves its `Output` capture, so even that one must leave the overlays out.
    let renderer = &mut ();
    for target in [
        RenderTarget::Output,
        RenderTarget::Screencast,
        RenderTarget::ScreenCapture,
    ] {
        let ctx = screenshot_ui_capture_ctx(renderer, target);
        assert!(!overlays_visible(&ctx));
    }
}

#[test]
fn focus_flash_off_in_config_stops_flashing() {
    let config = Config::parse_mem("layout {\n focus-flash { off; }\n}").unwrap();
    let (mut f, a, _b) = set_up_flash(config);

    f.niri_state().do_action(Action::FocusColumnLeft, false);
    refresh_focus(&mut f);
    assert_eq!(focus_flash_alpha(&mut f, a), None);
}

#[test]
fn no_flash_with_animations_off() {
    let config = Config::parse_mem("animations {\n off\n}").unwrap();
    let (mut f, a, _b) = set_up_flash(config);
    // niri_complete_animations() in the setup turns instant completion back off, so restore what
    // `animations { off; }` set.
    f.niri().clock.set_complete_instantly(true);

    f.niri_state().do_action(Action::FocusColumnLeft, false);
    refresh_focus(&mut f);
    assert_eq!(focus_flash_alpha(&mut f, a), None);
}

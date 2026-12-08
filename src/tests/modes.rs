use client::ClientId;
use niri_config::binds::Action;
use niri_config::Config;
use smithay::input::keyboard::Keycode;

use super::input::{evdev, xkb_keycode};
use super::*;

const MODES: &str = r##"
binds {
    Mod+D { enter-mode "win"; }
    Mod+E { enter-mode "one"; }
    WheelScrollUp { zoom-in; }
}

mode "win" {
    sticky
    color "#39ff5a"
    binds {
        Left { focus-column-left; }
        Shift+Left { move-column-left; }
        "1" exit-mode=true { focus-workspace 2; }
    }
}

mode "one" {
    binds {
        T { spawn "true"; }
    }
}
"##;

fn config(extra: &str) -> Config {
    Config::parse_mem(&format!("{MODES}\n{extra}")).unwrap()
}

fn mode(f: &mut Fixture) -> Option<String> {
    f.niri().active_mode.as_ref().map(|m| m.name.clone())
}

fn enter(f: &mut Fixture, name: &str) {
    f.niri_state()
        .do_action(Action::EnterMode(name.to_owned()), false);
}

fn suppressed(f: &mut Fixture, evdev: u32) -> bool {
    let code: Keycode = xkb_keycode(evdev);
    f.niri().suppressed_keys.contains(&code)
}

fn add_window(f: &mut Fixture, id: ClientId) {
    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.commit();
    f.roundtrip(id);

    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.set_size(100, 100);
    window.ack_last_and_commit();
    f.double_roundtrip(id);
}

/// Two windows in two columns, the second one focused.
fn set_up(extra: &str) -> (Fixture, ClientId) {
    let mut f = Fixture::with_config(config(extra));
    f.add_output(1, (1920, 1080));
    let id = f.add_client();
    add_window(&mut f, id);
    add_window(&mut f, id);
    (f, id)
}

fn focused_id(f: &mut Fixture) -> crate::window::mapped::MappedId {
    f.niri().layout.focus().unwrap().id()
}

#[test]
fn enter_and_escape() {
    let (mut f, _) = set_up("");
    enter(&mut f, "win");
    assert_eq!(mode(&mut f).as_deref(), Some("win"));

    f.press_key(evdev::ESC);
    assert_eq!(mode(&mut f), None);
    // The Escape press is swallowed, including its release.
    assert!(suppressed(&mut f, evdev::ESC));
    f.release_key(evdev::ESC);
    assert!(!suppressed(&mut f, evdev::ESC));
}

#[test]
fn mode_binds_replace_keyboard_binds() {
    let (mut f, _) = set_up("");
    let second = focused_id(&mut f);

    // No mode: bare Left is not a bind, so it goes to the client.
    f.press_key(evdev::LEFT);
    assert!(!suppressed(&mut f, evdev::LEFT));
    f.release_key(evdev::LEFT);
    assert_eq!(focused_id(&mut f), second);

    enter(&mut f, "win");
    f.press_key(evdev::LEFT);
    assert!(suppressed(&mut f, evdev::LEFT));
    f.release_key(evdev::LEFT);
    assert_ne!(focused_id(&mut f), second);
}

#[test]
fn sticky_mode_stays_on() {
    let (mut f, _) = set_up("");
    enter(&mut f, "win");
    for _ in 0..2 {
        f.press_key(evdev::LEFT);
        f.release_key(evdev::LEFT);
    }
    assert_eq!(mode(&mut f).as_deref(), Some("win"));
}

#[test]
fn exit_mode_bind_exits() {
    let (mut f, _) = set_up("");
    enter(&mut f, "win");
    f.press_key(evdev::KEY_1);
    f.release_key(evdev::KEY_1);
    assert_eq!(mode(&mut f), None);
    let idx = f
        .niri()
        .layout
        .active_monitor_ref()
        .unwrap()
        .active_workspace_idx();
    assert_eq!(idx, 1);
}

#[test]
fn one_shot_exits_after_bind() {
    let (mut f, _) = set_up("");
    enter(&mut f, "one");
    f.press_key(evdev::T);
    assert_eq!(mode(&mut f), None);
}

#[test]
fn catchall_exits_and_swallows() {
    let (mut f, _) = set_up("");
    enter(&mut f, "win");
    f.press_key(evdev::Q);
    assert_eq!(mode(&mut f), None);
    assert!(suppressed(&mut f, evdev::Q));
    f.release_key(evdev::Q);
    assert!(!suppressed(&mut f, evdev::Q));
}

#[test]
fn modifier_press_does_not_exit_mode() {
    let (mut f, _) = set_up("");
    enter(&mut f, "win");
    f.press_key(evdev::LEFT_SHIFT);
    assert_eq!(mode(&mut f).as_deref(), Some("win"));
    assert!(!suppressed(&mut f, evdev::LEFT_SHIFT));
    f.release_key(evdev::LEFT_SHIFT);
    assert_eq!(mode(&mut f).as_deref(), Some("win"));
}

#[test]
fn lock_and_group_keys_do_not_exit_mode() {
    let (mut f, _) = set_up("");
    enter(&mut f, "win");
    f.press_key(evdev::NUMLOCK);
    assert_eq!(mode(&mut f).as_deref(), Some("win"));
    f.release_key(evdev::NUMLOCK);
    f.press_key(evdev::SCROLLLOCK);
    assert_eq!(mode(&mut f).as_deref(), Some("win"));
    f.release_key(evdev::SCROLLLOCK);
}

#[test]
fn shift_chord_runs_after_modifier() {
    let (mut f, _) = set_up("");
    enter(&mut f, "win");
    let second = focused_id(&mut f);
    f.press_key(evdev::LEFT_SHIFT);
    f.press_key(evdev::LEFT);
    // Shift+Left is a mode bind: it ran (and swallowed the key) and the mode is still on.
    assert!(suppressed(&mut f, evdev::LEFT));
    assert_eq!(mode(&mut f).as_deref(), Some("win"));
    // move-column-left keeps the focused window.
    assert_eq!(focused_id(&mut f), second);
    f.release_key(evdev::LEFT);
    f.release_key(evdev::LEFT_SHIFT);
}

fn zoom(f: &mut Fixture) -> f64 {
    f.niri_complete_animations();
    let o = f.niri_output(1);
    f.niri().output_state[&o].zoom.current()
}

#[test]
fn pointer_binds_pass_through() {
    let (mut f, _) = set_up("");
    f.niri_move_pointer_to_output(1);
    enter(&mut f, "win");
    f.wheel_up();
    assert_eq!(zoom(&mut f), 2.0);
    assert_eq!(mode(&mut f).as_deref(), Some("win"));
}

#[test]
fn pointer_binds_can_be_turned_off() {
    let (mut f, _) = set_up("mode \"win\" {\n sticky\n keep-pointer-binds false\n}\n");
    f.niri_move_pointer_to_output(1);
    enter(&mut f, "win");
    f.wheel_up();
    assert_eq!(zoom(&mut f), 1.0);
    assert_eq!(mode(&mut f).as_deref(), Some("win"));
}

#[test]
fn unknown_mode_is_ignored() {
    let (mut f, _) = set_up("");
    enter(&mut f, "nope");
    assert_eq!(mode(&mut f), None);

    // Entering an unknown mode while another is on keeps the current one.
    enter(&mut f, "win");
    enter(&mut f, "nope");
    assert_eq!(mode(&mut f).as_deref(), Some("win"));
}

#[test]
fn entering_a_mode_replaces_the_active_one() {
    let (mut f, _) = set_up("");
    enter(&mut f, "win");
    enter(&mut f, "one");
    assert_eq!(mode(&mut f).as_deref(), Some("one"));
}

#[test]
fn exit_mode_without_mode_is_a_noop() {
    let (mut f, _) = set_up("");
    f.niri_state().do_action(Action::ExitMode, false);
    assert_eq!(mode(&mut f), None);
}

#[test]
fn locking_exits_mode() {
    let (mut f, id) = set_up("");
    enter(&mut f, "win");
    f.client(id).state.lock_session();
    f.roundtrip(id);
    assert_eq!(mode(&mut f), None);
}

/// A bare wheel bind that lives only inside a mode.
const MODE_ONLY_WHEEL: &str = r#"
mode "scroll" {
    sticky
    binds {
        WheelScrollUp { zoom-in; }
    }
}
"#;

fn set_up_mode_only_wheel() -> Fixture {
    let mut f = Fixture::with_config(Config::parse_mem(MODE_ONLY_WHEEL).unwrap());
    f.add_output(1, (1920, 1080));
    f.niri_move_pointer_to_output(1);
    f
}

#[test]
fn mode_only_wheel_bind_does_not_swallow_scroll_when_mode_is_off() {
    let mut f = set_up_mode_only_wheel();
    assert!(f.niri().mods_with_wheel_binds.is_empty());
    f.wheel_up();
    assert_eq!(zoom(&mut f), 1.0);
}

#[test]
fn mode_only_wheel_bind_works_while_mode_is_on_and_stops_after() {
    let mut f = set_up_mode_only_wheel();
    enter(&mut f, "scroll");
    f.wheel_up();
    assert_eq!(zoom(&mut f), 2.0);

    f.niri_state().do_action(Action::ExitMode, false);
    assert!(f.niri().mods_with_wheel_binds.is_empty());
    f.wheel_up();
    assert_eq!(zoom(&mut f), 2.0);
}

fn green() -> niri_config::Color {
    niri_config::Color::from_rgba8_unpremul(0x39, 0xff, 0x5a, 0xff)
}

/// The focus ring and border active colours of the focused window's tile.
fn active_colors(f: &mut Fixture) -> (niri_config::Color, niri_config::Color) {
    let id = focused_id(f);
    f.niri()
        .layout
        .workspaces()
        .flat_map(|(_, _, ws)| ws.tiles())
        .find(|tile| tile.window().id() == id)
        .map(|tile| (tile.focus_ring_active_color(), tile.border_active_color()))
        .unwrap()
}

fn normal_color() -> niri_config::Color {
    niri_config::FocusRing::default().active_color
}

#[test]
fn mode_color_applies_and_restores() {
    let (mut f, _) = set_up("");
    assert_eq!(active_colors(&mut f).0, normal_color());

    enter(&mut f, "win");
    assert_eq!(active_colors(&mut f), (green(), green()));

    f.niri_state().do_action(Action::ExitMode {}, false);
    assert_eq!(active_colors(&mut f).0, normal_color());
}

#[test]
fn mode_without_color_keeps_ring() {
    let (mut f, _) = set_up("");
    enter(&mut f, "one");
    assert_eq!(active_colors(&mut f).0, normal_color());
}

#[test]
fn reload_without_active_mode_exits_it() {
    let (mut f, _) = set_up("");
    enter(&mut f, "win");
    assert_eq!(active_colors(&mut f).0, green());

    let config =
        Config::parse_mem("mode \"other\" {\n binds {\n T { spawn \"true\"; }\n }\n}").unwrap();
    f.niri_state().reload_config(Ok(config));
    assert_eq!(mode(&mut f), None);
    assert_eq!(active_colors(&mut f).0, normal_color());
}

#[test]
fn reload_with_recoloured_mode_applies_new_colour() {
    let (mut f, _) = set_up("");
    enter(&mut f, "win");

    let config = Config::parse_mem(
        "mode \"win\" {\n sticky\n color \"#ff2bd6\"\n binds {\n Left { focus-column-left; }\n }\n}",
    )
    .unwrap();
    f.niri_state().reload_config(Ok(config));
    assert_eq!(mode(&mut f).as_deref(), Some("win"));
    let pink = niri_config::Color::from_rgba8_unpremul(0xff, 0x2b, 0xd6, 0xff);
    assert_eq!(active_colors(&mut f).0, pink);
}

#[test]
fn mode_color_survives_unrelated_reload() {
    let (mut f, _) = set_up("");
    enter(&mut f, "win");

    f.niri_state().reload_config(Ok(config("")));
    assert_eq!(mode(&mut f).as_deref(), Some("win"));
    assert_eq!(active_colors(&mut f), (green(), green()));
}

#[test]
fn reload_keeps_mode_pointer_binds_live() {
    let (mut f, _) = set_up("");
    f.niri_move_pointer_to_output(1);
    enter(&mut f, "win");

    // A reload that changes the binds recomputes which scrolls are live.
    f.niri_state().reload_config(Ok(config(
        "mode \"extra\" {\n binds {\n T { spawn \"true\"; }\n }\n}",
    )));
    assert_eq!(mode(&mut f).as_deref(), Some("win"));
    f.wheel_up();
    assert_eq!(zoom(&mut f), 2.0);
}

#[test]
fn one_shot_wheel_bind_runs_once_per_event() {
    let config = r#"
mode "once" {
    binds {
        WheelScrollUp { zoom-in; }
    }
}
"#;
    let mut f = Fixture::with_config(Config::parse_mem(config).unwrap());
    f.add_output(1, (1920, 1080));
    f.niri_move_pointer_to_output(1);
    enter(&mut f, "once");

    // Three notches in one event: the first runs the bind and leaves the mode, so the rest must
    // not run the mode's bind.
    f.wheel_up_ticks(3);
    assert_eq!(mode(&mut f), None);
    assert_eq!(zoom(&mut f), 2.0);
}

#[test]
fn general_pointer_bind_with_exit_mode_leaves_sticky_mode() {
    let config = r#"
binds {
    WheelScrollUp exit-mode=true { zoom-in; }
}

mode "win" {
    sticky
    binds {
        Left { focus-column-left; }
    }
}
"#;
    let mut f = Fixture::with_config(Config::parse_mem(config).unwrap());
    f.add_output(1, (1920, 1080));
    f.niri_move_pointer_to_output(1);
    enter(&mut f, "win");

    f.wheel_up();
    assert_eq!(zoom(&mut f), 2.0);
    assert_eq!(mode(&mut f), None);
}

#[test]
fn entering_and_leaving_a_mode_bumps_the_epoch() {
    let (mut f, _) = set_up("");
    let start = f.niri().mode_epoch;
    enter(&mut f, "win");
    assert_ne!(f.niri().mode_epoch, start);
    let entered = f.niri().mode_epoch;
    f.niri_state().do_action(Action::ExitMode, false);
    assert_ne!(f.niri().mode_epoch, entered);

    // Leaving when no mode is on changes nothing, so a held key's repeat keeps going.
    let left = f.niri().mode_epoch;
    f.niri_state().do_action(Action::ExitMode, false);
    assert_eq!(f.niri().mode_epoch, left);
}

#[test]
fn mode_wheel_bind_wins_over_overview_scrolling() {
    let mut f = set_up_mode_only_wheel();
    f.niri_state().do_action(Action::ToggleOverview, false);
    f.niri_complete_animations();
    assert!(f.niri().layout.is_overview_open());
    enter(&mut f, "scroll");
    f.wheel_up();
    assert_eq!(zoom(&mut f), 2.0);
}

#[test]
fn opening_screenshot_ui_exits_mode() {
    let mut f = set_up_mode_only_wheel();
    enter(&mut f, "scroll");
    f.niri_state().open_screenshot_ui(false, None);
    assert_eq!(mode(&mut f), None);
}

#[test]
fn shift_scroll_in_overview_does_not_end_one_shot_mode() {
    let config = r#"
mode "once" {
    binds {
        WheelScrollUp { zoom-in; }
    }
}
"#;
    let mut f = Fixture::with_config(Config::parse_mem(config).unwrap());
    f.add_output(1, (1920, 1080));
    f.niri_move_pointer_to_output(1);
    f.niri_state().do_action(Action::ToggleOverview, false);
    f.niri_complete_animations();
    enter(&mut f, "once");

    // Shift+scroll in the overview is the built-in column scrolling, not the mode's bare bind.
    f.press_key(evdev::LEFT_SHIFT);
    f.wheel_up();
    f.release_key(evdev::LEFT_SHIFT);
    assert_eq!(mode(&mut f).as_deref(), Some("once"));
    assert_eq!(zoom(&mut f), 1.0);
}

#[test]
fn hotkey_overlay_in_a_one_shot_mode_keeps_the_mode() {
    let config = Config::parse_mem(
        r#"
hotkey-overlay {
    skip-at-startup
}
mode "one" {
    binds {
        Q { show-hotkey-overlay; }
        T { spawn "true"; }
    }
}
"#,
    )
    .unwrap();
    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));
    enter(&mut f, "one");

    f.press_key(evdev::Q);
    f.release_key(evdev::Q);
    // The help key shows the mode's keys and leaves the mode on.
    assert_eq!(mode(&mut f).as_deref(), Some("one"));
    assert!(f.niri().hotkey_overlay.is_open());

    // The next key both runs and closes the overlay; this one-shot mode then ends.
    f.press_key(evdev::T);
    assert_eq!(mode(&mut f), None);
    assert!(!f.niri().hotkey_overlay.is_open());
}

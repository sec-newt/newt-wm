//! The hotkey overlay and the exit dialog stay open while you zoom in to read them.

use niri_config::binds::Action;
use niri_config::Config;

use super::input::evdev;
use super::*;

const BINDS: &str = r##"
binds {
    Super+Equal { zoom-in; }
    Super+Q { close-window; }
    WheelScrollUp { zoom-in; }
}
"##;

fn set_up() -> Fixture {
    let mut f = Fixture::with_config(Config::parse_mem(BINDS).unwrap());
    f.add_output(1, (1920, 1080));
    f
}

fn zoom(f: &mut Fixture) -> f64 {
    f.niri_complete_animations();
    let o = f.niri_output(1);
    f.niri().output_state[&o].zoom.current()
}

fn open_overlay(f: &mut Fixture) {
    f.niri_state().do_action(Action::ShowHotkeyOverlay, false);
    assert!(f.niri().hotkey_overlay.is_open());
}

fn overlay_open(f: &mut Fixture) -> bool {
    f.niri().hotkey_overlay.is_open()
}

fn tap(f: &mut Fixture, key: u32) {
    f.press_key(key);
    f.release_key(key);
}

#[test]
fn modifiers_alone_leave_the_overlay_open() {
    let mut f = set_up();
    open_overlay(&mut f);
    for key in [
        evdev::LEFT_META,
        evdev::LEFT_SHIFT,
        evdev::LEFT_CTRL,
        evdev::LEFT_ALT,
        evdev::CAPS_LOCK,
    ] {
        tap(&mut f, key);
        assert!(overlay_open(&mut f), "key {key} closed the overlay");
    }
}

#[test]
fn scrolling_zooms_without_closing_the_overlay() {
    let mut f = set_up();
    open_overlay(&mut f);
    f.wheel_up();
    assert!(overlay_open(&mut f));
    assert_eq!(zoom(&mut f), 2.0);
}

#[test]
fn zoom_keys_leave_the_overlay_open() {
    let mut f = set_up();
    open_overlay(&mut f);
    f.press_key(evdev::LEFT_META);
    tap(&mut f, evdev::EQUAL);
    f.release_key(evdev::LEFT_META);
    assert!(overlay_open(&mut f));
    assert_eq!(zoom(&mut f), 2.0);
}

#[test]
fn other_keys_still_close_the_overlay() {
    let mut f = set_up();
    open_overlay(&mut f);
    tap(&mut f, evdev::ESC);
    assert!(!overlay_open(&mut f));

    open_overlay(&mut f);
    tap(&mut f, evdev::Q);
    assert!(!overlay_open(&mut f));

    // A bind that isn't zoom closes it too.
    open_overlay(&mut f);
    f.press_key(evdev::LEFT_META);
    tap(&mut f, evdev::Q);
    f.release_key(evdev::LEFT_META);
    assert!(!overlay_open(&mut f));
}

#[test]
fn exit_dialog_survives_modifiers_and_scroll() {
    let mut f = set_up();
    f.niri_state().do_action(Action::Quit(false), false);
    if !f.niri().exit_confirm_dialog.is_open() {
        // The dialog couldn't render here (no fonts); nothing to test.
        return;
    }

    tap(&mut f, evdev::LEFT_META);
    tap(&mut f, evdev::CAPS_LOCK);
    assert!(f.niri().exit_confirm_dialog.is_open());

    f.wheel_up();
    assert!(f.niri().exit_confirm_dialog.is_open());
    assert_eq!(zoom(&mut f), 2.0);

    // Any other key still cancels it.
    tap(&mut f, evdev::Q);
    assert!(!f.niri().exit_confirm_dialog.is_open());
}

#[test]
fn overlay_kept_open_follows_a_mode_ending() {
    let config = Config::parse_mem(
        r##"
binds {
    Super+Q { close-window; }
}

mode "zoom" {
    binds {
        Equal { zoom-in; }
    }
}
"##,
    )
    .unwrap();
    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));

    f.niri_state()
        .do_action(Action::EnterMode(String::from("zoom")), false);
    open_overlay(&mut f);
    assert_eq!(f.niri().hotkey_overlay.mode(), Some("zoom"));

    // The one-shot mode's zoom bind keeps the overlay open but ends the mode: the overlay now
    // lists the general keys, which are the ones that work.
    tap(&mut f, evdev::EQUAL);
    assert!(f.niri().active_mode.is_none());
    assert!(overlay_open(&mut f));
    assert_eq!(f.niri().hotkey_overlay.mode(), None);
    assert_eq!(zoom(&mut f), 2.0);
}

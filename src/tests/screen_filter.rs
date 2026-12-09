use niri_config::binds::Action;
use niri_config::{CrtMode, ScreenFilter};

use super::*;
use crate::screen_filter::ScreenFilterState;

#[test]
fn invert_and_dim_actions_toggle_state() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    f.niri_state().do_action(Action::ToggleInvert, false);
    assert!(f.niri().screen_filter.invert);
    f.niri_state().do_action(Action::ScreenDimOn, false);
    f.niri_state().do_action(Action::ScreenDimOn, false); // idempotent
    assert!(f.niri().screen_filter.dim);
    f.niri_state().do_action(Action::ToggleScreenDim, false);
    assert!(!f.niri().screen_filter.dim);
    f.niri_state().do_action(Action::ScreenDimOff, false);
    assert!(!f.niri().screen_filter.dim);
}

#[test]
fn reload_keeps_runtime_invert_unless_config_changes_it() {
    let mut s = ScreenFilterState {
        invert: true,
        dim: false,
        crt: CrtMode::Off,
    };
    let off = ScreenFilter::default();
    s.on_config_reload(&off, &off);
    assert!(s.invert);
    let on = ScreenFilter {
        invert: true,
        ..off.clone()
    };
    s.invert = false;
    s.on_config_reload(&off, &on);
    assert!(s.invert);
}

#[test]
fn brightness_is_one_unless_dimmed() {
    let cfg = ScreenFilter::default();
    let inverted = ScreenFilterState {
        invert: true,
        dim: false,
        crt: CrtMode::Off,
    };
    assert_eq!(inverted.brightness(&cfg), 1.0);
    let dimmed = ScreenFilterState {
        invert: false,
        dim: true,
        crt: CrtMode::Off,
    };
    assert_eq!(dimmed.brightness(&cfg), 0.35);
}

#[test]
fn crt_actions_cycle_and_set_mode() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    assert_eq!(f.niri().screen_filter.crt, CrtMode::Off);
    f.niri_state().do_action(Action::ToggleCrt, false);
    assert_eq!(f.niri().screen_filter.crt, CrtMode::Flat);
    f.niri_state().do_action(Action::ToggleCrt, false);
    assert_eq!(f.niri().screen_filter.crt, CrtMode::Curved);
    f.niri_state().do_action(Action::ToggleCrt, false);
    assert_eq!(f.niri().screen_filter.crt, CrtMode::Off);
    f.niri_state()
        .do_action(Action::SetCrtMode(CrtMode::Curved), false);
    assert_eq!(f.niri().screen_filter.crt, CrtMode::Curved);
    f.niri_state().do_action(Action::CrtOff, false);
    assert_eq!(f.niri().screen_filter.crt, CrtMode::Off);
}

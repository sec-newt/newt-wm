use niri_config::binds::Action;
use niri_config::ScreenFilter;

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
    };
    let off = ScreenFilter::default();
    s.on_config_reload(&off, &off);
    assert!(s.invert);
    let on = ScreenFilter {
        invert: true,
        ..off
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
    };
    assert_eq!(inverted.brightness(&cfg), 1.0);
    let dimmed = ScreenFilterState {
        invert: false,
        dim: true,
    };
    assert_eq!(dimmed.brightness(&cfg), 0.35);
}

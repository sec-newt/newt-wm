use std::time::Duration;

use niri_config::binds::Action;
use niri_config::FloatOrInt;
use smithay::utils::Point;

use super::input::evdev;
use super::*;

#[test]
fn zoom_actions_step_and_reset() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    let s = f.niri_state();
    s.do_action(Action::ZoomIn, false);
    s.do_action(Action::ZoomIn, false);
    f.niri_complete_animations();
    let o = f.niri_output(1);
    assert_eq!(f.niri().output_state[&o].zoom.current(), 3.0);
    f.niri_state().do_action(Action::ZoomReset, false);
    f.niri_complete_animations();
    assert_eq!(f.niri().output_state[&o].zoom.current(), 1.0);
}

#[test]
fn set_zoom_is_clamped() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    f.niri_state()
        .do_action(Action::SetZoom(FloatOrInt(50.0)), false);
    f.niri_complete_animations();
    let o = f.niri_output(1);
    assert_eq!(f.niri().output_state[&o].zoom.current(), 10.0);
}

#[test]
fn zoom_acts_on_output_under_cursor_only() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    f.add_output(2, (1280, 720));
    f.niri_move_pointer_to_output(2);
    f.niri_state().do_action(Action::ZoomIn, false);
    f.niri_complete_animations();
    let (o1, o2) = (f.niri_output(1), f.niri_output(2));
    assert_eq!(f.niri().output_state[&o1].zoom.current(), 1.0);
    assert_eq!(f.niri().output_state[&o2].zoom.current(), 2.0);
}

#[test]
fn zoom_survives_output_removal_and_readd() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    f.add_output(2, (1280, 720));
    f.niri_move_pointer_to_output(2);
    f.niri_state().do_action(Action::ZoomIn, false);
    let o2 = f.niri_output(2);
    f.niri().remove_output(&o2);
    f.niri_state().do_action(Action::ZoomIn, false); // must not panic
    f.add_output(2, (1280, 720));
    f.niri_complete_animations();
    let o2 = f.niri_output(2);
    assert_eq!(f.niri().output_state[&o2].zoom.current(), 1.0);
}

#[test]
fn cursor_motion_updates_focal_of_output_under_cursor() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    f.add_output(2, (1280, 720));
    f.niri_move_pointer_to_output(2);
    let o2 = f.niri_output(2);
    let focal = f.niri().output_state[&o2].zoom.focal();
    assert_eq!((focal.x, focal.y), (640., 360.));
}

#[test]
fn ipc_zoom_actions_round_trip() {
    use niri_config::binds::Action as C;
    assert_eq!(
        C::from(niri_ipc::Action::SetZoom { level: 2.5 }),
        C::SetZoom(FloatOrInt(2.5))
    );
    assert_eq!(C::from(niri_ipc::Action::ZoomIn {}), C::ZoomIn);
}

#[test]
fn zoom_action_refreshes_focal_after_output_readd() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    f.add_output(2, (1280, 720));
    f.niri_move_pointer_to_output(2);
    let o2 = f.niri_output(2);
    f.niri().remove_output(&o2);
    f.add_output(2, (1280, 720));
    // The cursor has not moved since the re-add, so the fresh state has a stale focal.
    f.niri_state().do_action(Action::ZoomIn, false);
    let o2 = f.niri_output(2);
    let state = &f.niri().output_state[&o2];
    assert_eq!(state.zoom.target(), 2.0);
    let focal = state.zoom.focal();
    assert_eq!((focal.x, focal.y), (640., 360.));
}

fn open_window(f: &mut Fixture, w: u16, h: u16) {
    let id = f.add_client();
    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.commit();
    f.roundtrip(id);
    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.set_size(w, h);
    window.ack_last_and_commit();
    f.double_roundtrip(id);
}

#[test]
fn zoom_to_window_fills_the_screen_width() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    open_window(&mut f, 640, 400);
    f.niri_complete_animations();

    f.niri_state().do_action(Action::ZoomToWindow, false);
    f.niri_complete_animations();

    let o = f.niri_output(1);
    let niri = f.niri();
    let rect = niri
        .layout
        .monitor_for_output(&o)
        .unwrap()
        .active_tile_visual_rectangle()
        .unwrap();
    let state = &niri.output_state[&o];
    let level = state.zoom.current();
    assert!((level - 1920. / rect.size.w).abs() < 1e-6, "level {level}");

    let focal = state.zoom.focal();
    let left = crate::zoom::map_to_screen(rect.loc, focal, level);
    let right = crate::zoom::map_to_screen(rect.loc + rect.size.to_point(), focal, level);
    assert!(left.x.abs() < 1e-6 && (right.x - 1920.).abs() < 1e-6);
    // Taller than the screen at this level, so the top of the window is kept in view.
    assert!(rect.size.h * level > 1080.);
    assert!(left.y.abs() < 1e-6, "top {}", left.y);

    // The cursor sits on the focal point, so the view stays put until it moves.
    let pointer = niri.seat.get_pointer().unwrap().current_location();
    assert_eq!((pointer.x, pointer.y), (focal.x, focal.y));
}

#[test]
fn zoom_to_window_without_a_window_does_nothing() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    f.niri_state().do_action(Action::ZoomToWindow, false);
    f.niri_complete_animations();
    let o = f.niri_output(1);
    assert_eq!(f.niri().output_state[&o].zoom.current(), 1.0);
}

#[test]
fn locate_pointer_rings_then_stops() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    f.niri_state().do_action(Action::LocatePointer, false);
    assert!(f.niri().locate_pointer.are_animations_ongoing());
    f.niri_complete_animations();
    assert!(!f.niri().locate_pointer.are_animations_ongoing());
}

#[test]
fn ipc_zoom_to_window_and_locate_pointer_round_trip() {
    use niri_config::binds::Action as C;
    assert_eq!(C::from(niri_ipc::Action::ZoomToWindow {}), C::ZoomToWindow);
    assert_eq!(
        C::from(niri_ipc::Action::LocatePointer {}),
        C::LocatePointer
    );
}

#[test]
fn zoom_follow_rect_brings_a_caret_into_view() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    open_window(&mut f, 640, 400);
    f.niri_complete_animations();
    let o = f.niri_output(1);

    // Without zoom there is nothing to pan.
    let caret = |id| Action::ZoomFollowRect {
        id,
        rect: (600, 300, 2, 20),
        from_geometry: false,
        units: Default::default(),
    };
    let before = f.niri().output_state[&o].zoom.focal();
    f.niri_state().do_action(caret(None), false);
    assert_eq!(f.niri().output_state[&o].zoom.focal(), before);

    // Zoom in around the top-left corner, so the caret is off screen.
    f.niri_state().move_cursor(Point::from((0., 0.)));
    f.niri_state()
        .do_action(Action::SetZoom(FloatOrInt(4.0)), false);
    f.niri_complete_animations();

    let window = f
        .niri()
        .layout
        .monitor_for_output(&o)
        .unwrap()
        .active_window_rectangle()
        .unwrap();
    let id = f.niri().layout.focus().unwrap().id().get();
    // A stale window id is ignored.
    f.niri_state().do_action(caret(Some(id + 1)), false);
    assert_eq!(
        f.niri().output_state[&o].zoom.focal(),
        Point::from((0., 0.))
    );

    f.niri_state().do_action(caret(Some(id)), false);
    let niri = f.niri();
    let focal = niri.output_state[&o].zoom.focal();
    // The test window's surface starts at its geometry.
    let top_left = window.loc + Point::from((600., 300.));
    let p = crate::zoom::map_to_screen(top_left, focal, 4.0);
    assert!(
        (0. ..=1920.).contains(&p.x) && (0. ..=1080.).contains(&p.y),
        "{p:?}"
    );
    let pointer = niri.seat.get_pointer().unwrap().current_location();
    assert_eq!((pointer.x, pointer.y), (focal.x, focal.y));
}

/// Zooms in at the top-left corner with a window open, so a caret at (600, 300) is off screen.
fn zoomed_with_offscreen_caret(f: &mut Fixture) -> (Action, Point<f64, smithay::utils::Logical>) {
    f.add_output(1, (1920, 1080));
    open_window(f, 640, 400);
    f.niri_complete_animations();
    f.niri_state().move_cursor(Point::from((0., 0.)));
    f.niri_state()
        .do_action(Action::SetZoom(FloatOrInt(4.0)), false);
    f.niri_complete_animations();
    let caret = Action::ZoomFollowRect {
        id: None,
        rect: (600, 300, 2, 20),
        from_geometry: false,
        units: Default::default(),
    };
    (caret, Point::from((0., 0.)))
}

fn press_at(f: &mut Fixture, ms: u64) {
    let niri = f.niri();
    niri.clock.set_unadjusted(Duration::from_millis(ms));
    niri.last_pointer_press = Some(niri.clock.now_unadjusted());
}

#[test]
fn zoom_follow_waits_after_a_click() {
    let mut f = Fixture::new();
    let (caret, start) = zoomed_with_offscreen_caret(&mut f);
    let o = f.niri_output(1);
    let pointer = |f: &mut Fixture| f.niri().seat.get_pointer().unwrap().current_location();

    // A click just now: the caret report neither pans nor moves the pointer.
    press_at(&mut f, 10_000);
    f.niri().clock.set_unadjusted(Duration::from_millis(10_499));
    f.niri_state().do_action(caret.clone(), false);
    assert_eq!(f.niri().output_state[&o].zoom.focal(), start);
    assert_eq!(pointer(&mut f), start);

    // Once the pause is over, caret moves are followed again.
    f.niri().clock.set_unadjusted(Duration::from_millis(10_500));
    f.niri_state().do_action(caret, false);
    let focal = f.niri().output_state[&o].zoom.focal();
    assert_ne!(focal, start);
    assert_eq!(pointer(&mut f), focal);
}

#[test]
fn zoom_follow_click_pause_can_be_turned_off() {
    let config = niri_config::Config::parse_mem("zoom { click-pause-ms 0; }").unwrap();
    let mut f = Fixture::with_config(config);
    let (caret, start) = zoomed_with_offscreen_caret(&mut f);
    let o = f.niri_output(1);

    press_at(&mut f, 10_000);
    f.niri_state().do_action(caret, false);
    assert_ne!(f.niri().output_state[&o].zoom.focal(), start);
}

#[test]
fn focus_highlight_still_draws_after_a_click() {
    let mut f = Fixture::new();
    let (_, start) = zoomed_with_offscreen_caret(&mut f);
    let o = f.niri_output(1);
    let id = f.niri().layout.focus().unwrap().id().get();

    press_at(&mut f, 10_000);
    f.niri_state().do_action(
        Action::FocusHighlight {
            id: Some(id),
            rect: (600, 300, 80, 20),
            no_follow: false,
            from_geometry: false,
            units: Default::default(),
            refresh: false,
        },
        false,
    );
    // The outline is drawn, but the view stays where the click was.
    assert!(f.niri().focus_highlight.target().is_some());
    assert_eq!(f.niri().output_state[&o].zoom.focal(), start);
}

#[test]
fn zoom_follow_never_takes_the_pointer_from_the_mouse() {
    let mut f = Fixture::new();
    let (caret, _) = zoomed_with_offscreen_caret(&mut f);
    let pointer = |f: &mut Fixture| f.niri().seat.get_pointer().unwrap().current_location();

    // The mouse moved last, however long ago: caret reports leave it alone.
    f.move_mouse(10., 10.);
    let moved = pointer(&mut f);
    f.niri_state().do_action(caret.clone(), false);
    assert_eq!(pointer(&mut f), moved);

    // Holding a modifier, as for zooming with the wheel, isn't typing.
    f.press_key(evdev::LEFT_META);
    f.niri_state().do_action(caret.clone(), false);
    assert_eq!(pointer(&mut f), moved);
    f.release_key(evdev::LEFT_META);

    // Typing is followed again, until the mouse moves.
    f.press_key(evdev::Q);
    f.release_key(evdev::Q);
    f.niri_state().do_action(caret.clone(), false);
    assert_ne!(pointer(&mut f), moved);
    f.move_mouse(-1000., -1000.);
    let moved = pointer(&mut f);
    f.niri_state().do_action(caret, false);
    assert_eq!(pointer(&mut f), moved);
}

#[test]
fn zoom_follow_can_be_turned_off() {
    let pointer = |f: &mut Fixture| f.niri().seat.get_pointer().unwrap().current_location();

    let config = niri_config::Config::parse_mem("zoom { follow false; }").unwrap();
    let mut f = Fixture::with_config(config);
    let (caret, start) = zoomed_with_offscreen_caret(&mut f);
    f.niri_state().do_action(caret, false);
    assert_eq!(pointer(&mut f), start);

    let mut f = Fixture::new();
    let (caret, start) = zoomed_with_offscreen_caret(&mut f);
    f.niri_state().do_action(Action::ToggleZoomFollow, false);
    f.niri_state().do_action(caret.clone(), false);
    assert_eq!(pointer(&mut f), start);
    f.niri_state().do_action(Action::ToggleZoomFollow, false);
    f.niri_state().do_action(caret, false);
    assert_ne!(pointer(&mut f), start);
}

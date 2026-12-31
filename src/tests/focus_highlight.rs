use niri_config::binds::{Action, RectUnits};
use niri_config::FloatOrInt;
use smithay::utils::Point;

use super::client::ClientId;
use super::*;

fn open_window(f: &mut Fixture, w: u16, h: u16) -> ClientId {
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
    id
}

fn highlight(id: Option<u64>, no_follow: bool) -> Action {
    Action::FocusHighlight {
        id,
        rect: (600, 300, 120, 30),
        no_follow,
        from_geometry: false,
        units: Default::default(),
        refresh: false,
    }
}

fn focused_id(f: &mut Fixture) -> u64 {
    f.niri().layout.focus().unwrap().id().get()
}

#[test]
fn highlight_is_kept_for_the_focused_window_only() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    open_window(&mut f, 640, 400);
    f.niri_complete_animations();
    let id = focused_id(&mut f);

    f.niri_state()
        .do_action(highlight(Some(id + 1), false), false);
    assert_eq!(f.niri().focus_highlight.target(), None, "stale window id");

    f.niri_state().do_action(highlight(Some(id), false), false);
    let target = f.niri().focus_highlight.target().unwrap();
    assert_eq!(target.window_id, id);
    assert_eq!(target.rect.loc, Point::from((600., 300.)));
    assert_eq!((target.rect.size.w, target.rect.size.h), (120., 30.));

    f.niri_state().do_action(Action::FocusHighlightClear, false);
    assert_eq!(f.niri().focus_highlight.target(), None);
}

#[test]
fn gtk4_rects_count_from_the_geometry() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    // A window with a 20 px client-side shadow around a 600x360 window.
    let id = f.add_client();
    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.commit();
    f.roundtrip(id);
    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.set_size(640, 400);
    window.set_window_geometry(20, 20, 600, 360);
    window.ack_last_and_commit();
    f.double_roundtrip(id);
    f.niri_complete_animations();
    let id = focused_id(&mut f);

    // GTK 3 and Qt count from the surface: kept as is.
    f.niri_state().do_action(highlight(Some(id), true), false);
    let target = f.niri().focus_highlight.target().unwrap();
    assert_eq!(target.rect.loc, Point::from((600., 300.)));

    // GTK 4 counts from the geometry: moved past the shadow.
    f.niri_state().do_action(
        Action::FocusHighlight {
            id: Some(id),
            rect: (600, 300, 120, 30),
            no_follow: true,
            from_geometry: true,
            units: Default::default(),
            refresh: false,
        },
        false,
    );
    let target = f.niri().focus_highlight.target().unwrap();
    assert_eq!(target.rect.loc, Point::from((620., 320.)));
}

#[test]
fn refresh_keeps_a_pointer_hidden_highlight_hidden() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    open_window(&mut f, 640, 400);
    f.niri_complete_animations();
    let id = focused_id(&mut f);
    let refresh = |id| Action::FocusHighlight {
        id: Some(id),
        rect: (600, 340, 120, 30),
        no_follow: true,
        from_geometry: false,
        units: Default::default(),
        refresh: true,
    };

    f.niri_state().do_action(highlight(Some(id), true), false);
    // What moving the pointer does with `keyboard-only`.
    f.niri().focus_highlight.set_target(None);
    f.niri().focus_highlight.hidden_by_pointer = true;

    // The window resized and newt-caret looked again: stays hidden.
    f.niri_state().do_action(refresh(id), false);
    assert_eq!(f.niri().focus_highlight.target(), None);

    // Focus moved: shown again, and later refreshes move it.
    f.niri_state().do_action(highlight(Some(id), true), false);
    assert!(f.niri().focus_highlight.target().is_some());
    f.niri_state().do_action(refresh(id), false);
    let target = f.niri().focus_highlight.target().unwrap();
    assert_eq!(target.rect.loc, Point::from((600., 340.)));
}

#[test]
fn a_clear_for_another_window_is_ignored() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    open_window(&mut f, 640, 400);
    f.niri_complete_animations();
    let id = focused_id(&mut f);

    f.niri_state().do_action(highlight(Some(id), true), false);
    f.niri_state()
        .do_action(Action::FocusHighlightClearFor(id + 1), false);
    assert!(f.niri().focus_highlight.target().is_some());
    f.niri_state()
        .do_action(Action::FocusHighlightClearFor(id), false);
    assert_eq!(f.niri().focus_highlight.target(), None);
}

#[test]
fn focusing_another_window_clears_the_highlight() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    open_window(&mut f, 640, 400);
    open_window(&mut f, 640, 400);
    f.niri_complete_animations();
    let id = focused_id(&mut f);
    f.niri_state().do_action(highlight(Some(id), false), false);
    assert!(f.niri().focus_highlight.target().is_some());

    f.niri_state().do_action(Action::FocusColumnLeft, false);
    f.niri_state().update_keyboard_focus();
    assert_ne!(focused_id(&mut f), id);
    assert_eq!(f.niri().focus_highlight.target(), None);
}

#[test]
fn highlight_is_drawn_where_the_window_is() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    open_window(&mut f, 640, 400);
    f.niri_complete_animations();
    let o = f.niri_output(1);
    let niri = f.niri();
    let mapped = niri.layout.focus().unwrap();
    let mon = niri.layout.monitor_for_output(&o).unwrap();
    let (drawn, zoom) = mon.window_render_rectangle(&mapped.window).unwrap();
    assert_eq!(zoom, 1.);
    assert_eq!(drawn, mon.active_window_rectangle().unwrap());
}

#[test]
fn highlight_pans_the_zoom_unless_told_not_to() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    open_window(&mut f, 640, 400);
    f.niri_complete_animations();
    let o = f.niri_output(1);
    let id = focused_id(&mut f);

    // Zoom in around the top-left corner, so the control is off screen.
    f.niri_state().move_cursor(Point::from((0., 0.)));
    f.niri_state()
        .do_action(Action::SetZoom(FloatOrInt(4.0)), false);
    f.niri_complete_animations();
    let origin = Point::from((0., 0.));

    f.niri_state().do_action(highlight(Some(id), true), false);
    assert_eq!(f.niri().output_state[&o].zoom.focal(), origin, "no-follow");

    f.niri_state().do_action(highlight(Some(id), false), false);
    assert_ne!(f.niri().output_state[&o].zoom.focal(), origin);
}

#[test]
fn zoom_follow_off_only_draws() {
    let mut f = Fixture::with_config(
        niri_config::Config::parse_mem("focus-highlight {\n zoom-follow false\n}").unwrap(),
    );
    f.add_output(1, (1920, 1080));
    open_window(&mut f, 640, 400);
    f.niri_complete_animations();
    let o = f.niri_output(1);
    let id = focused_id(&mut f);
    f.niri_state().move_cursor(Point::from((0., 0.)));
    f.niri_state()
        .do_action(Action::SetZoom(FloatOrInt(4.0)), false);
    f.niri_complete_animations();

    f.niri_state().do_action(highlight(Some(id), false), false);
    assert_eq!(
        f.niri().output_state[&o].zoom.focal(),
        Point::from((0., 0.))
    );
    assert!(f.niri().focus_highlight.target().is_some());
}

#[test]
fn turned_off_highlight_does_not_pan() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    open_window(&mut f, 640, 400);
    f.niri_complete_animations();
    let o = f.niri_output(1);
    let id = focused_id(&mut f);
    f.niri_state().move_cursor(Point::from((0., 0.)));
    f.niri_state()
        .do_action(Action::SetZoom(FloatOrInt(4.0)), false);
    f.niri_complete_animations();

    f.niri_state()
        .do_action(Action::ToggleFocusHighlight, false);
    f.niri_state().do_action(highlight(Some(id), false), false);
    assert_eq!(
        f.niri().output_state[&o].zoom.focal(),
        Point::from((0., 0.))
    );
}

#[test]
fn report_is_ignored_when_the_window_lacks_keyboard_focus() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    open_window(&mut f, 640, 400);
    f.niri_complete_animations();
    let id = focused_id(&mut f);
    // Something else (here the screenshot UI; a launcher works the same way) has the keyboard.
    f.niri().keyboard_focus = crate::niri::KeyboardFocus::ScreenshotUi;
    f.niri_state().do_action(highlight(Some(id), false), false);
    assert_eq!(f.niri().focus_highlight.target(), None);
}

#[test]
fn toggle_turns_it_off_and_on() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    f.niri_state()
        .do_action(Action::ToggleFocusHighlight, false);
    assert!(f.niri().focus_highlight.disabled);
    f.niri_state()
        .do_action(Action::ToggleFocusHighlight, false);
    assert!(!f.niri().focus_highlight.disabled);
}

#[test]
fn ipc_round_trip() {
    use niri_config::binds::Action as C;
    assert_eq!(
        C::from(niri_ipc::Action::FocusHighlight {
            id: Some(3),
            x: 1,
            y: 2,
            width: 3,
            height: 4,
            no_follow: true,
            from_geometry: true,
            pixels: false,
            app_width: Some(800),
            app_height: Some(600),
            refresh: true,
        }),
        C::FocusHighlight {
            id: Some(3),
            rect: (1, 2, 3, 4),
            no_follow: true,
            from_geometry: true,
            units: RectUnits::App {
                width: 800,
                height: 600,
            },
            refresh: true,
        }
    );
    assert_eq!(
        C::from(niri_ipc::Action::ToggleFocusHighlight {}),
        C::ToggleFocusHighlight
    );
}

/// Reports a control at (100, 200) sized 40x20 in `units` and returns where the outline went.
fn outlined_at(f: &mut Fixture, units: RectUnits) -> (f64, f64, f64, f64) {
    let id = Some(focused_id(f));
    f.niri_state().do_action(
        Action::FocusHighlight {
            id,
            rect: (100, 200, 40, 20),
            no_follow: true,
            from_geometry: false,
            units,
            refresh: false,
        },
        false,
    );
    let r = f.niri().focus_highlight.target().unwrap().rect;
    (r.loc.x, r.loc.y, r.size.w, r.size.h)
}

#[test]
fn rects_in_an_apps_own_units_are_scaled_to_the_window() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    open_window(&mut f, 1000, 750);
    f.niri_complete_animations();
    let app = |width, height| RectUnits::App { width, height };

    // Qt with QT_FONT_DPI=120 thinks its 1000x750 window is 800x600.
    assert_eq!(outlined_at(&mut f, app(800, 600)), (125., 250., 50., 25.));
    // Rounding in the app's size is fine.
    assert_eq!(outlined_at(&mut f, app(800, 601)), (125., 250., 50., 25.));
    // No scaling of its own.
    assert_eq!(outlined_at(&mut f, app(1000, 750)), (100., 200., 40., 20.));
    // A size of another shape isn't the surface's: leave the numbers alone.
    assert_eq!(outlined_at(&mut f, app(800, 700)), (100., 200., 40., 20.));
    assert_eq!(outlined_at(&mut f, app(0, 0)), (100., 200., 40., 20.));
    assert_eq!(outlined_at(&mut f, app(-5, 600)), (100., 200., 40., 20.));
}

#[test]
fn rects_in_pixels_are_scaled_by_the_output() {
    let config = niri_config::Config::parse_mem(r#"output "headless-1" { scale 1.25; }"#).unwrap();
    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));
    open_window(&mut f, 1000, 750);
    f.niri_complete_animations();
    let scale = f.niri_output(1).current_scale().fractional_scale();
    assert_eq!(scale, 1.25);
    assert_eq!(
        outlined_at(&mut f, RectUnits::Pixels),
        (80., 160., 32., 16.)
    );
}

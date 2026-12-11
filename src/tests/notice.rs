use client::ClientId;
use niri_config::binds::{Action, NoticeRequest};
use niri_config::Config;
use niri_ipc::NoticePriority;

use wayland_client::protocol::wl_surface::WlSurface;

use super::*;

fn add_window(f: &mut Fixture, id: ClientId, app_id: &str) -> (u64, WlSurface) {
    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.set_app_id(app_id);
    window.commit();
    f.roundtrip(id);

    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.set_size(100, 100);
    window.ack_last_and_commit();
    f.double_roundtrip(id);
    (f.niri().layout.focus().unwrap().id().get(), surface)
}

/// Two windows, `alpha` then `beta`; `beta` has focus. Sounds are off.
fn set_up(extra: &str) -> (Fixture, ClientId, (u64, WlSurface), u64) {
    let config = format!("notice {{\n    no-sound\n    {extra}\n}}");
    let mut f = Fixture::with_config(Config::parse_mem(&config).unwrap());
    f.add_output(1, (1920, 1080));
    let id = f.add_client();
    let alpha = add_window(&mut f, id, "alpha");
    let (beta, _) = add_window(&mut f, id, "beta");
    (f, id, alpha, beta)
}

fn add(f: &mut Fixture, app: &str, priority: NoticePriority, window_id: Option<u64>) {
    let req = NoticeRequest {
        app: app.to_owned(),
        label: format!("{app} wants you"),
        priority,
        key: app.to_owned(),
        window_id,
        app_id: None,
        icon: None,
        silent: false,
    };
    f.niri_state()
        .do_action(Action::NoticeAdd(Box::new(req)), false);
    f.dispatch();
}

fn apps(f: &mut Fixture) -> Vec<String> {
    f.niri()
        .notices
        .items()
        .iter()
        .map(|i| i.app.clone())
        .collect()
}

#[test]
fn jump_focuses_the_badges_window_and_removes_it() {
    let (mut f, _, (alpha, _), beta) = set_up("");
    add(&mut f, "build", NoticePriority::Normal, Some(alpha));
    add(&mut f, "sudo", NoticePriority::Urgent, Some(alpha));
    assert_eq!(apps(&mut f), ["sudo", "build"]);
    assert_eq!(f.niri().layout.focus().unwrap().id().get(), beta);

    f.niri_state().do_action(Action::NoticeJump(1), false);
    f.dispatch();
    assert_eq!(f.niri().layout.focus().unwrap().id().get(), alpha);
    assert_eq!(apps(&mut f), ["build"]);
}

#[test]
fn jump_by_app_id_goes_to_that_apps_window() {
    let (mut f, _, (alpha, _), _) = set_up("");
    let req = NoticeRequest {
        app: "chat".to_owned(),
        label: String::new(),
        priority: NoticePriority::Normal,
        key: "chat".to_owned(),
        window_id: None,
        app_id: Some("alpha".to_owned()),
        icon: None,
        silent: true,
    };
    f.niri_state()
        .do_action(Action::NoticeAdd(Box::new(req)), false);
    f.niri_state().do_action(Action::NoticeJump(1), false);
    f.dispatch();
    assert_eq!(f.niri().layout.focus().unwrap().id().get(), alpha);
}

#[test]
fn looking_at_the_window_clears_normal_badges_but_not_urgent() {
    let (mut f, _, _, beta) = set_up("dwell-ms 0");
    add(&mut f, "sudo", NoticePriority::Urgent, Some(beta));
    add(&mut f, "build", NoticePriority::Normal, Some(beta));
    // beta has focus, and with no dwell the normal one goes at the next refresh.
    f.niri_state().refresh_and_flush_clients();
    assert_eq!(apps(&mut f), ["sudo"]);
}

#[test]
fn closing_the_window_drops_its_badges() {
    let (mut f, id, (alpha, surface), _) = set_up("");
    add(&mut f, "build", NoticePriority::Normal, Some(alpha));
    add(&mut f, "other", NoticePriority::Normal, None);
    f.client(id).window(&surface).destroy_toplevel();
    f.double_roundtrip(id);
    f.dispatch();
    assert_eq!(apps(&mut f), ["other"]);
}

#[test]
fn dismiss_and_dismiss_all() {
    let (mut f, _, _, _) = set_up("");
    add(&mut f, "a", NoticePriority::Normal, None);
    add(&mut f, "b", NoticePriority::Normal, None);
    add(&mut f, "c", NoticePriority::Normal, None);
    f.niri_state().do_action(Action::NoticeDismiss, false);
    assert_eq!(apps(&mut f), ["b", "c"]);
    f.niri_state().do_action(Action::NoticeDismissAll, false);
    assert!(f.niri().notices.is_empty());
}

#[test]
fn badges_as_ipc_sees_them() {
    let (mut f, _, (alpha, _), _) = set_up("");
    add(&mut f, "build", NoticePriority::Low, Some(alpha));
    let notices = f.niri().notices.to_ipc();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].priority, NoticePriority::Low);
    assert_eq!(notices[0].window_id, Some(alpha));
    assert_eq!(notices[0].label, "build wants you");
}

#[test]
fn notice_add_works_while_locked_but_jump_does_not() {
    use crate::input::allowed_when_locked;
    let req = NoticeRequest {
        app: "sudo".to_owned(),
        label: String::new(),
        priority: NoticePriority::Urgent,
        key: "sudo".to_owned(),
        window_id: None,
        app_id: None,
        icon: None,
        silent: false,
    };
    assert!(allowed_when_locked(&Action::NoticeAdd(Box::new(req))));
    assert!(!allowed_when_locked(&Action::NoticeJump(1)));
}

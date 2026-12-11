//! The `spotlight` window rule and the `in-scratchpad` matcher.

use client::ClientId;
use niri_config::binds::Action;
use niri_config::Config;
use wayland_client::protocol::wl_surface::WlSurface;

use super::*;
use crate::layout::LayoutElement as _;
use crate::window::mapped::MappedId;

fn fixture(rules: &str) -> (Fixture, ClientId) {
    let config = Config::parse_mem(rules).unwrap();
    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));
    let id = f.add_client();
    (f, id)
}

fn add_window(f: &mut Fixture, id: ClientId, app_id: &str) -> (WlSurface, MappedId) {
    let before: Vec<_> = f.niri().layout.windows().map(|(_, m)| m.id()).collect();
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
    let new = f
        .niri()
        .layout
        .windows()
        .map(|(_, m)| m.id())
        .find(|w| !before.contains(w))
        .unwrap();
    (surface, new)
}

fn spotlight_of(f: &mut Fixture, win: MappedId) -> Option<niri_config::Spotlight> {
    let (_, mapped) = f.niri().layout.windows().find(|(_, m)| m.id() == win)?;
    mapped.rules().spotlight
}

fn wanted(f: &mut Fixture) -> Option<niri_config::Spotlight> {
    f.niri()
        .layout
        .active_workspace()
        .unwrap()
        .spotlight_wanted()
}

fn act(f: &mut Fixture, id: ClientId, action: Action) {
    f.niri_state().do_action(action, false);
    f.double_roundtrip(id);
}

#[test]
fn spotlight_rule_parses_and_merges() {
    let config = Config::parse_mem(
        r#"
        window-rule {
            match in-scratchpad=true
            match in-scratchpad="magic"
            exclude in-scratchpad=false
            spotlight {
                dim 0.55
                blur true
            }
        }
        window-rule {
            spotlight { off; }
        }
        "#,
    )
    .unwrap();
    let rules = &config.window_rules;
    use niri_config::InScratchpad;
    assert_eq!(
        rules[0].matches[0].in_scratchpad,
        Some(InScratchpad::Any(true))
    );
    assert_eq!(
        rules[0].matches[1].in_scratchpad,
        Some(InScratchpad::Named("magic".into()))
    );
    assert_eq!(
        rules[0].excludes[0].in_scratchpad,
        Some(InScratchpad::Any(false))
    );

    use niri_config::utils::MergeWith as _;
    let mut resolved = None;
    resolved.merge_with(rules[0].spotlight.as_ref().unwrap());
    assert_eq!(
        resolved,
        Some(niri_config::Spotlight {
            dim: 0.55,
            blur: true
        })
    );
    resolved.merge_with(rules[1].spotlight.as_ref().unwrap());
    assert_eq!(resolved, None);

    // Defaults.
    let config = Config::parse_mem("window-rule { spotlight; }").unwrap();
    let mut resolved = None;
    resolved.merge_with(config.window_rules[0].spotlight.as_ref().unwrap());
    assert_eq!(resolved, Some(niri_config::Spotlight::default()));

    assert!(Config::parse_mem("window-rule { match in-scratchpad=1; }").is_err());
    assert!(Config::parse_mem("window-rule { spotlight { dim 2; }; }").is_err());
}

#[test]
fn in_scratchpad_follows_membership() {
    let (mut f, id) = fixture(
        r#"
        window-rule {
            match in-scratchpad="magic"
            spotlight { dim 0.6; }
        }
        "#,
    );
    let (_, win) = add_window(&mut f, id, "term");
    assert_eq!(spotlight_of(&mut f, win), None);

    // Into the scratchpad (hidden), then shown: the rule applies.
    act(
        &mut f,
        id,
        Action::MoveWindowToScratchpad("magic".into(), None),
    );
    act(&mut f, id, Action::ToggleScratchpad("magic".into()));
    assert_eq!(spotlight_of(&mut f, win).map(|s| s.dim), Some(0.6));
    assert_eq!(wanted(&mut f).map(|s| s.dim), Some(0.6));

    // Hidden: no spotlight on the workspace.
    act(&mut f, id, Action::ToggleScratchpad("magic".into()));
    assert_eq!(wanted(&mut f), None);

    // Shown again, then floated out of the scratchpad: the rule stops applying.
    act(&mut f, id, Action::ToggleScratchpad("magic".into()));
    assert!(wanted(&mut f).is_some());
    act(&mut f, id, Action::ToggleWindowFloating);
    assert_eq!(spotlight_of(&mut f, win), None);
    assert_eq!(wanted(&mut f), None);
}

#[test]
fn only_floating_windows_spotlight_and_the_strongest_wins() {
    let (mut f, id) = fixture(
        r#"
        window-rule {
            match app-id="^light$"
            spotlight { dim 0.3; }
        }
        window-rule {
            match app-id="^dark$"
            spotlight { dim 0.7; blur true; }
        }
        "#,
    );

    // Tiled: nothing behind it to spotlight.
    let (_, light) = add_window(&mut f, id, "light");
    assert!(spotlight_of(&mut f, light).is_some());
    assert_eq!(wanted(&mut f), None);

    act(&mut f, id, Action::ToggleWindowFloating);
    assert_eq!(wanted(&mut f).map(|s| s.dim), Some(0.3));

    // A second floating window with a stronger spotlight: one spotlight at the higher dim.
    add_window(&mut f, id, "dark");
    act(&mut f, id, Action::ToggleWindowFloating);
    assert_eq!(
        wanted(&mut f),
        Some(niri_config::Spotlight {
            dim: 0.7,
            blur: true
        })
    );

    // The level fades to it.
    f.niri_complete_animations();
    let output = f.niri_output(1);
    f.niri().layout.update_render_elements(Some(&output));
    f.niri_complete_animations();
    let level = f
        .niri()
        .layout
        .active_workspace()
        .unwrap()
        .spotlight_level();
    assert_eq!(level, 0.7);
}

/// The display render's top-left pixel, where only the workspace background shows.
fn corner_pixel(f: &mut Fixture) -> [u8; 4] {
    use smithay::backend::allocator::Fourcc;
    use smithay::utils::{Scale, Transform};

    use crate::render_helpers::{render_to_vec, RenderCtx, RenderTarget};

    let output = f.niri_output(1);
    let state = f.niri_state();
    let niri = &mut state.niri;
    niri.layout.update_render_elements(Some(&output));
    let niri = &state.niri;
    let size = output.current_mode().unwrap().size;
    state
        .backend
        .headless()
        .with_primary_renderer(|renderer| {
            let ctx = RenderCtx {
                renderer,
                target: RenderTarget::Output,
                xray: None,
                display_aids: true,
            };
            let elements = niri.render_for_display_to_vec(ctx, &output, false);
            let px = render_to_vec(
                renderer,
                size,
                Scale::from(1.),
                Transform::Normal,
                Fourcc::Abgr8888,
                elements.iter().rev(),
            )
            .unwrap();
            [px[0], px[1], px[2], px[3]]
        })
        .unwrap()
}

#[test]
fn spotlight_darkens_what_is_behind() {
    let (mut f, id) = fixture(
        r#"
        hotkey-overlay { skip-at-startup; }
        window-rule {
            match app-id="^prompt$"
            open-floating true
            spotlight { dim 0.5; blur true; }
        }
        "#,
    );
    f.niri_state().backend.headless().add_renderer().unwrap();

    let before = corner_pixel(&mut f);
    add_window(&mut f, id, "prompt");
    f.niri_complete_animations();
    corner_pixel(&mut f);
    f.niri_complete_animations();
    let after = corner_pixel(&mut f);

    // Half as bright, give or take rounding (and the blur of a flat colour changes nothing).
    for i in 0..3 {
        let want = f32::from(before[i]) * 0.5;
        assert!(
            (f32::from(after[i]) - want).abs() <= 2.,
            "{before:?} -> {after:?}"
        );
    }
}

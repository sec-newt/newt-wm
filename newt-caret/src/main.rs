//! newt-caret: keeps the text caret in view while newt-wm is zoomed in.
//!
//! Apps report caret moves on the accessibility bus (AT-SPI), the same way they do for Orca.
//! For each move in the focused window, newt-caret asks the app where the caret is and sends
//! newt-wm a `zoom-follow-rect` action. newt-wm pans only when zoomed in and only as far as
//! needed, so this costs nothing when zoom is off.

use std::collections::HashMap;

use anyhow::Context as _;
use atspi::events::object::{StateChangedEvent, TextCaretMovedEvent};
use atspi::events::{Event, ObjectEvents};
use atspi::proxy::accessible::AccessibleProxy;
use atspi::proxy::component::ComponentProxy;
use atspi::proxy::text::TextProxy;
use atspi::{AccessibilityConnection, CoordType, ObjectRef, State};
use futures_lite::StreamExt as _;
use niri_ipc::socket::Socket;
use niri_ipc::{Action, Request, Response};
use zbus::fdo::DBusProxy;
use zbus::names::BusName;
use zbus::proxy::CacheProperties;

/// A caret rectangle relative to the app's window surface: x, y, width, height.
type Rect = (i32, i32, i32, i32);

fn main() -> anyhow::Result<()> {
    if std::env::args()
        .nth(1)
        .is_some_and(|a| a == "-h" || a == "--help")
    {
        println!("newt-caret: keeps the text caret in view while newt-wm is zoomed in.");
        println!("Run it at startup, e.g. `spawn-at-startup \"newt-caret\"`. No options.");
        println!("Set NEWT_CARET_DEBUG=1 to print each caret position it sends.");
        return Ok(());
    }
    futures_lite::future::block_on(run())
}

async fn run() -> anyhow::Result<()> {
    // Some toolkits (Qt, Chromium) only talk AT-SPI once something asks for it.
    if let Err(err) = atspi::connection::set_session_accessibility(true).await {
        eprintln!("newt-caret: can't turn on accessibility for apps: {err}");
    }
    let a11y = AccessibilityConnection::new()
        .await
        .context("can't reach the accessibility bus (is at-spi2-core installed?)")?;
    // At login the accessibility registry may not be up yet; give it a little while.
    let mut tries = 0;
    loop {
        let registered = async {
            a11y.register_event::<TextCaretMovedEvent>().await?;
            a11y.register_event::<StateChangedEvent>().await
        };
        match registered.await {
            Ok(()) => break,
            Err(err) if tries < 30 => {
                tries += 1;
                if tries == 1 {
                    eprintln!("newt-caret: waiting for the accessibility registry: {err}");
                }
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
            Err(err) => return Err(err).context("can't listen for caret moves"),
        }
    }

    let mut pids = HashMap::new();
    let mut events = std::pin::pin!(a11y.event_stream());
    while let Some(event) = events.next().await {
        let (item, offset) = match event {
            Ok(Event::Object(ObjectEvents::TextCaretMoved(e))) => (e.item, Some(e.position)),
            // A text field gaining focus: show where its caret already is.
            Ok(Event::Object(ObjectEvents::StateChanged(e)))
                if e.state == State::Focused && e.enabled =>
            {
                (e.item, None)
            }
            _ => continue,
        };
        if let Err(err) = follow(&a11y, &mut pids, &item, offset).await {
            // Apps come and go mid-call; one failed lookup is not worth stopping for.
            eprintln!("newt-caret: {err:#}");
        }
    }
    Ok(())
}

async fn follow(
    a11y: &AccessibilityConnection,
    pids: &mut HashMap<String, Option<u32>>,
    item: &ObjectRef,
    offset: Option<i32>,
) -> anyhow::Result<()> {
    let conn = a11y.connection();
    let Some((id, focused_pid)) = focused_window()? else {
        return Ok(());
    };
    let name = item.name.to_string();
    let pid = match pids.get(&name) {
        Some(pid) => *pid,
        None => {
            let dbus = DBusProxy::new(conn).await?;
            let bus_name = BusName::try_from(name.as_str())?;
            let pid = dbus.get_connection_unix_process_id(bus_name).await.ok();
            pids.insert(name.clone(), pid);
            pid
        }
    };
    if !is_focused_app(pid, focused_pid) {
        return Ok(());
    }

    // Several views of one buffer all report caret moves; only the focused one matters.
    let accessible = AccessibleProxy::builder(conn)
        .destination(item.name.clone())?
        .path(item.path.clone())?
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    if !accessible.get_state().await?.contains(State::Focused) {
        return Ok(());
    }

    let text = TextProxy::builder(conn)
        .destination(item.name.clone())?
        .path(item.path.clone())?
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    let offset = match offset {
        Some(offset) => offset,
        None => match text.caret_offset().await {
            Ok(offset) if offset >= 0 => offset,
            // Focused, but not a text field.
            _ => return Ok(()),
        },
    };
    let at = text
        .get_character_extents(offset, CoordType::Window)
        .await
        .ok();
    let before = if offset > 0 {
        text.get_character_extents(offset - 1, CoordType::Window)
            .await
            .ok()
    } else {
        None
    };
    let Some(caret) = caret_rect(at, before) else {
        return Ok(());
    };
    // Character extents ignore scrolling inside the widget, so keep them within its visible box.
    let component = ComponentProxy::builder(conn)
        .destination(item.name.clone())?
        .path(item.path.clone())?
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    let widget = component.get_extents(CoordType::Window).await.ok();
    let (x, y, width, height) = clamp_into(caret, widget);

    let action = Action::ZoomFollowRect {
        id: Some(id),
        x,
        y,
        width,
        height,
    };
    if std::env::var_os("NEWT_CARET_DEBUG").is_some() {
        eprintln!("newt-caret: window {id}: caret at {x},{y} size {width}x{height}");
    }
    let mut socket = Socket::connect().context("can't reach newt-wm (is NIRI_SOCKET set?)")?;
    socket.send(Request::Action(action))?.ok();
    Ok(())
}

/// The focused window's id and pid, if any.
fn focused_window() -> anyhow::Result<Option<(u64, Option<i32>)>> {
    let mut socket = Socket::connect().context("can't reach newt-wm (is NIRI_SOCKET set?)")?;
    match socket.send(Request::FocusedWindow)? {
        Ok(Response::FocusedWindow(window)) => Ok(window.map(|w| (w.id, w.pid))),
        Ok(other) => anyhow::bail!("unexpected reply from newt-wm: {other:?}"),
        Err(err) => anyhow::bail!("newt-wm refused: {err}"),
    }
}

/// Whether a caret event from the app with `app_pid` belongs to the focused window.
///
/// Apps whose pid can't be learned are trusted only if the window's pid is unknown too.
fn is_focused_app(app_pid: Option<u32>, focused_pid: Option<i32>) -> bool {
    match (app_pid, focused_pid) {
        (Some(app), Some(window)) => i64::from(app) == i64::from(window),
        (None, None) => true,
        _ => false,
    }
}

/// Where the caret is, from the extents of the character after it (`at`) and before it.
///
/// At the end of a line or of the text there is no character after the caret, and toolkits
/// report an empty or zero rectangle; then the caret sits just right of the one before.
fn caret_rect(at: Option<Rect>, before: Option<Rect>) -> Option<Rect> {
    let usable = |r: &Rect| r.3 > 0 && (r.0, r.1, r.2, r.3) != (0, 0, 0, 0);
    if let Some((x, y, _, h)) = at.filter(usable) {
        return Some((x, y, 1, h));
    }
    let (x, y, w, h) = before.filter(usable)?;
    Some((x + w.max(0), y, 1, h))
}

/// Moves `caret` inside `widget`, when the widget's box is known and not empty.
fn clamp_into(caret: Rect, widget: Option<Rect>) -> Rect {
    let Some((wx, wy, ww, wh)) = widget.filter(|w| w.2 > 0 && w.3 > 0) else {
        return caret;
    };
    let (x, y, w, h) = caret;
    let h = h.min(wh);
    let x = x.clamp(wx, wx + ww - w.min(ww));
    let y = y.clamp(wy, wy + wh - h);
    (x, y, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caret_sits_at_the_start_of_the_next_character() {
        assert_eq!(
            caret_rect(Some((40, 10, 8, 18)), Some((32, 10, 8, 18))),
            Some((40, 10, 1, 18))
        );
    }

    #[test]
    fn at_the_end_the_caret_follows_the_last_character() {
        assert_eq!(
            caret_rect(Some((0, 0, 0, 0)), Some((32, 10, 8, 18))),
            Some((40, 10, 1, 18))
        );
        assert_eq!(
            caret_rect(None, Some((32, 10, 8, 18))),
            Some((40, 10, 1, 18))
        );
    }

    #[test]
    fn empty_text_has_no_caret_rect() {
        assert_eq!(caret_rect(Some((0, 0, 0, 0)), None), None);
        assert_eq!(caret_rect(None, None), None);
    }

    #[test]
    fn a_caret_scrolled_out_of_its_widget_is_kept_at_the_edge() {
        let widget = Some((10, 300, 400, 200));
        // Inside: unchanged.
        assert_eq!(clamp_into((50, 350, 1, 19), widget), (50, 350, 1, 19));
        // Far below the visible part of a scrolled text view.
        assert_eq!(clamp_into((50, 2156, 1, 19), widget), (50, 481, 1, 19));
        assert_eq!(clamp_into((5, 100, 1, 19), widget), (10, 300, 1, 19));
        // Unknown or empty widget boxes leave the caret alone.
        assert_eq!(clamp_into((50, 2156, 1, 19), None), (50, 2156, 1, 19));
        assert_eq!(
            clamp_into((50, 2156, 1, 19), Some((0, 0, 0, 0))),
            (50, 2156, 1, 19)
        );
    }

    #[test]
    fn only_the_focused_app_moves_the_view() {
        assert!(is_focused_app(Some(42), Some(42)));
        assert!(!is_focused_app(Some(42), Some(7)));
        assert!(!is_focused_app(Some(42), None));
        assert!(!is_focused_app(None, Some(42)));
        assert!(is_focused_app(None, None));
    }
}

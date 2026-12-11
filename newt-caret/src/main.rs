//! newt-caret: tells newt-wm where the focused control and the text caret are.
//!
//! Apps report focus changes and caret moves on the accessibility bus (AT-SPI), the same way
//! they do for Orca. For the focused window, newt-caret asks the app where things are and sends
//! newt-wm:
//! - `focus-highlight` with the focused control's box (a button, field, menu item), which newt-wm
//!   outlines and, when zoomed in, pans to;
//! - `zoom-follow-rect` with the caret, so typing stays in view while zoomed in.
//!
//! newt-wm pans only when zoomed in and only as far as needed.

use std::collections::HashMap;

use anyhow::Context as _;
use atspi::events::object::{StateChangedEvent, TextCaretMovedEvent};
use atspi::events::{Event, ObjectEvents};
use atspi::proxy::accessible::AccessibleProxy;
use atspi::proxy::component::ComponentProxy;
use atspi::proxy::text::TextProxy;
use atspi::{AccessibilityConnection, CoordType, ObjectRef, Role, State};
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
        println!("newt-caret: highlights the focused control and keeps the caret in view.");
        println!("Run it at startup, e.g. `spawn-at-startup \"newt-caret\"`. No options.");
        println!("Set NEWT_CARET_DEBUG=1 to print each position it sends.");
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
    let Some(FocusedWindow {
        id,
        pid: focused_pid,
        size: window_size,
    }) = focused_window()?
    else {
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

    let component = ComponentProxy::builder(conn)
        .destination(item.name.clone())?
        .path(item.path.clone())?
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    let widget = component.get_extents(CoordType::Window).await.ok();

    let text = TextProxy::builder(conn)
        .destination(item.name.clone())?
        .path(item.path.clone())?
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    // Focus moved here: outline the control. A text field's caret is followed below instead.
    let caret_offset = match offset {
        Some(offset) => Some(offset),
        None => text.caret_offset().await.ok().filter(|&offset| offset >= 0),
    };
    if offset.is_none() {
        let parent = parent_of(conn, &accessible).await;
        // Menu titles in a menu bar have the role `Menu` too, but their parent is the `MenuBar`.
        let in_popup_menu = parent.is_some_and(|(role, _)| role == Role::Menu);
        // A row in a GTK list or tree: GTK places the cell's box to the right of its text (it
        // adds the expander column again), so outline the whole row across the list instead.
        let widget = match parent {
            Some((Role::TreeTable, table)) => widget.map(|cell| row_across(cell, table)),
            _ => widget,
        };
        if in_popup_menu {
            // Menu items are laid out in their own popup surface, so their window coordinates
            // don't place them on the window; drop the old outline rather than leave it over
            // the menu.
            debug(format_args!("window {id}: focus is in a popup menu"));
            send(Action::FocusHighlightClear {})?;
        } else if let Some((x, y, width, height)) =
            widget.filter(|w| worth_highlighting(*w, window_size))
        {
            debug(format_args!(
                "window {id}: focused control at {x},{y} size {width}x{height}"
            ));
            send(Action::FocusHighlight {
                id: Some(id),
                x,
                y,
                width,
                height,
                no_follow: caret_offset.is_some(),
            })?;
        } else {
            // Nothing worth outlining (say, a view covering the whole window): don't leave the
            // previous control's outline behind.
            debug(format_args!("window {id}: focused widget not outlined"));
            send(Action::FocusHighlightClear {})?;
        }
    }
    let Some(offset) = caret_offset else {
        // Focused, but not a text field.
        return Ok(());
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
    let (x, y, width, height) = clamp_into(caret, widget);

    let action = Action::ZoomFollowRect {
        id: Some(id),
        x,
        y,
        width,
        height,
    };
    debug(format_args!(
        "window {id}: caret at {x},{y} size {width}x{height}"
    ));
    send(action)
}

/// The role of `item`'s parent, and the parent's box in window coordinates if it has one.
async fn parent_of(
    conn: &zbus::Connection,
    item: &AccessibleProxy<'_>,
) -> Option<(Role, Option<Rect>)> {
    let parent = item.parent().await.ok()?;
    let accessible = AccessibleProxy::builder(conn)
        .destination(parent.name.clone())
        .ok()?
        .path(parent.path.clone())
        .ok()?
        .cache_properties(CacheProperties::No)
        .build()
        .await
        .ok()?;
    let role = accessible.get_role().await.ok()?;
    let extents = match ComponentProxy::builder(conn)
        .destination(parent.name.clone())
        .ok()?
        .path(parent.path.clone())
        .ok()?
        .cache_properties(CacheProperties::No)
        .build()
        .await
    {
        Ok(component) => component.get_extents(CoordType::Window).await.ok(),
        Err(_) => None,
    };
    Some((role, extents))
}

/// A list row: the cell's top and height, across the list's full width.
fn row_across(cell: Rect, table: Option<Rect>) -> Rect {
    match table.filter(|t| t.2 > 0 && t.3 > 0) {
        Some((tx, _, tw, _)) => (tx, cell.1, tw, cell.3),
        None => cell,
    }
}

fn debug(message: std::fmt::Arguments) {
    if std::env::var_os("NEWT_CARET_DEBUG").is_some() {
        eprintln!("newt-caret: {message}");
    }
}

fn send(action: Action) -> anyhow::Result<()> {
    let mut socket = Socket::connect().context("can't reach newt-wm (is NIRI_SOCKET set?)")?;
    socket.send(Request::Action(action))?.ok();
    Ok(())
}

struct FocusedWindow {
    id: u64,
    pid: Option<i32>,
    /// The window's own size, as newt-wm lays it out.
    size: (i32, i32),
}

/// The focused window, if any.
fn focused_window() -> anyhow::Result<Option<FocusedWindow>> {
    let mut socket = Socket::connect().context("can't reach newt-wm (is NIRI_SOCKET set?)")?;
    match socket.send(Request::FocusedWindow)? {
        Ok(Response::FocusedWindow(window)) => Ok(window.map(|w| FocusedWindow {
            id: w.id,
            pid: w.pid,
            size: w.layout.window_size,
        })),
        Ok(other) => anyhow::bail!("unexpected reply from newt-wm: {other:?}"),
        Err(err) => anyhow::bail!("newt-wm refused: {err}"),
    }
}

/// Whether a focused control's box is worth outlining: not empty, and not (nearly) the whole
/// window, which is what some apps report when the window itself or its main view has focus.
fn worth_highlighting(widget: Rect, window: (i32, i32)) -> bool {
    let (_, _, w, h) = widget;
    if w <= 0 || h <= 0 {
        return false;
    }
    let (ww, wh) = window;
    if ww <= 0 || wh <= 0 {
        return true;
    }
    // 90% of the window in both directions.
    !(w * 10 >= ww * 9 && h * 10 >= wh * 9)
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
    fn list_rows_span_the_list() {
        // gtk3-demo's sidebar: the cell's box starts 20 px right of its text.
        assert_eq!(
            row_across((67, 97, 194, 23), Some((27, 71, 236, 919))),
            (27, 97, 236, 23)
        );
        assert_eq!(row_across((67, 97, 194, 23), None), (67, 97, 194, 23));
        assert_eq!(
            row_across((67, 97, 194, 23), Some((0, 0, 0, 0))),
            (67, 97, 194, 23)
        );
    }

    #[test]
    fn whole_window_and_empty_boxes_are_not_outlined() {
        let window = (800, 600);
        assert!(worth_highlighting((20, 30, 120, 32), window));
        // A big text view is still a control.
        assert!(worth_highlighting((0, 40, 800, 500), window));
        assert!(!worth_highlighting((0, 0, 800, 600), window));
        assert!(!worth_highlighting((-5, -5, 790, 560), window));
        assert!(!worth_highlighting((20, 30, 0, 32), window));
        // Unknown window size: outline it.
        assert!(worth_highlighting((0, 0, 800, 600), (0, 0)));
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

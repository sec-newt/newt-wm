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
//!
//! Toolkits don't agree on units. GTK counts in logical pixels. Qt and Chromium apply their own
//! text scaling (`QT_FONT_DPI`, GNOME's text size) to what they draw but not to what they report,
//! and Chromium counts web content in physical pixels instead. newt-caret says which it is, and
//! newt-wm, which knows the window's real size and the output's scale, converts.

use std::collections::HashMap;

use anyhow::Context as _;
use atspi::events::object::{StateChangedEvent, TextCaretMovedEvent};
use atspi::events::{Event, ObjectEvents};
use atspi::proxy::accessible::AccessibleProxy;
use atspi::proxy::application::ApplicationProxy;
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

    // Apps often lay a window out again just after focusing a control in it: a dialog grows to
    // the size newt-wm gives it, or its text arrives late. The control moves, so look again when
    // newt-wm resizes the window and a few times shortly after each focus change.
    let (resized_tx, resized_rx) = async_channel::unbounded();
    std::thread::spawn(move || watch_window_sizes(resized_tx));

    let mut apps = HashMap::new();
    let mut outlined = Outlined::default();
    let mut place = None;
    let mut rechecks = Rechecks::default();
    let mut events = std::pin::pin!(a11y.event_stream());
    loop {
        let wake = futures_lite::future::or(
            async { Wake::A11y(events.next().await) },
            futures_lite::future::or(
                async {
                    match resized_rx.recv().await {
                        Ok(id) => Wake::Resized(id),
                        // The watcher only stops if it can't run at all; carry on without it.
                        Err(_) => futures_lite::future::pending().await,
                    }
                },
                async {
                    match rechecks.next_at() {
                        Some(at) => {
                            async_io::Timer::at(at).await;
                            Wake::Recheck
                        }
                        None => futures_lite::future::pending().await,
                    }
                },
            ),
        )
        .await;
        let (item, offset, recheck) = match wake {
            Wake::A11y(None) => break,
            Wake::A11y(Some(event)) => match event {
                Ok(Event::Object(ObjectEvents::TextCaretMoved(e))) => {
                    (e.item, Some(e.position), false)
                }
                // A text field gaining focus: show where its caret already is.
                Ok(Event::Object(ObjectEvents::StateChanged(e)))
                    if e.state == State::Focused && e.enabled =>
                {
                    rechecks.start(std::time::Instant::now());
                    (e.item, None, false)
                }
                _ => continue,
            },
            Wake::Resized(id) => {
                if outlined.window != Some(id) {
                    continue;
                }
                let Some(item) = outlined.item.clone() else {
                    continue;
                };
                debug(format_args!("window {id}: resized, looking again"));
                (item, None, true)
            }
            Wake::Recheck => {
                rechecks.done_one();
                let Some(item) = outlined.item.clone() else {
                    continue;
                };
                (item, None, true)
            }
        };
        let seen = (&mut apps, &mut outlined, &mut place);
        if let Err(err) = follow(&a11y, seen, &item, offset, recheck).await {
            // Apps come and go mid-call; one failed lookup is not worth stopping for.
            eprintln!("newt-caret: {err:#}");
        }
    }
    Ok(())
}

enum Wake {
    A11y(Option<atspi::Result<Event>>),
    Resized(u64),
    Recheck,
}

/// The control newt-caret last outlined, so it can look at it again.
#[derive(Default)]
struct Outlined {
    item: Option<ObjectRef>,
    window: Option<u64>,
    /// What was last sent for it: the box, or `None` after clearing, its units, and the window's
    /// size. A dialog that grows can leave the box's numbers alone and still change what they
    /// mean, and newt-wm and the app don't learn the new size at the same moment.
    sent: Option<(Option<Rect>, Units, (i32, i32))>,
}

/// After a focus change, how long until each extra look at the control.
const RECHECK_AFTER_MS: [u64; 3] = [250, 1000, 2500];

/// When to look at the focused control again after a focus change.
#[derive(Default)]
struct Rechecks {
    focused_at: Option<std::time::Instant>,
    done: usize,
}

impl Rechecks {
    fn start(&mut self, now: std::time::Instant) {
        self.focused_at = Some(now);
        self.done = 0;
    }

    fn next_at(&self) -> Option<std::time::Instant> {
        let ms = RECHECK_AFTER_MS.get(self.done)?;
        Some(self.focused_at? + std::time::Duration::from_millis(*ms))
    }

    fn done_one(&mut self) {
        self.done += 1;
    }
}

/// Sends the id of each window whose size newt-wm changes, for as long as newt-wm runs.
fn watch_window_sizes(resized: async_channel::Sender<u64>) {
    let mut sizes = SizeWatch::default();
    loop {
        let stream =
            Socket::connect().and_then(|mut socket| match socket.send(Request::EventStream)? {
                Ok(_) => Ok(socket.read_events()),
                Err(err) => Err(std::io::Error::other(err)),
            });
        if let Ok(mut read_event) = stream {
            while let Ok(event) = read_event() {
                for id in sizes.resized(&event) {
                    if resized.send_blocking(id).is_err() {
                        return;
                    }
                }
            }
        }
        // newt-wm restarting, or not up yet: try again shortly.
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
}

/// Window sizes as newt-wm last reported them, to tell real resizes from moves and scrolling.
#[derive(Default)]
struct SizeWatch {
    sizes: HashMap<u64, (i32, i32)>,
}

impl SizeWatch {
    /// The windows whose size this event changes.
    fn resized(&mut self, event: &niri_ipc::Event) -> Vec<u64> {
        let mut changed = Vec::new();
        let mut note = |id: u64, size: (i32, i32)| {
            if self.sizes.insert(id, size).is_some_and(|old| old != size) {
                changed.push(id);
            }
        };
        match event {
            niri_ipc::Event::WindowsChanged { windows } => {
                self.sizes.clear();
                for w in windows {
                    self.sizes.insert(w.id, w.layout.window_size);
                }
            }
            niri_ipc::Event::WindowOpenedOrChanged { window } => {
                note(window.id, window.layout.window_size);
            }
            niri_ipc::Event::WindowLayoutsChanged { changes } => {
                for (id, layout) in changes {
                    note(*id, layout.window_size);
                }
            }
            niri_ipc::Event::WindowClosed { id } => {
                self.sizes.remove(id);
            }
            _ => (),
        }
        changed
    }
}

async fn follow(
    a11y: &AccessibilityConnection,
    (apps, outlined, place): (&mut HashMap<String, App>, &mut Outlined, &mut Option<Place>),
    item: &ObjectRef,
    offset: Option<i32>,
    recheck: bool,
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
    let app = match apps.get(&name) {
        Some(app) => *app,
        None => {
            let app = App::look_up(conn, &name).await?;
            apps.insert(name.clone(), app);
            app
        }
    };
    let App {
        pid,
        from_geometry,
        toolkit,
    } = app;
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

    let widget = extents_of(conn, item, CoordType::Window).await;

    // Which units the app's numbers are in, and what it takes for the size of the whole view.
    if toolkit == Toolkit::Logical {
        *place = None;
    } else if place
        .as_ref()
        .is_none_or(|place| place.item != *item || place.on != id)
    {
        *place = None;
        match Place::look_up(conn, item, id).await {
            Ok(found) => *place = Some(found),
            Err(err) => {
                // Without its units the control can't be placed. Remember it, so the rechecks
                // try this control again rather than the one before it.
                if offset.is_none() {
                    *outlined = Outlined {
                        item: Some(item.clone()),
                        window: Some(id),
                        sent: None,
                    };
                }
                return Err(err);
            }
        }
    }
    let units = match place {
        Some(place) => place.units(conn, toolkit).await,
        None => Units::default(),
    };
    let view_size = units.view.unwrap_or(window_size);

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
        let outline = if in_popup_menu {
            None
        } else {
            widget.filter(|w| worth_highlighting(*w, view_size))
        };
        // Looking again found the control where it was: nothing to tell newt-wm about the
        // outline, but the caret is still followed below.
        let unchanged = recheck
            && outlined.window == Some(id)
            && outlined.sent == Some((outline, units, window_size));
        outlined.item = Some(item.clone());
        outlined.window = Some(id);
        if !unchanged {
            // Recorded only once sent, so a failed send is retried on the next look.
            outlined.sent = None;
            if in_popup_menu {
                // Menu items are laid out in their own popup surface, so their window
                // coordinates don't place them on the window; drop the old outline rather than
                // leave it over the menu.
                debug(format_args!("window {id}: focus is in a popup menu"));
                send(Action::FocusHighlightClear { id: Some(id) })?;
            } else if let Some((x, y, width, height)) = outline {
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
                    from_geometry,
                    pixels: units.pixels,
                    app_width: units.app.map(|(w, _)| w),
                    app_height: units.app.map(|(_, h)| h),
                    refresh: recheck,
                })?;
            } else {
                // Nothing worth outlining (say, a view covering the whole window): don't leave
                // the previous control's outline behind.
                debug(format_args!("window {id}: focused widget not outlined"));
                send(Action::FocusHighlightClear { id: Some(id) })?;
            }
            outlined.sent = Some((outline, units, window_size));
        }
    }
    let Some(offset) = caret_offset else {
        // Focused, but not a text field.
        return Ok(());
    };
    // Chromium leaves the page's position out of a character's window coordinates, but not out of
    // its screen coordinates. Measure from the control, which it places correctly in both.
    let (coords, shift) = if toolkit == Toolkit::Chromium {
        let on_screen = extents_of(conn, item, CoordType::Screen).await;
        let (Some(window), Some(screen)) = (widget, on_screen) else {
            return Ok(());
        };
        (
            CoordType::Screen,
            (window.0 - screen.0, window.1 - screen.1),
        )
    } else {
        (CoordType::Window, (0, 0))
    };
    let at = text.get_character_extents(offset, coords).await.ok();
    let before = if offset > 0 {
        text.get_character_extents(offset - 1, coords).await.ok()
    } else {
        None
    };
    let Some((x, y, width, height)) = caret_rect(at, before) else {
        return Ok(());
    };
    let caret = (x + shift.0, y + shift.1, width, height);
    // Character extents ignore scrolling inside the widget, so keep them within its visible box.
    let (x, y, width, height) = clamp_into(caret, widget);

    let action = Action::ZoomFollowRect {
        id: Some(id),
        x,
        y,
        width,
        height,
        from_geometry,
        pixels: units.pixels,
        app_width: units.app.map(|(w, _)| w),
        app_height: units.app.map(|(_, h)| h),
    };
    debug(format_args!(
        "window {id}: caret at {x},{y} size {width}x{height}"
    ));
    send(action)
}

/// What newt-caret needs to know about an app on the accessibility bus.
#[derive(Clone, Copy)]
struct App {
    pid: Option<u32>,
    /// Whether it reports positions from its window's geometry rather than its surface.
    from_geometry: bool,
    toolkit: Toolkit,
}

/// How a toolkit counts, as far as newt-caret has to care.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Toolkit {
    /// Logical pixels, like the compositor (GTK, and anything unknown).
    Logical,
    /// Its own scaled units.
    Qt,
    /// Its own scaled units for the browser's controls, physical pixels for web content.
    Chromium,
}

impl Toolkit {
    fn from_name(name: &str) -> Self {
        if name.eq_ignore_ascii_case("qt") {
            Self::Qt
        } else if name.eq_ignore_ascii_case("chromium") {
            Self::Chromium
        } else {
            Self::Logical
        }
    }
}

/// Where a control sits in its app: what its coordinates have to be compared with.
struct Place {
    item: ObjectRef,
    /// The newt-wm window it was in. A control can move to another one, as when a browser tab is
    /// dragged out.
    on: u64,
    /// The app's object for the whole window.
    window: Option<ObjectRef>,
    /// The outermost web page the control is in, if any.
    page: Option<ObjectRef>,
}

#[derive(Default, Clone, Copy, PartialEq)]
struct Units {
    pixels: bool,
    /// The window's size in the app's units.
    app: Option<(i32, i32)>,
    /// The size of the whole window or page, in the same units as the control.
    view: Option<(i32, i32)>,
}

impl Place {
    /// Climbs from `item` to its window. Web pages nest deep, so callers keep the result.
    async fn look_up(conn: &zbus::Connection, item: &ObjectRef, on: u64) -> anyhow::Result<Self> {
        // Deeper than any sane page; only there so a broken app can't loop this forever.
        const MAX_DEPTH: usize = 200;

        let mut place = Self {
            item: item.clone(),
            on,
            window: None,
            page: None,
        };
        let mut at = item.clone();
        for _ in 0..MAX_DEPTH {
            let accessible = AccessibleProxy::builder(conn)
                .destination(at.name.clone())?
                .path(at.path.clone())?
                .cache_properties(CacheProperties::No)
                .build()
                .await?;
            match accessible.get_role().await? {
                Role::Application => break,
                Role::DocumentWeb => place.page = Some(at.clone()),
                _ => (),
            }
            let parent = accessible.parent().await?;
            place.window = Some(at);
            if parent.path.as_str() == "/org/a11y/atspi/null" {
                break;
            }
            at = parent;
        }
        Ok(place)
    }

    /// Sizes are asked for each time: windows get resized.
    async fn units(&self, conn: &zbus::Connection, toolkit: Toolkit) -> Units {
        if toolkit == Toolkit::Chromium {
            if let Some(page) = &self.page {
                return Units {
                    pixels: true,
                    app: None,
                    view: size_of(conn, page).await,
                };
            }
        }
        let size = match &self.window {
            Some(window) => size_of(conn, window).await,
            None => None,
        };
        Units {
            pixels: false,
            app: size,
            view: size,
        }
    }
}

async fn size_of(conn: &zbus::Connection, item: &ObjectRef) -> Option<(i32, i32)> {
    let (_, _, w, h) = extents_of(conn, item, CoordType::Window).await?;
    (w > 0 && h > 0).then_some((w, h))
}

async fn extents_of(conn: &zbus::Connection, item: &ObjectRef, coords: CoordType) -> Option<Rect> {
    let component = ComponentProxy::builder(conn)
        .destination(item.name.clone())
        .ok()?
        .path(item.path.clone())
        .ok()?
        .cache_properties(CacheProperties::No)
        .build()
        .await
        .ok()?;
    component.get_extents(coords).await.ok()
}

impl App {
    async fn look_up(conn: &zbus::Connection, name: &str) -> anyhow::Result<Self> {
        let dbus = DBusProxy::new(conn).await?;
        let bus_name = BusName::try_from(name)?;
        let pid = dbus.get_connection_unix_process_id(bus_name).await.ok();
        let toolkit = match ApplicationProxy::builder(conn)
            .destination(name.to_owned())?
            .path("/org/a11y/atspi/accessible/root")?
            .cache_properties(CacheProperties::No)
            .build()
            .await
        {
            Ok(app) => (
                app.toolkit_name().await.unwrap_or_default(),
                app.version().await.unwrap_or_default(),
            ),
            Err(_) => Default::default(),
        };
        let from_geometry = counts_from_geometry(&toolkit.0, &toolkit.1);
        debug(format_args!(
            "{name}: toolkit {:?} {:?}, pid {pid:?}",
            toolkit.0, toolkit.1
        ));
        Ok(Self {
            pid,
            from_geometry,
            toolkit: Toolkit::from_name(&toolkit.0),
        })
    }
}

/// Whether a toolkit reports window coordinates from the window's geometry (its visible edge)
/// instead of its surface. GTK 4 does; GTK 3, Qt and the browsers count from the surface, which
/// includes any shadow the app draws around itself.
fn counts_from_geometry(toolkit: &str, version: &str) -> bool {
    toolkit.eq_ignore_ascii_case("gtk") && version.split('.').next() == Some("4")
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
    fn toolkits_that_scale_themselves_are_known() {
        assert_eq!(Toolkit::from_name("Qt"), Toolkit::Qt);
        // Brave, Chromium and Electron apps all say this.
        assert_eq!(Toolkit::from_name("Chromium"), Toolkit::Chromium);
        assert_eq!(Toolkit::from_name("gtk"), Toolkit::Logical);
        assert_eq!(Toolkit::from_name(""), Toolkit::Logical);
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
    fn only_gtk4_counts_from_the_geometry() {
        assert!(counts_from_geometry("GTK", "4.24.2"));
        assert!(!counts_from_geometry("GTK", "3.24.52"));
        assert!(!counts_from_geometry("Qt", "6.10.1"));
        assert!(!counts_from_geometry("", ""));
    }

    #[test]
    fn rechecks_follow_a_focus_change_then_stop() {
        let mut rechecks = Rechecks::default();
        assert_eq!(rechecks.next_at(), None);
        let now = std::time::Instant::now();
        rechecks.start(now);
        for ms in RECHECK_AFTER_MS {
            assert_eq!(
                rechecks.next_at(),
                Some(now + std::time::Duration::from_millis(ms))
            );
            rechecks.done_one();
        }
        assert_eq!(rechecks.next_at(), None);
        // A new focus change starts over.
        rechecks.start(now);
        assert!(rechecks.next_at().is_some());
    }

    fn layout(size: (i32, i32), pos: (f64, f64)) -> niri_ipc::WindowLayout {
        niri_ipc::WindowLayout {
            pos_in_scrolling_layout: None,
            tile_size: (f64::from(size.0), f64::from(size.1)),
            window_size: size,
            tile_pos_in_workspace_view: Some(pos),
            window_offset_in_tile: (0., 0.),
        }
    }

    #[test]
    fn only_size_changes_count_as_resizes() {
        let mut watch = SizeWatch::default();
        let changes = |id, size, pos| niri_ipc::Event::WindowLayoutsChanged {
            changes: vec![(id, layout(size, pos))],
        };
        // First sighting: nothing to compare with.
        assert!(watch.resized(&changes(7, (500, 300), (0., 0.))).is_empty());
        // Moving or scrolling the window doesn't move controls inside it.
        assert!(watch
            .resized(&changes(7, (500, 300), (40., 90.)))
            .is_empty());
        assert_eq!(watch.resized(&changes(7, (500, 600), (40., 90.))), vec![7]);
        watch.resized(&niri_ipc::Event::WindowClosed { id: 7 });
        assert!(watch.resized(&changes(7, (800, 600), (0., 0.))).is_empty());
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

//! Newt Notice: attention badges that follow the pointer.
//!
//! Something away from where you're looking wants you: a terminal asking for a password, a reply
//! that finished, a message. A small strip of app icons is drawn just under the pointer, in the
//! same frame as the cursor, so it never trails behind it. One key jumps to the first one.
//!
//! This module is the queue and its rules, free of the compositor so it can be tested. Badges
//! come from `notice-add` (the `newt-notice` helper and scripts); drawing is in
//! `ui::notice_strip`.

use std::cmp::Reverse;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use niri_config::binds::NoticeRequest;
use niri_ipc::{Notice, NoticePriority};

/// One thing waiting for attention.
#[derive(Debug, Clone, PartialEq)]
pub struct NoticeItem {
    pub id: u64,
    pub app: String,
    pub label: String,
    pub priority: NoticePriority,
    pub key: String,
    pub window_id: Option<u64>,
    pub app_id: Option<String>,
    pub icon: Option<String>,
    created: Duration,
    expires_at: Option<Duration>,
    /// When the badge's window got focus, while it stays focused.
    focused_since: Option<Duration>,
}

impl NoticeItem {
    /// Whether this badge belongs to the given focused window.
    fn matches(&self, window_id: Option<u64>, app_id: Option<&str>) -> bool {
        match self.window_id {
            Some(id) => Some(id) == window_id,
            None => self.app_id.is_some() && self.app_id.as_deref() == app_id,
        }
    }

    pub fn to_ipc(&self) -> Notice {
        Notice {
            id: self.id,
            app: self.app.clone(),
            label: self.label.clone(),
            priority: self.priority,
            window_id: self.window_id,
            app_id: self.app_id.clone(),
        }
    }
}

/// The badges, kept in display order: urgent first, then oldest.
#[derive(Debug, Default)]
pub struct NoticeQueue {
    items: Vec<NoticeItem>,
    next_id: u64,
    focused: Option<(Option<u64>, Option<String>)>,
    /// Badges are drawn; off still collects them.
    pub hidden: bool,
    pub muted: bool,
}

/// What `add` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Added {
    pub id: u64,
    pub is_new: bool,
}

impl NoticeQueue {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a badge, or updates the one with the same key.
    ///
    /// An update keeps the badge's place, takes the more pressing priority, and keeps fields
    /// the request leaves out.
    pub fn add(&mut self, req: &NoticeRequest, now: Duration, low_expire: Duration) -> Added {
        let expires_at = (req.priority == NoticePriority::Low).then(|| now + low_expire);
        if let Some(item) = self.items.iter_mut().find(|i| i.key == req.key) {
            item.priority = item.priority.min(req.priority);
            if !req.label.is_empty() {
                item.label.clone_from(&req.label);
            }
            item.window_id = req.window_id.or(item.window_id);
            if req.app_id.is_some() {
                item.app_id.clone_from(&req.app_id);
            }
            if req.icon.is_some() {
                item.icon.clone_from(&req.icon);
            }
            item.expires_at = if item.priority == NoticePriority::Low {
                expires_at
            } else {
                None
            };
            let id = item.id;
            self.sort();
            return Added { id, is_new: false };
        }

        self.next_id += 1;
        let mut item = NoticeItem {
            id: self.next_id,
            app: req.app.clone(),
            label: req.label.clone(),
            priority: req.priority,
            key: req.key.clone(),
            window_id: req.window_id,
            app_id: req.app_id.clone(),
            icon: req.icon.clone(),
            created: now,
            expires_at,
            focused_since: None,
        };
        if let Some((window_id, app_id)) = &self.focused {
            if item.matches(*window_id, app_id.as_deref()) {
                item.focused_since = Some(now);
            }
        }
        let id = item.id;
        self.items.push(item);
        self.sort();
        Added { id, is_new: true }
    }

    fn sort(&mut self) {
        self.items.sort_by_key(|i| (i.priority, i.created, i.id));
    }

    /// The badges in display order.
    pub fn items(&self) -> &[NoticeItem] {
        &self.items
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The Nth badge, counting from 1.
    pub fn get(&self, n: usize) -> Option<&NoticeItem> {
        n.checked_sub(1).and_then(|i| self.items.get(i))
    }

    pub fn remove(&mut self, id: u64) -> Option<NoticeItem> {
        let idx = self.items.iter().position(|i| i.id == id)?;
        Some(self.items.remove(idx))
    }

    /// Removes every badge; returns whether there were any.
    pub fn clear(&mut self) -> bool {
        let had = !self.items.is_empty();
        self.items.clear();
        had
    }

    /// Drops badges for a window that closed; returns whether any went.
    pub fn window_closed(&mut self, window_id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|i| i.window_id != Some(window_id));
        self.items.len() != before
    }

    /// Notes the newly focused window, starting the dwell clock for its badges.
    pub fn window_focused(&mut self, window_id: Option<u64>, app_id: Option<&str>, now: Duration) {
        self.focused = Some((window_id, app_id.map(String::from)));
        for item in &mut self.items {
            if item.matches(window_id, app_id) {
                item.focused_since.get_or_insert(now);
            } else {
                item.focused_since = None;
            }
        }
    }

    /// Drops expired badges and normal or low ones whose window stayed focused for `dwell`.
    /// Urgent badges only go by a jump or a dismiss. Returns whether any went.
    pub fn tick(&mut self, now: Duration, dwell: Duration) -> bool {
        let before = self.items.len();
        self.items.retain(|i| {
            let expired = i.expires_at.is_some_and(|at| now >= at);
            let dwelled = i.priority != NoticePriority::Urgent
                && i.focused_since.is_some_and(|since| now >= since + dwell);
            !expired && !dwelled
        });
        self.items.len() != before
    }

    /// When `tick` next has something to do.
    pub fn next_deadline(&self, dwell: Duration) -> Option<Duration> {
        self.items
            .iter()
            .flat_map(|i| {
                let dwell_end = (i.priority != NoticePriority::Urgent)
                    .then(|| i.focused_since.map(|since| since + dwell))
                    .flatten();
                [i.expires_at, dwell_end]
            })
            .flatten()
            .min()
    }

    pub fn to_ipc(&self) -> Vec<Notice> {
        self.items.iter().map(NoticeItem::to_ipc).collect()
    }
}

/// The window a jump to `item` goes to: its own window, else the most recently focused window
/// with its app id. `windows` holds (id, app id, last focus time) of the open windows.
pub fn jump_target<'a>(
    item: &NoticeItem,
    windows: impl IntoIterator<Item = (u64, Option<&'a str>, Option<Duration>)>,
) -> Option<u64> {
    let windows: Vec<_> = windows.into_iter().collect();
    if let Some(id) = item.window_id {
        return windows.iter().any(|w| w.0 == id).then_some(id);
    }
    let app_id = item.app_id.as_deref()?;
    windows
        .iter()
        .filter(|w| w.1.is_some_and(|a| a.eq_ignore_ascii_case(app_id)))
        .max_by_key(|w| (w.2, Reverse(w.0)))
        .map(|w| w.0)
}

/// Finds a PNG icon for an app id: through its desktop file's `Icon=`, then by name in the
/// hicolor theme and `pixmaps`. SVG-only apps get `None`, and a letter is drawn instead.
pub fn find_icon(app_id: &str) -> Option<PathBuf> {
    find_icon_in(app_id, &data_dirs())
}

fn data_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        dirs.push(PathBuf::from(home));
    } else if let Some(home) = std::env::var_os("HOME") {
        dirs.push(Path::new(&home).join(".local/share"));
    }
    let system = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| String::from("/usr/local/share:/usr/share"));
    dirs.extend(
        system
            .split(':')
            .filter(|d| !d.is_empty())
            .map(PathBuf::from),
    );
    dirs
}

const ICON_SIZES: [&str; 7] = [
    "64x64", "48x48", "128x128", "96x96", "256x256", "32x32", "512x512",
];

fn find_icon_in(app_id: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let mut names = Vec::new();
    for candidate in [app_id.to_owned(), app_id.to_lowercase()] {
        let desktop = format!("applications/{candidate}.desktop");
        if let Some(icon) = dirs
            .iter()
            .find_map(|d| fs::read_to_string(d.join(&desktop)).ok())
            .and_then(|text| desktop_icon(&text))
        {
            let path = Path::new(&icon);
            if path.is_absolute() {
                if path.extension().is_some_and(|e| e == "png") && path.is_file() {
                    return Some(path.to_owned());
                }
            } else {
                names.push(icon);
            }
        }
        names.push(candidate);
    }
    names.dedup();

    for name in &names {
        for dir in dirs {
            for size in ICON_SIZES {
                let path = dir.join(format!("icons/hicolor/{size}/apps/{name}.png"));
                if path.is_file() {
                    return Some(path);
                }
            }
            let path = dir.join(format!("pixmaps/{name}.png"));
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

/// The `Icon=` value of a desktop file's main section.
fn desktop_icon(text: &str) -> Option<String> {
    let mut in_main = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_main = line == "[Desktop Entry]";
        } else if in_main {
            if let Some(value) = line.strip_prefix("Icon=") {
                let value = value.trim();
                return (!value.is_empty()).then(|| value.to_owned());
            }
        }
    }
    None
}

/// A decoded icon: premultiplied BGRA rows, as Cairo's ARGB32 wants them on little-endian.
#[derive(Debug)]
pub struct IconImage {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// Biggest icon file read, so a stray huge PNG can't stall the compositor.
const MAX_ICON_BYTES: u64 = 2 * 1024 * 1024;
const MAX_ICON_SIDE: u32 = 1024;

pub fn load_png(path: &Path) -> Option<IconImage> {
    if fs::metadata(path).ok()?.len() > MAX_ICON_BYTES {
        return None;
    }
    let mut decoder = png::Decoder::new(std::io::BufReader::new(fs::File::open(path).ok()?));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    if info.width > MAX_ICON_SIDE || info.height > MAX_ICON_SIDE {
        return None;
    }
    let mut buf = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut buf).ok()?;
    let (width, height) = (frame.width, frame.height);
    let channels = match frame.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Grayscale => 1,
        png::ColorType::Indexed => return None,
    };
    let mut data = Vec::with_capacity((width * height * 4) as usize);
    for px in buf[..frame.buffer_size()].chunks_exact(channels) {
        let (r, g, b, a) = match channels {
            4 => (px[0], px[1], px[2], px[3]),
            3 => (px[0], px[1], px[2], 255),
            2 => (px[0], px[0], px[0], px[1]),
            _ => (px[0], px[0], px[0], 255),
        };
        let pre = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
        data.extend_from_slice(&[pre(b), pre(g), pre(r), a]);
    }
    Some(IconImage {
        width,
        height,
        data,
    })
}

/// The letter drawn when an app has no PNG icon.
pub fn letter_for(item: &NoticeItem) -> char {
    let source = if item.label.is_empty() {
        &item.app
    } else {
        &item.label
    };
    source
        .chars()
        .find(|c| c.is_alphanumeric())
        .map_or('?', |c| c.to_uppercase().next().unwrap_or(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DWELL: Duration = Duration::from_secs(2);
    const LOW: Duration = Duration::from_secs(600);

    fn req(app: &str, priority: NoticePriority) -> NoticeRequest {
        NoticeRequest {
            app: app.to_owned(),
            label: String::new(),
            priority,
            key: app.to_owned(),
            window_id: None,
            app_id: None,
            icon: None,
            silent: false,
        }
    }

    fn s(secs: u64) -> Duration {
        Duration::from_secs(secs)
    }

    fn apps(q: &NoticeQueue) -> Vec<&str> {
        q.items().iter().map(|i| i.app.as_str()).collect()
    }

    #[test]
    fn urgent_first_then_oldest() {
        let mut q = NoticeQueue::new();
        q.add(&req("t3", NoticePriority::Normal), s(1), LOW);
        q.add(&req("mail", NoticePriority::Low), s(2), LOW);
        q.add(&req("discord", NoticePriority::Normal), s(3), LOW);
        q.add(&req("sudo", NoticePriority::Urgent), s(4), LOW);
        assert_eq!(apps(&q), ["sudo", "t3", "discord", "mail"]);
        assert_eq!(q.get(1).unwrap().app, "sudo");
        assert!(q.get(0).is_none() && q.get(5).is_none());
    }

    #[test]
    fn same_key_updates_instead_of_stacking() {
        let mut q = NoticeQueue::new();
        let first = q.add(&req("t3", NoticePriority::Normal), s(1), LOW);
        let mut again = req("t3", NoticePriority::Urgent);
        again.label = "needs you".to_owned();
        let second = q.add(&again, s(5), LOW);
        assert_eq!(
            second,
            Added {
                id: first.id,
                is_new: false
            }
        );
        assert_eq!(q.items().len(), 1);
        assert_eq!(q.items()[0].priority, NoticePriority::Urgent);
        assert_eq!(q.items()[0].label, "needs you");
        // Never downgraded by a later, calmer update.
        q.add(&req("t3", NoticePriority::Low), s(6), LOW);
        assert_eq!(q.items()[0].priority, NoticePriority::Urgent);
    }

    #[test]
    fn focus_dwell_clears_normal_but_not_urgent() {
        let mut q = NoticeQueue::new();
        let mut normal = req("t3", NoticePriority::Normal);
        normal.window_id = Some(1);
        let mut urgent = req("sudo", NoticePriority::Urgent);
        urgent.window_id = Some(1);
        urgent.key = "sudo".to_owned();
        q.add(&normal, s(0), LOW);
        q.add(&urgent, s(0), LOW);

        q.window_focused(Some(1), None, s(10));
        assert_eq!(q.next_deadline(DWELL), Some(s(12)));
        // Swept past it before the dwell ran out: nothing goes.
        q.window_focused(Some(2), None, s(11));
        assert!(!q.tick(s(13), DWELL));
        assert_eq!(q.items().len(), 2);

        q.window_focused(Some(1), None, s(20));
        assert!(q.tick(s(22), DWELL));
        assert_eq!(apps(&q), ["sudo"]);
        assert!(!q.tick(s(100), DWELL));
        assert_eq!(q.next_deadline(DWELL), None);
    }

    #[test]
    fn badge_added_while_its_window_is_focused_dwells_from_then() {
        let mut q = NoticeQueue::new();
        q.window_focused(None, Some("com.t3tools.t3code"), s(0));
        let mut r = req("t3", NoticePriority::Normal);
        r.app_id = Some("com.t3tools.t3code".to_owned());
        q.add(&r, s(5), LOW);
        assert!(!q.tick(s(6), DWELL));
        assert!(q.tick(s(7), DWELL));
    }

    #[test]
    fn low_badges_expire() {
        let mut q = NoticeQueue::new();
        q.add(&req("news", NoticePriority::Low), s(0), LOW);
        assert_eq!(q.next_deadline(DWELL), Some(LOW));
        assert!(!q.tick(s(599), DWELL));
        assert!(q.tick(s(600), DWELL));
        assert!(q.is_empty());
    }

    #[test]
    fn closing_a_window_drops_its_badges() {
        let mut q = NoticeQueue::new();
        let mut r = req("term", NoticePriority::Urgent);
        r.window_id = Some(7);
        q.add(&r, s(0), LOW);
        q.add(&req("t3", NoticePriority::Normal), s(0), LOW);
        assert!(!q.window_closed(8));
        assert!(q.window_closed(7));
        assert_eq!(apps(&q), ["t3"]);
    }

    #[test]
    fn jump_goes_to_the_window_or_the_most_recent_of_the_app() {
        let mut q = NoticeQueue::new();
        let mut r = req("t3", NoticePriority::Normal);
        r.app_id = Some("brave".to_owned());
        q.add(&r, s(0), LOW);
        let item = q.get(1).unwrap().clone();
        let windows = [
            (1, Some("Brave"), Some(s(5))),
            (2, Some("brave"), Some(s(9))),
            (3, Some("foot"), Some(s(20))),
        ];
        assert_eq!(jump_target(&item, windows), Some(2));
        assert_eq!(jump_target(&item, [(3, Some("foot"), None)]), None);

        let mut by_window = item.clone();
        by_window.window_id = Some(3);
        assert_eq!(jump_target(&by_window, windows), Some(3));
        // Its window closed: no target.
        assert_eq!(jump_target(&by_window, [(1, None, None)]), None);
    }

    #[test]
    fn letters_for_apps_without_icons() {
        let mut q = NoticeQueue::new();
        q.add(&req("  t3", NoticePriority::Normal), s(0), LOW);
        assert_eq!(letter_for(&q.items()[0]), 'T');
        let mut r = req("x", NoticePriority::Normal);
        r.key = "y".to_owned();
        r.label = "…discord".to_owned();
        q.add(&r, s(0), LOW);
        assert_eq!(letter_for(&q.items()[1]), 'D');
    }

    #[test]
    fn icons_found_through_desktop_files_and_hicolor() {
        let tmp = std::env::temp_dir().join(format!("newt-notice-icons-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let apps = tmp.join("applications");
        let hicolor = tmp.join("icons/hicolor/48x48/apps");
        fs::create_dir_all(&apps).unwrap();
        fs::create_dir_all(&hicolor).unwrap();
        fs::write(
            apps.join("com.example.Chat.desktop"),
            "[Desktop Entry]\nName=Chat\nIcon=example-chat\n[Desktop Action new]\nIcon=other\n",
        )
        .unwrap();
        fs::write(hicolor.join("example-chat.png"), b"png").unwrap();
        fs::write(hicolor.join("foot.png"), b"png").unwrap();
        let dirs = [tmp.clone()];

        assert_eq!(
            find_icon_in("com.example.Chat", &dirs),
            Some(hicolor.join("example-chat.png"))
        );
        assert_eq!(find_icon_in("Foot", &dirs), Some(hicolor.join("foot.png")));
        assert_eq!(find_icon_in("missing", &dirs), None);
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn png_icons_decode_premultiplied() {
        let path = std::env::temp_dir().join(format!("newt-notice-{}.png", std::process::id()));
        let pixels = [255, 0, 0, 128, 0, 255, 0, 255];
        crate::utils::write_png_rgba8(&mut fs::File::create(&path).unwrap(), 2, 1, &pixels)
            .unwrap();
        let img = load_png(&path).unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!((img.width, img.height), (2, 1));
        // Half-transparent red becomes premultiplied BGRA.
        assert_eq!(&img.data[..4], &[0, 0, 128, 128]);
        assert_eq!(&img.data[4..], &[0, 255, 0, 255]);
    }
}

/// The compositor side: actions, focus, closed windows and a timer for the next deadline, so
/// nothing wakes up while no badge is waiting.
mod glue {
    use std::time::Duration;

    use niri_config::binds::NoticeRequest;
    use niri_ipc::NoticePriority;
    use smithay::reexports::calloop::timer::{TimeoutAction, Timer};

    use crate::layout::LayoutElement as _;
    use crate::niri::{CenterCoords, State};
    use crate::utils::get_monotonic_time;

    impl State {
        fn notice_dwell(&self) -> Duration {
            Duration::from_millis(u64::from(self.niri.config.borrow().notice.dwell_ms))
        }

        /// Tells the queue which window has focus now.
        fn notice_note_focus(&mut self, now: Duration) {
            let (id, app_id) = match self.niri.layout.focus() {
                Some(mapped) => {
                    let app_id = crate::utils::with_toplevel_role(mapped.toplevel(), |role| {
                        role.app_id.clone()
                    });
                    (Some(mapped.id().get()), app_id)
                }
                None => (None, None),
            };
            self.niri.notices.window_focused(id, app_id.as_deref(), now);
        }

        pub fn notice_add(&mut self, mut req: NoticeRequest) {
            // A badge for a window shows that window's app icon.
            if let (None, Some(id)) = (&req.app_id, req.window_id) {
                req.app_id = self
                    .niri
                    .layout
                    .windows()
                    .find(|(_, m)| m.id().get() == id)
                    .and_then(|(_, m)| {
                        crate::utils::with_toplevel_role(m.toplevel(), |role| role.app_id.clone())
                    });
            }
            let now = get_monotonic_time();
            self.notice_note_focus(now);
            let (low_expire, sound) = {
                let config = self.niri.config.borrow();
                let n = &config.notice;
                let sound = if n.no_sound || n.off {
                    None
                } else if req.priority == NoticePriority::Urgent {
                    Some((n.sound_command.clone(), n.sound_urgent.clone()))
                } else {
                    Some((n.sound_command.clone(), n.sound_normal.clone()))
                };
                (Duration::from_secs(u64::from(n.low_expire_secs)), sound)
            };
            let added = self.niri.notices.add(&req, now, low_expire);

            // A blip for each new badge. While a fullscreen window has focus (a game, a video)
            // only urgent ones sound.
            let quiet = self.niri.notices.muted
                || req.silent
                || (self.notice_fullscreen() && req.priority != NoticePriority::Urgent);
            if let (true, false, Some((command, file))) = (added.is_new, quiet, sound) {
                if !command.is_empty() && !file.is_empty() {
                    crate::utils::spawning::spawn(vec![command, file], None);
                }
            }
            self.notices_changed();
        }

        /// Whether the focused window is fullscreen; the badges wait while it is.
        pub fn notice_fullscreen(&self) -> bool {
            self.niri
                .layout
                .focus()
                .is_some_and(|m| m.sizing_mode().is_fullscreen())
        }

        /// Goes to the Nth badge's window and removes the badge. A badge whose window is gone
        /// is dropped and the next one in its place is tried.
        pub fn notice_jump(&mut self, n: usize) {
            while let Some(item) = self.niri.notices.get(n).cloned() {
                self.niri.notices.remove(item.id);
                let windows: Vec<_> = self
                    .niri
                    .layout
                    .windows()
                    .map(|(_, m)| {
                        let app_id = crate::utils::with_toplevel_role(m.toplevel(), |role| {
                            role.app_id.clone()
                        });
                        (m.id().get(), app_id, m.get_focus_timestamp())
                    })
                    .collect();
                let target = super::jump_target(
                    &item,
                    windows
                        .iter()
                        .map(|(id, app, ts)| (*id, app.as_deref(), *ts)),
                );
                let window = target.and_then(|id| {
                    self.niri
                        .layout
                        .windows()
                        .find(|(_, m)| m.id().get() == id)
                        .map(|(_, m)| m.window.clone())
                });
                if let Some(window) = window {
                    self.focus_window(&window);
                    // The zoom follows the pointer, so bring the pointer along.
                    self.move_cursor_to_focused_tile(CenterCoords::Both);
                    break;
                }
            }
            self.notices_changed();
        }

        pub fn notice_dismiss(&mut self) {
            if let Some(id) = self.niri.notices.get(1).map(|i| i.id) {
                self.niri.notices.remove(id);
                self.notices_changed();
            }
        }

        pub fn notice_dismiss_all(&mut self) {
            if self.niri.notices.clear() {
                self.notices_changed();
            }
        }

        pub fn toggle_notices(&mut self) {
            self.niri.notices.hidden = !self.niri.notices.hidden;
            self.niri.queue_redraw_all();
        }

        /// Runs every event-loop iteration; free while there are no badges.
        pub fn refresh_notices(&mut self) {
            if self.niri.notices.is_empty() {
                return;
            }
            let now = get_monotonic_time();
            self.notice_note_focus(now);

            let mut changed = false;
            let with_windows: Vec<u64> = self
                .niri
                .notices
                .items()
                .iter()
                .filter_map(|i| i.window_id)
                .collect();
            for id in with_windows {
                if !self.niri.layout.windows().any(|(_, m)| m.id().get() == id) {
                    changed |= self.niri.notices.window_closed(id);
                }
            }
            changed |= self.niri.notices.tick(now, self.notice_dwell());
            if changed {
                self.notices_changed();
            } else {
                self.notice_schedule_tick();
            }
        }

        /// Redraws, tells IPC clients and re-arms the deadline timer.
        fn notices_changed(&mut self) {
            self.ipc_refresh_notices();
            self.notice_schedule_tick();
            self.niri.queue_redraw_all();
        }

        /// Arms a timer for the next dwell or expiry deadline, if it moved.
        fn notice_schedule_tick(&mut self) {
            let deadline = self.niri.notices.next_deadline(self.notice_dwell());
            if self.niri.notice_timer.as_ref().map(|(_, at)| *at) == deadline {
                return;
            }
            if let Some((token, _)) = self.niri.notice_timer.take() {
                self.niri.event_loop.remove(token);
            }
            let Some(at) = deadline else {
                return;
            };
            let wait = at.saturating_sub(get_monotonic_time());
            let token = self
                .niri
                .event_loop
                .insert_source(Timer::from_duration(wait), |_, _, state| {
                    state.niri.notice_timer = None;
                    state.refresh_notices();
                    TimeoutAction::Drop
                })
                .unwrap();
            self.niri.notice_timer = Some((token, at));
        }
    }
}

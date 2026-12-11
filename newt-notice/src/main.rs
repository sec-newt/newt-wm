//! newt-notice: raises newt-wm attention badges for notifications and urgent windows.
//!
//! newt-wm draws the badges under the pointer and handles jumping to them. This helper decides
//! what gets a badge:
//! - a window turning urgent, such as a terminal ringing its bell at a sudo prompt;
//! - a desktop notification from an app in the rules.
//!
//! Only apps in the rules raise badges. Notifications are watched, not served, so the
//! notification daemon you already run keeps working.

mod rules;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;

use anyhow::Context as _;
use futures_lite::StreamExt as _;
use niri_ipc::socket::Socket;
use niri_ipc::{Action, Event, NoticePriority, Request, Response};
use rules::Rules;
use zbus::message::Type as MessageType;
use zbus::zvariant::OwnedValue;

/// The parts of a desktop notification that matter here. All of it is untrusted: any website
/// allowed to notify can send one.
#[derive(Debug, Clone, PartialEq)]
pub struct Notification {
    pub app_name: String,
    pub desktop_entry: Option<String>,
    pub summary: String,
    pub body: String,
}

const MAX_LABEL: usize = 200;

/// Keeps at most `max` characters, on a character boundary.
fn truncate(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// What the helper knows about open windows: app id and title.
#[derive(Debug, Default)]
pub struct Daemon {
    rules: Rules,
    windows: HashMap<u64, (Option<String>, Option<String>, bool)>,
}

impl Daemon {
    pub fn new(rules: Rules) -> Self {
        Self {
            rules,
            windows: HashMap::new(),
        }
    }

    /// Follows the window list; returns a badge for a window that just turned urgent.
    pub fn on_event(&mut self, event: Event) -> Option<Action> {
        match event {
            Event::WindowsChanged { windows } => {
                self.windows = windows
                    .into_iter()
                    .map(|w| (w.id, (w.app_id, w.title, w.is_urgent)))
                    .collect();
                None
            }
            Event::WindowOpenedOrChanged { window } => {
                let was_urgent = self.windows.get(&window.id).is_some_and(|w| w.2);
                let urgent = window.is_urgent;
                self.windows
                    .insert(window.id, (window.app_id, window.title, urgent));
                (urgent && !was_urgent)
                    .then(|| self.urgent_badge(window.id))
                    .flatten()
            }
            Event::WindowClosed { id } => {
                self.windows.remove(&id);
                None
            }
            Event::WindowUrgencyChanged { id, urgent } => {
                let entry = self.windows.get_mut(&id)?;
                let was_urgent = std::mem::replace(&mut entry.2, urgent);
                (urgent && !was_urgent)
                    .then(|| self.urgent_badge(id))
                    .flatten()
            }
            _ => None,
        }
    }

    fn urgent_badge(&self, id: u64) -> Option<Action> {
        let (app_id, title, _) = self.windows.get(&id)?;
        let (name, rule) = self.rules.find([app_id.as_deref()?])?;
        // A terminal turns urgent on its bell: the sudo-prompt signal.
        let priority = if name == "terminal" {
            NoticePriority::Urgent
        } else {
            rule.priority
        };
        let label = rule.label.as_deref().unwrap_or(name);
        let label = match title {
            Some(title) if !title.is_empty() => format!("{label}: {title}"),
            _ => label.to_owned(),
        };
        Some(Action::NoticeAdd {
            app: name.to_owned(),
            label: truncate(&label, MAX_LABEL),
            priority,
            key: Some(format!("{name}:window:{id}")),
            window_id: Some(id),
            app_id: app_id.clone(),
            icon: rule.icon.clone(),
            silent: !rule.sound,
        })
    }

    /// A badge for a notification from an app in the rules.
    pub fn on_notification(&self, n: &Notification) -> Option<Action> {
        let (name, rule) = self
            .rules
            .find([n.desktop_entry.as_deref().unwrap_or(""), &n.app_name])?;
        let text = format!("{}\n{}", n.summary, n.body);
        let priority = rule
            .sites
            .iter()
            .find(|(site, _)| text.contains(site.as_str()))
            .map_or(rule.priority, |(_, p)| *p);
        // Jump to the app's window: the app id it runs under now, if it's open.
        let app_id = self
            .windows
            .values()
            .filter_map(|w| w.0.as_deref())
            .find(|a| rule.matches.iter().any(|m| m.eq_ignore_ascii_case(a)))
            .map(String::from)
            .or_else(|| rule.matches.first().cloned());
        let label = rule.label.as_deref().unwrap_or(&n.app_name);
        Some(Action::NoticeAdd {
            app: name.to_owned(),
            label: truncate(&format!("{label}: {}", n.summary), MAX_LABEL),
            priority,
            key: Some(truncate(
                &format!("{name}:notification:{}", n.app_name),
                300,
            )),
            window_id: None,
            app_id,
            icon: rule.icon.clone(),
            silent: !rule.sound,
        })
    }
}

/// Reads the eight `Notify` arguments (`susssasa{sv}i`).
fn parse_notify(msg: &zbus::Message) -> Option<Notification> {
    type Args = (
        String,
        u32,
        String,
        String,
        String,
        Vec<String>,
        HashMap<String, OwnedValue>,
        i32,
    );
    let (app_name, _, _, summary, body, _, hints, _): Args = msg.body().deserialize().ok()?;
    let desktop_entry = hints
        .get("desktop-entry")
        .and_then(|v| String::try_from(v.clone()).ok());
    Some(Notification {
        app_name: truncate(&app_name, 200),
        desktop_entry: desktop_entry.map(|e| truncate(&e, 200)),
        summary: truncate(&summary, 500),
        body: truncate(&body, 2000),
    })
}

enum Input {
    Event(Event),
    Notification(Notification),
    Gone(String),
}

/// Watches `Notify` calls on the session bus as a monitor. A monitor must never send
/// anything, so nothing here answers or calls out after becoming one.
fn watch_notifications(tx: mpsc::Sender<Input>) -> anyhow::Result<()> {
    futures_lite::future::block_on(async {
        let conn = zbus::connection::Builder::session()?.build().await?;
        let rule = zbus::MatchRule::builder()
            .msg_type(MessageType::MethodCall)
            .interface("org.freedesktop.Notifications")?
            .member("Notify")?
            .build();
        zbus::fdo::MonitoringProxy::new(&conn)
            .await?
            .become_monitor(&[rule], 0)
            .await?;
        let mut stream = zbus::MessageStream::from(&conn);
        while let Some(msg) = stream.next().await {
            let msg = msg?;
            let header = msg.header();
            let is_notify = header.message_type() == MessageType::MethodCall
                && header
                    .interface()
                    .is_some_and(|i| i == "org.freedesktop.Notifications")
                && header.member().is_some_and(|m| m == "Notify");
            if is_notify {
                if let Some(n) = parse_notify(&msg) {
                    if tx.send(Input::Notification(n)).is_err() {
                        break;
                    }
                }
            }
        }
        anyhow::Ok(())
    })
}

fn send(action: Action) {
    let result = Socket::connect().and_then(|mut s| s.send(Request::Action(action)));
    match result {
        Ok(Ok(_)) => {}
        Ok(Err(err)) => eprintln!("newt-notice: newt-wm refused the badge: {err}"),
        Err(err) => eprintln!("newt-notice: can't reach newt-wm: {err}"),
    }
}

fn config_path(arg: Option<PathBuf>) -> Option<PathBuf> {
    if arg.is_some() {
        return arg;
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("newt-notice/config.toml"))
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let mut path = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("newt-notice: raises newt-wm attention badges for notifications and");
                println!("urgent windows. Run it at startup: spawn-at-startup \"newt-notice\".");
                println!();
                println!(
                    "  -c, --config FILE   app rules (default ~/.config/newt-notice/config.toml)"
                );
                println!();
                println!("Badges are listed with `niri msg notices`; bind notice-jump and");
                println!("notice-dismiss-all in the newt-wm config.");
                return Ok(());
            }
            "-c" | "--config" => path = args.next().map(PathBuf::from),
            other => anyhow::bail!("unknown argument {other:?}; see --help"),
        }
    }

    let (rules, problems) = match config_path(path) {
        Some(path) => rules::load(&path),
        None => (Rules::default(), Vec::new()),
    };
    for problem in problems {
        eprintln!("newt-notice: config: {problem}");
    }
    let mut daemon = Daemon::new(rules);

    let mut socket = Socket::connect().context("can't reach newt-wm (is NIRI_SOCKET set?)")?;
    match socket.send(Request::EventStream)? {
        Ok(Response::Handled) => {}
        other => anyhow::bail!("newt-wm refused the event stream: {other:?}"),
    }

    let (tx, rx) = mpsc::channel();
    let events = tx.clone();
    thread::spawn(move || {
        let mut read = socket.read_events();
        loop {
            match read() {
                Ok(event) => {
                    if events.send(Input::Event(event)).is_err() {
                        return;
                    }
                }
                Err(err) => {
                    let _ = events.send(Input::Gone(err.to_string()));
                    return;
                }
            }
        }
    });
    thread::spawn(move || {
        if let Err(err) = watch_notifications(tx) {
            eprintln!("newt-notice: notification badges are off: {err:#}");
        }
    });

    for input in rx {
        let action = match input {
            Input::Event(event) => daemon.on_event(event),
            Input::Notification(n) => daemon.on_notification(&n),
            Input::Gone(why) => {
                eprintln!("newt-notice: newt-wm went away: {why}");
                return Ok(());
            }
        };
        if let Some(action) = action {
            send(action);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use niri_ipc::Window;

    use super::*;

    fn window(id: u64, app_id: &str, urgent: bool) -> Window {
        Window {
            id,
            title: Some(format!("{app_id} window")),
            app_id: Some(app_id.to_owned()),
            pid: None,
            workspace_id: Some(1),
            is_focused: false,
            is_floating: false,
            is_urgent: urgent,
            is_minimized: false,
            scratchpad: None,
            is_scratchpad_hidden: false,
            layout: niri_ipc::WindowLayout {
                pos_in_scrolling_layout: None,
                tile_size: (0., 0.),
                window_size: (0, 0),
                tile_pos_in_workspace_view: None,
                window_offset_in_tile: (0., 0.),
            },
            focus_timestamp: None,
        }
    }

    fn badge(action: Option<Action>) -> (String, NoticePriority, Option<u64>, String) {
        match action {
            Some(Action::NoticeAdd {
                app,
                priority,
                window_id,
                label,
                ..
            }) => (app, priority, window_id, label),
            other => panic!("expected a badge, got {other:?}"),
        }
    }

    #[test]
    fn a_terminal_ringing_its_bell_is_urgent() {
        let mut d = Daemon::new(Rules::default());
        let windows = vec![window(1, "Alacritty", false), window(2, "firefox", false)];
        assert!(d.on_event(Event::WindowsChanged { windows }).is_none());

        let (app, priority, id, label) = badge(d.on_event(Event::WindowUrgencyChanged {
            id: 1,
            urgent: true,
        }));
        assert_eq!(
            (app.as_str(), priority, id),
            ("terminal", NoticePriority::Urgent, Some(1))
        );
        assert_eq!(label, "Terminal: Alacritty window");
        // Still urgent: no second badge.
        assert!(d
            .on_event(Event::WindowUrgencyChanged {
                id: 1,
                urgent: true
            })
            .is_none());
        // Apps outside the rules raise nothing.
        assert!(d
            .on_event(Event::WindowUrgencyChanged {
                id: 2,
                urgent: true
            })
            .is_none());
    }

    #[test]
    fn a_window_that_opens_urgent_gets_a_badge() {
        let mut d = Daemon::new(Rules::default());
        let e = Event::WindowOpenedOrChanged {
            window: window(3, "vesktop", true),
        };
        let (app, priority, ..) = badge(d.on_event(e));
        assert_eq!(
            (app.as_str(), priority),
            ("discord", NoticePriority::Normal)
        );
    }

    #[test]
    fn notifications_from_listed_apps_jump_to_their_window() {
        let mut d = Daemon::new(Rules::default());
        let windows = vec![window(5, "brave-browser", false)];
        d.on_event(Event::WindowsChanged { windows });
        let n = Notification {
            app_name: "Brave".to_owned(),
            desktop_entry: Some("brave-browser".to_owned()),
            summary: "New message".to_owned(),
            body: "from chat.example".to_owned(),
        };
        let action = d.on_notification(&n);
        let Some(Action::NoticeAdd { app_id, label, .. }) = action.clone() else {
            panic!("expected a badge");
        };
        assert_eq!(app_id.as_deref(), Some("brave-browser"));
        assert_eq!(label, "Brave: New message");

        let other = Notification {
            app_name: "Steam".to_owned(),
            desktop_entry: None,
            summary: "Update".to_owned(),
            body: String::new(),
        };
        assert!(d.on_notification(&other).is_none());
    }

    #[test]
    fn site_rules_change_a_notifications_priority() {
        let (rules, _) = rules::parse(
            r#"
            [apps.brave]
            match = ["brave"]
            sites = { "bank.example" = "urgent" }
            "#,
        );
        let d = Daemon::new(rules);
        let n = Notification {
            app_name: "brave".to_owned(),
            desktop_entry: None,
            summary: "Login".to_owned(),
            body: "bank.example: new sign-in".to_owned(),
        };
        let (_, priority, ..) = badge(d.on_notification(&n));
        assert_eq!(priority, NoticePriority::Urgent);
    }

    #[test]
    fn long_text_is_cut_on_a_character_boundary() {
        assert_eq!(truncate("héllo", 2), "hé");
        assert_eq!(truncate("hi", 10), "hi");
    }
}

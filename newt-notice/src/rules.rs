//! App rules: which apps may raise a badge, and how pressing it is.
//!
//! Read from `~/.config/newt-notice/config.toml`, the same file the first Newt Notice used.
//! Drawing and sound settings moved to the `notice` section of the newt-wm config.

use std::collections::BTreeMap;
use std::path::Path;

use niri_ipc::NoticePriority;
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    /// App ids, desktop entries or notification app names this rule covers.
    pub matches: Vec<String>,
    pub priority: NoticePriority,
    pub enabled: bool,
    pub sound: bool,
    pub label: Option<String>,
    /// PNG to show instead of the app's own icon.
    pub icon: Option<String>,
    /// Text in a notification (such as a site name) that changes its priority.
    pub sites: Vec<(String, NoticePriority)>,
}

impl Rule {
    fn new(matches: &[&str], label: &str) -> Self {
        Self {
            matches: matches.iter().map(|m| (*m).to_owned()).collect(),
            priority: NoticePriority::Normal,
            enabled: true,
            sound: true,
            label: Some(label.to_owned()),
            icon: None,
            sites: Vec::new(),
        }
    }
}

/// The rules, by name.
#[derive(Debug, Clone, PartialEq)]
pub struct Rules {
    pub apps: BTreeMap<String, Rule>,
}

impl Default for Rules {
    fn default() -> Self {
        // A terminal turning urgent (its bell, e.g. from a sudo prompt) is raised as urgent.
        let apps = [
            (
                "terminal",
                Rule::new(
                    &[
                        "com.mitchellh.ghostty",
                        "ghostty",
                        "alacritty",
                        "Alacritty",
                        "foot",
                    ],
                    "Terminal",
                ),
            ),
            (
                "t3",
                Rule::new(&["com.t3tools.t3code", "t3", "claude"], "T3"),
            ),
            (
                "brave",
                Rule::new(&["brave-origin", "brave", "brave-browser"], "Brave"),
            ),
            ("discord", Rule::new(&["discord", "vesktop"], "Discord")),
        ];
        Self {
            apps: apps
                .into_iter()
                .map(|(name, rule)| (name.to_owned(), rule))
                .collect(),
        }
    }
}

impl Rules {
    /// The enabled rule covering any of `names`, compared without case.
    pub fn find<'a>(&self, names: impl IntoIterator<Item = &'a str>) -> Option<(&str, &Rule)> {
        let wanted: Vec<String> = names
            .into_iter()
            .filter(|n| !n.is_empty())
            .map(str::to_lowercase)
            .collect();
        if wanted.is_empty() {
            return None;
        }
        let (name, rule) = self
            .apps
            .iter()
            .find(|(_, r)| r.matches.iter().any(|m| wanted.contains(&m.to_lowercase())))?;
        rule.enabled.then_some((name.as_str(), rule))
    }
}

#[derive(Deserialize)]
struct FileRule {
    #[serde(rename = "match")]
    matches: Vec<String>,
    priority: Option<String>,
    enabled: Option<bool>,
    sound: Option<bool>,
    label: Option<String>,
    icon: Option<String>,
    sites: Option<BTreeMap<String, String>>,
    expire_after: Option<toml::Value>,
}

#[derive(Deserialize)]
struct File {
    #[serde(default)]
    apps: BTreeMap<String, toml::Value>,
    #[serde(flatten)]
    other: BTreeMap<String, toml::Value>,
}

fn priority(s: &str) -> Result<NoticePriority, String> {
    match s.trim().to_lowercase().as_str() {
        "urgent" => Ok(NoticePriority::Urgent),
        "normal" => Ok(NoticePriority::Normal),
        "low" => Ok(NoticePriority::Low),
        _ => Err(format!(
            "unknown priority {s:?} (use urgent, normal or low)"
        )),
    }
}

/// Settings the first Newt Notice had that now live in newt-wm's `notice` section.
const MOVED: &[&str] = &[
    "badge_size_px",
    "offset_px",
    "follow_lead_ms",
    "max_visible",
    "dwell_seconds",
    "low_expire_seconds",
    "sound",
    "urgent_sound",
    "normal_sound",
];

/// Parses the rules file. Never fails: problems come back as messages, and the defaults (or
/// the parts that were fine) are used.
pub fn parse(text: &str) -> (Rules, Vec<String>) {
    let mut rules = Rules::default();
    let mut problems = Vec::new();
    let file: File = match toml::from_str(text) {
        Ok(file) => file,
        Err(err) => return (rules, vec![format!("{err} (using the default rules)")]),
    };
    for key in file.other.keys() {
        if MOVED.contains(&key.as_str()) {
            problems.push(format!(
                "{key}: now set in the notice section of the newt-wm config; ignored"
            ));
        } else if key == "speak" || key == "tts_command" {
            problems.push(format!("{key}: not supported yet; ignored"));
        } else {
            problems.push(format!("{key}: unknown setting; ignored"));
        }
    }
    for (name, value) in file.apps {
        let raw: FileRule = match value.try_into() {
            Ok(raw) => raw,
            Err(err) => {
                problems.push(format!("apps.{name}: {err}; rule ignored"));
                continue;
            }
        };
        let mut rule = rules
            .apps
            .get(&name)
            .cloned()
            .unwrap_or_else(|| Rule::new(&[], &name));
        rule.matches = raw.matches;
        if let Some(p) = raw.priority {
            match priority(&p) {
                Ok(p) => rule.priority = p,
                Err(err) => {
                    problems.push(format!("apps.{name}: {err}; rule ignored"));
                    continue;
                }
            }
        }
        rule.enabled = raw.enabled.unwrap_or(rule.enabled);
        rule.sound = raw.sound.unwrap_or(rule.sound);
        if raw.label.is_some() {
            rule.label = raw.label;
        }
        if raw.icon.is_some() {
            rule.icon = raw.icon;
        }
        for (site, p) in raw.sites.unwrap_or_default() {
            match priority(&p) {
                Ok(p) => rule.sites.push((site, p)),
                Err(err) => problems.push(format!("apps.{name}.sites.{site}: {err}; ignored")),
            }
        }
        if raw.expire_after.is_some() {
            problems.push(format!(
                "apps.{name}.expire_after: low badges now expire after notice \
                 low-expire-secs in the newt-wm config; ignored"
            ));
        }
        rules.apps.insert(name, rule);
    }
    (rules, problems)
}

pub fn load(path: &Path) -> (Rules, Vec<String>) {
    match std::fs::read_to_string(path) {
        Ok(text) => parse(&text),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => (Rules::default(), Vec::new()),
        Err(err) => (
            Rules::default(),
            vec![format!(
                "{}: {err} (using the default rules)",
                path.display()
            )],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_cover_terminals_t3_brave_and_discord() {
        let rules = Rules::default();
        assert_eq!(rules.find(["Alacritty"]).unwrap().0, "terminal");
        assert_eq!(rules.find(["", "vesktop"]).unwrap().0, "discord");
        assert!(rules.find(["firefox"]).is_none());
        assert!(rules.find([""]).is_none());
    }

    #[test]
    fn the_first_versions_file_still_loads() {
        let (rules, problems) = parse(
            r#"
            badge_size_px = 16
            offset_px = 40
            follow_lead_ms = 24

            [apps.brave]
            match = ["brave"]
            sites = { "news.example" = "low", "bank.example" = "urgent" }

            [apps.discord]
            match = ["discord"]
            enabled = false

            [apps.mail]
            match = ["thunderbird"]
            priority = "low"
            sound = false
            "#,
        );
        assert_eq!(problems.len(), 3, "{problems:?}");
        assert!(problems[0].contains("notice section"));
        assert!(rules.find(["discord"]).is_none());
        let (_, brave) = rules.find(["brave"]).unwrap();
        assert_eq!(brave.label.as_deref(), Some("Brave"));
        assert_eq!(brave.sites.len(), 2);
        let (_, mail) = rules.find(["Thunderbird"]).unwrap();
        assert_eq!(mail.priority, NoticePriority::Low);
        assert!(!mail.sound);
        assert_eq!(mail.label.as_deref(), Some("mail"));
    }

    #[test]
    fn bad_parts_are_skipped_and_reported() {
        let (rules, problems) = parse(
            r#"
            colour = "red"
            [apps.x]
            match = ["x"]
            priority = "soon"
            [apps.y]
            label = "no match list"
            "#,
        );
        assert_eq!(problems.len(), 3, "{problems:?}");
        assert!(rules.find(["x"]).is_none());
        assert_eq!(rules.apps.len(), Rules::default().apps.len());

        let (rules, problems) = parse("this is = = not toml");
        assert_eq!(problems.len(), 1);
        assert_eq!(rules, Rules::default());
    }
}

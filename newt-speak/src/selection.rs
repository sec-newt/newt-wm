//! Reading highlighted text aloud: `newt-speak read-selection`.
//!
//! The text comes from `wl-paste`: the primary selection (whatever is highlighted) first, then
//! the clipboard.

use std::io::ErrorKind;
use std::process::{Command, Stdio};

/// What there is to read.
#[derive(Debug, PartialEq, Eq)]
pub enum Selection {
    Text(String),
    /// Nothing highlighted or copied, or only non-text such as an image.
    Empty,
    /// `wl-paste` isn't installed.
    NoWlPaste,
}

/// The most text one reading speaks, in bytes: about two hours of speech, and under Linux's
/// 128 KiB limit for one argument, which the command backend passes the text as.
pub const MAX_BYTES: usize = 100_000;

impl Selection {
    /// The sentence to speak, cut to [`MAX_BYTES`].
    pub fn spoken(&self) -> &str {
        match self {
            Self::Text(text) => cut(text, MAX_BYTES),
            Self::Empty => "Nothing selected",
            Self::NoWlPaste => "Can't read the selection. Install wl-clipboard",
        }
    }
}

/// `text` cut to at most `max` bytes, at a character boundary.
fn cut(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// The highlighted text, else the clipboard. With `clipboard_only`, only the clipboard.
pub fn read(wl_paste: &[&str], clipboard_only: bool) -> Selection {
    if !clipboard_only {
        match paste(wl_paste, true) {
            Ok(Some(text)) => return Selection::Text(text),
            Ok(None) => {}
            Err(()) => return Selection::NoWlPaste,
        }
    }
    match paste(wl_paste, false) {
        Ok(Some(text)) => Selection::Text(text),
        Ok(None) => Selection::Empty,
        Err(()) => Selection::NoWlPaste,
    }
}

/// One selection's text: `Ok(None)` when it is empty or not text, `Err` when `wl-paste` is
/// missing.
fn paste(wl_paste: &[&str], primary: bool) -> Result<Option<String>, ()> {
    let mut cmd = Command::new(wl_paste[0]);
    cmd.args(&wl_paste[1..]);
    if primary {
        cmd.arg("--primary");
    }
    // `--type text` picks any text type, so a copied image is skipped instead of read as bytes.
    let out = cmd
        .args(["--no-newline", "--type", "text"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    let out = match out {
        Ok(out) => out,
        Err(err) if err.kind() == ErrorKind::NotFound => return Err(()),
        Err(err) => {
            eprintln!("newt-speak: can't run {}: {err}", wl_paste[0]);
            return Ok(None);
        }
    };
    if !out.status.success() {
        return Ok(None);
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let text = text.trim();
    Ok((!text.is_empty()).then(|| text.to_owned()))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;

    /// A stand-in `wl-paste`, run through `sh` (executing a script that was just written can
    /// fail with "text file busy" while other tests fork) that prints `primary` for `--primary` and `clipboard` otherwise;
    /// an empty string exits 1 the way wl-paste does with nothing to paste.
    fn fake_wl_paste(name: &str, primary: &str, clipboard: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("newt-speak-sel-{}-{name}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("wl-paste");
        let script = format!(
            "#!/bin/sh\ncase \"$1\" in --primary) t='{primary}';; *) t='{clipboard}';; esac\n\
             [ -n \"$t\" ] || exit 1\nprintf '%s' \"$t\"\n"
        );
        fs::write(&path, script).unwrap();
        path
    }

    #[test]
    fn highlighted_text_wins_over_the_clipboard() {
        let p = fake_wl_paste("both", "  highlighted words\n", "copied");
        assert_eq!(
            read(&["sh", p.to_str().unwrap()], false),
            Selection::Text("highlighted words".into())
        );
        assert_eq!(
            read(&["sh", p.to_str().unwrap()], true),
            Selection::Text("copied".into())
        );
    }

    #[test]
    fn falls_back_to_the_clipboard() {
        let p = fake_wl_paste("clip", "", "copied text");
        assert_eq!(
            read(&["sh", p.to_str().unwrap()], false),
            Selection::Text("copied text".into())
        );
    }

    #[test]
    fn nothing_anywhere_says_so() {
        let p = fake_wl_paste("none", "", "   ");
        let sel = read(&["sh", p.to_str().unwrap()], false);
        assert_eq!(sel, Selection::Empty);
        assert_eq!(sel.spoken(), "Nothing selected");
    }

    #[test]
    fn long_text_is_cut_at_a_character_boundary() {
        assert_eq!(cut("héllo", 2), "h");
        assert_eq!(cut("héllo", 3), "hé");
        assert_eq!(cut("hi", 10), "hi");
        let long = Selection::Text("é".repeat(MAX_BYTES));
        assert_eq!(long.spoken().len(), MAX_BYTES);
    }

    #[test]
    fn missing_wl_paste_is_spoken() {
        let sel = read(&["/nonexistent/wl-paste"], false);
        assert_eq!(sel, Selection::NoWlPaste);
        assert!(sel.spoken().contains("wl-clipboard"));
    }
}

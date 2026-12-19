//! Turns for the one-shot commands that start or stop a reading.
//!
//! Each `read-selection` and `stop` takes the next number, under a lock, in the runtime
//! directory. A reading speaks only if its number is still the latest once its text has
//! arrived, so a slow selection transfer that a newer press or a stop overtook stays quiet. The
//! lock also keeps one command's stop from racing another's start.

use std::fs::{File, OpenOptions};
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::os::fd::AsRawFd as _;
use std::path::Path;
use std::sync::Mutex;

use crate::runtime_dir;

/// Runs `f` with the latest turn number, holding the lock; changes to it are saved.
pub fn with_turn<R>(f: impl FnOnce(&mut u64) -> R) -> R {
    match runtime_dir() {
        Some(dir) => with_turn_at(&dir.join("turn"), f),
        None => with_fallback(f),
    }
}

/// Without a turn file there is nothing to share with other commands, but a reading still has
/// to find its own turn current, so the number lives on in this process.
fn with_fallback<R>(f: impl FnOnce(&mut u64) -> R) -> R {
    static FALLBACK: Mutex<u64> = Mutex::new(0);
    let mut turn = FALLBACK.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut turn)
}

pub fn with_turn_at<R>(path: &Path, f: impl FnOnce(&mut u64) -> R) -> R {
    let Some(mut file) = open_locked(path) else {
        return with_fallback(f);
    };
    let mut content = String::new();
    let _ = file.read_to_string(&mut content);
    let mut turn = content.trim().parse().unwrap_or(0);
    let before = turn;
    let result = f(&mut turn);
    if turn != before {
        let saved = file
            .seek(SeekFrom::Start(0))
            .and_then(|_| file.set_len(0))
            .and_then(|()| write!(file, "{turn}"));
        if let Err(err) = saved {
            eprintln!("newt-speak: can't save the turn: {err}");
        }
    }
    // Closing the file releases the lock.
    result
}

fn open_locked(path: &Path) -> Option<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .ok()?;
    // SAFETY: flock on a file descriptor this function owns.
    let res = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) };
    (res == 0).then_some(file)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn an_overtaken_turn_is_no_longer_current() {
        let dir = std::env::temp_dir().join(format!("newt-speak-turn-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("turn");

        let take = || {
            with_turn_at(&path, |n| {
                *n += 1;
                *n
            })
        };
        let first = take();
        assert!(with_turn_at(&path, |n| *n == first));
        // A newer reading or a stop takes the next turn.
        let second = take();
        assert_eq!(second, first + 1);
        assert!(!with_turn_at(&path, |n| *n == first));
        assert!(with_turn_at(&path, |n| *n == second));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_reading_is_current_without_a_turn_file() {
        let path = Path::new("/nonexistent/dir/turn");
        let turn = with_turn_at(path, |n| {
            *n += 1;
            *n
        });
        assert!(with_turn_at(path, |n| *n == turn));
    }
}

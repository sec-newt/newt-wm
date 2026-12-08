//! A minimal Speech Dispatcher client speaking SSIP over its Unix socket.
//!
//! Only what newt-speak needs: identify, set priority, volume and rate, speak, and cancel.

use std::env;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::Command;
use std::thread;
use std::time::Duration;

use anyhow::{bail, Context};

/// SSIP message priority. See the Speech Dispatcher manual, "Message Priority Model".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    /// Queued, and cuts off `Text`. Status announcements use this, so a focus sentence can't cut
    /// them off.
    Message,
    /// Cut off by any newer message. Focus announcements use this, so moving quickly only speaks
    /// the window you land on.
    Text,
}

impl Priority {
    fn as_str(self) -> &'static str {
        match self {
            Priority::Message => "message",
            Priority::Text => "text",
        }
    }
}

/// How long to wait for Speech Dispatcher to take a command or answer it.
const REPLY_TIMEOUT: Duration = Duration::from_secs(3);

pub struct Ssip {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
}

/// Where Speech Dispatcher listens: `SPEECHD_ADDRESS` (`unix_socket:PATH`), else the default.
pub fn socket_path() -> Option<PathBuf> {
    if let Ok(addr) = env::var("SPEECHD_ADDRESS") {
        if let Some(path) = addr.strip_prefix("unix_socket:") {
            return Some(PathBuf::from(path));
        }
    }
    let runtime = env::var_os("XDG_RUNTIME_DIR")?;
    Some(PathBuf::from(runtime).join("speech-dispatcher/speechd.sock"))
}

impl Ssip {
    /// Connects to Speech Dispatcher, starting it once if it isn't running.
    pub fn connect_or_spawn() -> anyhow::Result<Self> {
        let path = socket_path().context("can't find Speech Dispatcher's socket")?;
        match Self::connect(&path) {
            Ok(ssip) => Ok(ssip),
            Err(_) => {
                // Same as libspeechd's autospawn.
                let _ = Command::new("speech-dispatcher").arg("--spawn").status();
                let mut last_err = None;
                for _ in 0..20 {
                    match Self::connect(&path) {
                        Ok(ssip) => return Ok(ssip),
                        Err(err) => last_err = Some(err),
                    }
                    thread::sleep(Duration::from_millis(100));
                }
                Err(last_err.unwrap()).context("can't connect to Speech Dispatcher")
            }
        }
    }

    pub fn connect(path: &std::path::Path) -> anyhow::Result<Self> {
        let stream = UnixStream::connect(path)
            .with_context(|| format!("can't connect to {}", path.display()))?;
        // A Speech Dispatcher that stops replying must not freeze the daemon; a timeout fails the
        // call, and the speaker then reconnects.
        stream.set_read_timeout(Some(REPLY_TIMEOUT))?;
        stream.set_write_timeout(Some(REPLY_TIMEOUT))?;
        let mut ssip = Self {
            reader: BufReader::new(stream.try_clone()?),
            writer: stream,
        };
        ssip.command("SET self CLIENT_NAME newt:newt-speak:main")?;
        Ok(ssip)
    }

    pub fn set_priority(&mut self, priority: Priority) -> anyhow::Result<()> {
        self.command(&format!("SET self PRIORITY {}", priority.as_str()))
    }

    /// -100 to 100.
    pub fn set_volume(&mut self, volume: i32) -> anyhow::Result<()> {
        self.command(&format!("SET self VOLUME {}", volume.clamp(-100, 100)))
    }

    /// -100 to 100.
    pub fn set_rate(&mut self, rate: i32) -> anyhow::Result<()> {
        self.command(&format!("SET self RATE {}", rate.clamp(-100, 100)))
    }

    pub fn speak(&mut self, priority: Priority, text: &str) -> anyhow::Result<()> {
        self.set_priority(priority)?;
        self.command("SPEAK")?;
        let mut body = String::new();
        for line in text.lines() {
            // A line that is just "." ends the message, so SSIP doubles a leading dot.
            if line.starts_with('.') {
                body.push('.');
            }
            body.push_str(line);
            body.push_str("\r\n");
        }
        body.push_str(".\r\n");
        self.writer.write_all(body.as_bytes())?;
        self.reply()
    }

    /// Stops all speech from every client.
    pub fn cancel_all(&mut self) -> anyhow::Result<()> {
        self.command("CANCEL all")
    }

    fn command(&mut self, line: &str) -> anyhow::Result<()> {
        self.writer.write_all(line.as_bytes())?;
        self.writer.write_all(b"\r\n")?;
        self.reply().with_context(|| format!("`{line}` failed"))
    }

    /// Reads one reply: lines `NNN-text` continue it, `NNN text` ends it. 2xx is success.
    fn reply(&mut self) -> anyhow::Result<()> {
        loop {
            let mut line = String::new();
            if self.reader.read_line(&mut line)? == 0 {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
            }
            let line = line.trim_end();
            let (code, rest) = line.split_at(line.len().min(3));
            let Ok(code) = code.parse::<u16>() else {
                bail!("bad SSIP reply: {line:?}");
            };
            if rest.starts_with('-') {
                continue;
            }
            if !(200..300).contains(&code) {
                bail!("Speech Dispatcher error: {line}");
            }
            return Ok(());
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::os::unix::net::UnixListener;
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    use super::*;

    /// A fake Speech Dispatcher: records every line it receives and answers each command.
    /// SPEAK gets 230 and then 225 after the text ends; anything containing "FAIL" gets a 4xx.
    pub(crate) fn fake_server(path: &Path) -> Arc<Mutex<Vec<String>>> {
        let listener = UnixListener::bind(path).unwrap();
        let lines = Arc::new(Mutex::new(Vec::new()));
        let recorded = lines.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                let recorded = recorded.clone();
                thread::spawn(move || {
                    let mut writer = stream.try_clone().unwrap();
                    let reader = BufReader::new(stream);
                    let mut in_text = false;
                    for line in reader.lines() {
                        let Ok(line) = line else { return };
                        recorded.lock().unwrap().push(line.clone());
                        let reply = if in_text {
                            if line == "." {
                                in_text = false;
                                "225-21\r\n225 OK MESSAGE QUEUED\r\n"
                            } else {
                                continue;
                            }
                        } else if line == "SPEAK" {
                            in_text = true;
                            "230 OK RECEIVING DATA\r\n"
                        } else if line.contains("FAIL") {
                            "409 ERR RATE TOO HIGH\r\n"
                        } else {
                            "208 OK\r\n"
                        };
                        writer.write_all(reply.as_bytes()).unwrap();
                    }
                });
            }
        });
        lines
    }

    pub(crate) fn temp_socket(name: &str) -> PathBuf {
        let path = env::temp_dir().join(format!("newt-speak-{}-{name}.sock", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path
    }

    #[test]
    fn speaks_and_sets_things() {
        let path = temp_socket("speak");
        let lines = fake_server(&path);
        let mut ssip = Ssip::connect(&path).unwrap();
        ssip.set_volume(-150).unwrap();
        ssip.set_rate(20).unwrap();
        ssip.speak(Priority::Text, "Hello\n.hidden dot").unwrap();
        ssip.cancel_all().unwrap();

        assert_eq!(
            *lines.lock().unwrap(),
            [
                "SET self CLIENT_NAME newt:newt-speak:main",
                "SET self VOLUME -100",
                "SET self RATE 20",
                "SET self PRIORITY text",
                "SPEAK",
                "Hello",
                "..hidden dot",
                ".",
                "CANCEL all",
            ]
        );
    }

    #[test]
    fn error_replies_are_errors() {
        let path = temp_socket("err");
        let _lines = fake_server(&path);
        let mut ssip = Ssip::connect(&path).unwrap();
        assert!(ssip.command("SET self FAIL").is_err());
        // The connection still works afterwards.
        ssip.cancel_all().unwrap();
    }

    #[test]
    fn speechd_address_overrides_the_socket() {
        // Only this test touches SPEECHD_ADDRESS.
        env::set_var("SPEECHD_ADDRESS", "unix_socket:/tmp/x.sock");
        assert_eq!(socket_path(), Some(PathBuf::from("/tmp/x.sock")));
        env::remove_var("SPEECHD_ADDRESS");
    }
}

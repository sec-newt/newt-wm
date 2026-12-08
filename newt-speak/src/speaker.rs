//! Where sentences go: Speech Dispatcher, or any command.

use std::fs;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use niri_config::{Speech, SpeechBackend};

use crate::runtime_dir;
use crate::ssip::{Priority, Ssip};

pub trait Speaker {
    fn say(&mut self, priority: Priority, text: &str);
    /// Applies changed settings (volume, rate).
    fn configure(&mut self, speech: &Speech);
}

pub fn from_config(speech: &Speech) -> Box<dyn Speaker> {
    match speech.backend {
        SpeechBackend::SpeechDispatcher => Box::new(SpeechDispatcher::new(speech)),
        SpeechBackend::Command => Box::new(CommandSpeaker::new(speech)),
    }
}

pub struct SpeechDispatcher {
    conn: Option<Ssip>,
    volume: i32,
    rate: i32,
}

impl SpeechDispatcher {
    pub fn new(speech: &Speech) -> Self {
        Self {
            conn: None,
            volume: speech.volume,
            rate: speech.rate,
        }
    }

    fn connection(&mut self) -> anyhow::Result<&mut Ssip> {
        if self.conn.is_none() {
            let mut conn = Ssip::connect_or_spawn()?;
            conn.set_volume(self.volume)?;
            conn.set_rate(self.rate)?;
            self.conn = Some(conn);
        }
        Ok(self.conn.as_mut().unwrap())
    }

    pub fn stop_all(&mut self) -> anyhow::Result<()> {
        self.connection()?.cancel_all()
    }
}

impl Speaker for SpeechDispatcher {
    fn say(&mut self, priority: Priority, text: &str) {
        // One retry: Speech Dispatcher exits when idle, so a stale connection is normal.
        for attempt in 0..2 {
            let res = self.connection().and_then(|c| c.speak(priority, text));
            match res {
                Ok(()) => return,
                Err(err) => {
                    self.conn = None;
                    if attempt == 1 {
                        eprintln!("newt-speak: can't speak: {err:#}");
                    }
                }
            }
        }
    }

    fn configure(&mut self, speech: &Speech) {
        if (self.volume, self.rate) == (speech.volume, speech.rate) {
            return;
        }
        self.volume = speech.volume;
        self.rate = speech.rate;
        if let Some(conn) = &mut self.conn {
            if conn
                .set_volume(self.volume)
                .and_then(|()| conn.set_rate(self.rate))
                .is_err()
            {
                self.conn = None;
            }
        }
    }
}

/// Runs a program with the text as its last argument. A new sentence stops the previous one.
pub struct CommandSpeaker {
    command: Option<String>,
    child: Option<Child>,
}

impl CommandSpeaker {
    pub fn new(speech: &Speech) -> Self {
        Self {
            command: speech.command.clone(),
            child: None,
        }
    }

    /// Where the running child's pid is kept, so `newt-speak stop` can stop it.
    pub fn pid_file() -> Option<PathBuf> {
        Some(runtime_dir()?.join("command.pid"))
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Speaker for CommandSpeaker {
    fn say(&mut self, _priority: Priority, text: &str) {
        self.stop();
        let Some(command) = &self.command else {
            eprintln!("newt-speak: backend \"command\" needs a `command` in the speech section");
            return;
        };
        // Through sh, so `~/…` paths and extra arguments work; `exec` so stopping it stops the
        // program itself.
        match Command::new("sh")
            .arg("-c")
            .arg(format!("exec {command} \"$1\""))
            .arg("newt-speak")
            .arg(text)
            .stdin(Stdio::null())
            .spawn()
        {
            Ok(child) => {
                if let Some(path) = Self::pid_file() {
                    let _ = fs::write(path, child.id().to_string());
                }
                self.child = Some(child);
            }
            Err(err) => eprintln!("newt-speak: can't run {command:?}: {err}"),
        }
    }

    fn configure(&mut self, speech: &Speech) {
        self.command.clone_from(&speech.command);
    }
}

impl Drop for CommandSpeaker {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn command_backend_passes_the_text_and_arguments() {
        let dir = std::env::temp_dir().join(format!("newt-speak-cmd-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let script = dir.join("say.sh");
        let out = dir.join("out.txt");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\nprintf '%s|%s' \"$1\" \"$2\" > {}\n",
                out.display()
            ),
        )
        .unwrap();
        let speech = Speech {
            backend: SpeechBackend::Command,
            command: Some(format!("sh {} --fast", script.display())),
            ..Speech::default()
        };
        let mut speaker = CommandSpeaker::new(&speech);
        speaker.say(Priority::Message, "Workspace 2, it's \"quoted\"");

        let deadline = Instant::now() + Duration::from_secs(5);
        while !out.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        if let Some(mut child) = speaker.child.take() {
            child.wait().unwrap();
        }
        assert_eq!(
            fs::read_to_string(&out).unwrap(),
            "--fast|Workspace 2, it's \"quoted\""
        );
        fs::remove_dir_all(&dir).unwrap();
    }
}

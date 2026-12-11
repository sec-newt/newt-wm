//! Settings for `newt-speak`, the speech daemon. The compositor itself ignores them.

use crate::utils::{Flag, MergeWith};
use crate::FloatOrInt;

/// Settings for spoken announcements.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Speech {
    /// Turns newt-speak off entirely.
    pub off: bool,
    pub backend: SpeechBackend,
    /// The program the `command` backend runs, with the text as its last argument.
    pub command: Option<String>,
    /// The `.onnx` voice the `piper` backend uses. Unset: the first voice found in
    /// `~/.local/share/piper-voices`.
    pub piper_voice: Option<String>,
    /// Seconds of silence before the `piper` backend unloads its voice to free memory; 0 keeps
    /// it loaded.
    pub piper_unload_after_secs: u32,
    /// newt-speak's own volume, -100 to 100.
    pub volume: i32,
    /// Speaking rate, -100 to 100.
    pub rate: i32,
    pub announce_focus: bool,
    pub announce_workspace: bool,
    pub announce_mode: bool,
    pub announce_minimize: bool,
    pub announce_scratchpad: bool,
    /// How long focus must stay on a window before it is announced.
    pub focus_delay_ms: u16,
    /// Window titles longer than this are cut.
    pub max_title_length: u16,
    /// Skip announcements that Orca also makes while Orca is running.
    pub quiet_when_orca: bool,
}

impl Default for Speech {
    fn default() -> Self {
        Self {
            off: false,
            backend: SpeechBackend::SpeechDispatcher,
            command: None,
            piper_voice: None,
            piper_unload_after_secs: 600,
            volume: 0,
            rate: 0,
            announce_focus: false,
            announce_workspace: true,
            announce_mode: true,
            announce_minimize: true,
            announce_scratchpad: true,
            focus_delay_ms: 150,
            max_title_length: 80,
            quiet_when_orca: true,
        }
    }
}

#[derive(knuffel::DecodeScalar, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum SpeechBackend {
    /// Speech Dispatcher, the standard Linux speech service.
    #[default]
    SpeechDispatcher,
    /// Any program, run with the text as its last argument.
    Command,
    /// The Piper neural voice, kept loaded and streamed so speech starts at once.
    Piper,
}

#[derive(knuffel::Decode, Debug, Default, Clone, PartialEq)]
pub struct SpeechPart {
    #[knuffel(child)]
    pub off: Option<Flag>,
    #[knuffel(child, unwrap(argument))]
    pub backend: Option<SpeechBackend>,
    #[knuffel(child, unwrap(argument))]
    pub command: Option<String>,
    #[knuffel(child, unwrap(argument))]
    pub piper_voice: Option<String>,
    #[knuffel(child, unwrap(argument))]
    pub piper_unload_after_secs: Option<u32>,
    #[knuffel(child, unwrap(argument))]
    pub volume: Option<FloatOrInt<-100, 100>>,
    #[knuffel(child, unwrap(argument))]
    pub rate: Option<FloatOrInt<-100, 100>>,
    #[knuffel(child)]
    pub announce_focus: Option<Flag>,
    #[knuffel(child)]
    pub announce_workspace: Option<Flag>,
    #[knuffel(child)]
    pub announce_mode: Option<Flag>,
    #[knuffel(child)]
    pub announce_minimize: Option<Flag>,
    #[knuffel(child)]
    pub announce_scratchpad: Option<Flag>,
    #[knuffel(child, unwrap(argument))]
    pub focus_delay_ms: Option<u16>,
    #[knuffel(child, unwrap(argument))]
    pub max_title_length: Option<u16>,
    #[knuffel(child)]
    pub quiet_when_orca: Option<Flag>,
}

impl MergeWith<SpeechPart> for Speech {
    fn merge_with(&mut self, part: &SpeechPart) {
        merge!(
            (self, part),
            off,
            announce_focus,
            announce_workspace,
            announce_mode,
            announce_minimize,
            announce_scratchpad,
            quiet_when_orca,
        );
        if let Some(backend) = part.backend {
            self.backend = backend;
        }
        if part.command.is_some() {
            self.command.clone_from(&part.command);
        }
        if part.piper_voice.is_some() {
            self.piper_voice.clone_from(&part.piper_voice);
        }
        if let Some(v) = part.piper_unload_after_secs {
            self.piper_unload_after_secs = v;
        }
        if let Some(v) = part.volume {
            self.volume = v.0.round() as i32;
        }
        if let Some(v) = part.rate {
            self.rate = v.0.round() as i32;
        }
        if let Some(v) = part.focus_delay_ms {
            self.focus_delay_ms = v;
        }
        if let Some(v) = part.max_title_length {
            self.max_title_length = v;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Config;

    #[test]
    fn defaults() {
        let c = Config::parse_mem("").unwrap();
        assert_eq!(c.speech, Speech::default());
        assert!(!c.speech.announce_focus);
        assert!(c.speech.announce_workspace);
        assert_eq!(c.speech.backend, SpeechBackend::SpeechDispatcher);
    }

    #[test]
    fn every_field() {
        let c = Config::parse_mem(
            r#"
            speech {
                off
                backend "command"
                command "tts-speak.sh"
                piper-voice "~/voices/en_GB-alba-medium.onnx"
                piper-unload-after-secs 0
                volume -20
                rate 35
                announce-focus
                announce-workspace false
                announce-mode false
                announce-minimize false
                announce-scratchpad false
                focus-delay-ms 300
                max-title-length 40
                quiet-when-orca false
            }
            "#,
        )
        .unwrap();
        assert_eq!(
            c.speech,
            Speech {
                off: true,
                backend: SpeechBackend::Command,
                command: Some("tts-speak.sh".to_owned()),
                piper_voice: Some("~/voices/en_GB-alba-medium.onnx".to_owned()),
                piper_unload_after_secs: 0,
                volume: -20,
                rate: 35,
                announce_focus: true,
                announce_workspace: false,
                announce_mode: false,
                announce_minimize: false,
                announce_scratchpad: false,
                focus_delay_ms: 300,
                max_title_length: 40,
                quiet_when_orca: false,
            }
        );
    }

    #[test]
    fn piper_backend() {
        let c = Config::parse_mem("speech {\n backend \"piper\"\n}").unwrap();
        assert_eq!(c.speech.backend, SpeechBackend::Piper);
        assert_eq!(c.speech.piper_voice, None);
        assert_eq!(c.speech.piper_unload_after_secs, 600);
    }

    #[test]
    fn out_of_range_volume_is_rejected() {
        assert!(Config::parse_mem("speech {\n volume 150\n}").is_err());
        assert!(Config::parse_mem("speech {\n rate -101\n}").is_err());
    }

    #[test]
    fn flags_take_explicit_values() {
        let c = Config::parse_mem("speech {\n off false\n announce-focus true\n}").unwrap();
        assert!(!c.speech.off);
        assert!(c.speech.announce_focus);
    }
}

use knuffel::errors::DecodeError;

use crate::binds::{Bind, Binds};
use crate::Color;

/// A named keybinding mode, entered with `enter-mode` and left with `exit-mode`.
#[derive(Debug, Clone, PartialEq)]
pub struct Mode {
    pub name: String,
    /// Focus ring and active border colour while the mode is on.
    pub color: Option<Color>,
    /// Stay on after a mode bind runs. Without it the mode is one-shot.
    pub sticky: bool,
    /// Keep general non-keysym binds (wheel, buttons, touchpad scroll) live inside the mode.
    pub keep_pointer_binds: bool,
    pub binds: Vec<Bind>,
}

#[derive(knuffel::Decode)]
struct RawMode {
    #[knuffel(argument)]
    name: String,
    #[knuffel(child)]
    color: Option<Color>,
    #[knuffel(child)]
    sticky: bool,
    #[knuffel(child, unwrap(argument), default = true)]
    keep_pointer_binds: bool,
    #[knuffel(child, default)]
    binds: Binds,
}

impl<S: knuffel::traits::ErrorSpan> knuffel::Decode<S> for Mode {
    fn decode_node(
        node: &knuffel::ast::SpannedNode<S>,
        ctx: &mut knuffel::decode::Context<S>,
    ) -> Result<Self, DecodeError<S>> {
        let raw = RawMode::decode_node(node, ctx)?;
        Ok(Self {
            name: raw.name,
            color: raw.color,
            sticky: raw.sticky,
            keep_pointer_binds: raw.keep_pointer_binds,
            binds: raw.binds.0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::binds::Action;
    use crate::Config;

    #[test]
    fn parse_mode() {
        let c = Config::parse_mem(
            r##"
            mode "window" {
                color "#39ff5a"
                sticky
                binds {
                    Left { focus-column-left; }
                    "1" exit-mode=true { move-window-to-workspace 1; }
                }
            }
            "##,
        )
        .unwrap();
        let m = c.find_mode("window").unwrap();
        assert_eq!(m.name, "window");
        assert_eq!(
            m.color,
            Some(Color::from_rgba8_unpremul(0x39, 0xff, 0x5a, 0xff))
        );
        assert!(m.sticky);
        assert!(m.keep_pointer_binds);
        assert_eq!(m.binds.len(), 2);
        assert!(!m.binds[0].exit_mode);
        assert!(m.binds[1].exit_mode);
    }

    #[test]
    fn mode_defaults() {
        let c = Config::parse_mem(
            r#"
            mode "x" {
                binds {
                    A { spawn "a"; }
                }
            }
            "#,
        )
        .unwrap();
        let m = c.find_mode("x").unwrap();
        assert_eq!(m.color, None);
        assert!(!m.sticky);
        assert!(m.keep_pointer_binds);
        assert!(!m.binds[0].exit_mode);
    }

    #[test]
    fn keep_pointer_binds_false() {
        let c = Config::parse_mem("mode \"x\" {\n keep-pointer-binds false\n}").unwrap();
        assert!(!c.find_mode("x").unwrap().keep_pointer_binds);
    }

    #[test]
    fn last_mode_definition_wins() {
        let c = Config::parse_mem(
            r#"
            mode "x" {
                sticky
            }
            mode "x" {
            }
            "#,
        )
        .unwrap();
        assert!(!c.find_mode("x").unwrap().sticky);
        assert!(c.find_mode("nope").is_none());
    }

    #[test]
    fn enter_mode_action_parses() {
        let c = Config::parse_mem("binds {\n Mod+D { enter-mode \"window\"; }\n}").unwrap();
        assert_eq!(c.binds.0[0].action, Action::EnterMode("window".into()));
    }

    #[test]
    fn exit_mode_action_parses() {
        let c = Config::parse_mem("binds {\n Mod+D { exit-mode; }\n}").unwrap();
        assert_eq!(c.binds.0[0].action, Action::ExitMode);
    }
}

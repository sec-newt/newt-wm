use crate::utils::{Flag, MergeWith};

/// Settings for minimized windows.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Minimize {
    /// Restore a window to the workspace it was minimized from, if that still exists, rather
    /// than to the active workspace.
    pub restore_to_original_workspace: bool,
}

#[derive(knuffel::Decode, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct MinimizePart {
    #[knuffel(child)]
    pub restore_to_original_workspace: Option<Flag>,
}

impl MergeWith<MinimizePart> for Minimize {
    fn merge_with(&mut self, part: &MinimizePart) {
        merge!((self, part), restore_to_original_workspace);
    }
}

#[cfg(test)]
mod tests {
    use crate::binds::Action;
    use crate::Config;

    #[test]
    fn parse_minimize_config() {
        let c = Config::parse_mem("minimize {\n restore-to-original-workspace\n}").unwrap();
        assert!(c.minimize.restore_to_original_workspace);

        let c = Config::parse_mem("minimize {\n restore-to-original-workspace false\n}").unwrap();
        assert!(!c.minimize.restore_to_original_workspace);

        let c = Config::parse_mem("").unwrap();
        assert!(!c.minimize.restore_to_original_workspace);
    }

    #[test]
    fn open_minimized_parses() {
        let c = Config::parse_mem(
            r#"
            window-rule {
                match app-id="bg"
                open-minimized true
            }
            "#,
        )
        .unwrap();
        assert_eq!(c.window_rules[0].open_minimized, Some(true));
    }

    #[test]
    fn minimize_actions_parse() {
        let c = Config::parse_mem(
            r#"
            binds {
                Mod+Page_Down { minimize-window; }
                Mod+Shift+Page_Down { minimize-window id=7; }
                Mod+Page_Up { restore-minimized; }
                Mod+Shift+Page_Up { restore-window id=7; }
            }
            "#,
        )
        .unwrap();
        let actions: Vec<_> = c.binds.0.iter().map(|b| b.action.clone()).collect();
        assert_eq!(
            actions,
            [
                Action::MinimizeWindow(None),
                Action::MinimizeWindow(Some(7)),
                Action::RestoreMinimized,
                Action::RestoreWindow(7),
            ]
        );
    }
}

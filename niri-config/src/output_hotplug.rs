use crate::utils::MergeWith;

/// How long a monitor that disconnects may stay gone before newt-wm removes it.
///
/// Some KVM switches and monitors drop the DisplayPort link when the monitors power off, then
/// announce the same monitor again a second later, over and over. Without a grace period every
/// one of those flaps removes and re-adds the output, which moves workspaces around and makes
/// clients such as lock screens create new surfaces each time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputHotplug {
    /// Milliseconds to wait before acting on a disconnect. If the same monitor comes back on
    /// the same connector within this time, nothing changes. 0 turns the grace period off.
    pub reconnect_grace_ms: u32,
}

impl Default for OutputHotplug {
    fn default() -> Self {
        Self {
            reconnect_grace_ms: 3000,
        }
    }
}

#[derive(knuffel::Decode, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct OutputHotplugPart {
    #[knuffel(child, unwrap(argument))]
    pub reconnect_grace_ms: Option<u32>,
}

impl MergeWith<OutputHotplugPart> for OutputHotplug {
    fn merge_with(&mut self, part: &OutputHotplugPart) {
        if let Some(x) = part.reconnect_grace_ms {
            self.reconnect_grace_ms = x;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::Config;

    #[test]
    fn parse_output_hotplug() {
        let c = Config::parse_mem("").unwrap();
        assert_eq!(c.output_hotplug.reconnect_grace_ms, 3000);

        let c = Config::parse_mem("output-hotplug {\n reconnect-grace-ms 500\n}").unwrap();
        assert_eq!(c.output_hotplug.reconnect_grace_ms, 500);

        let c = Config::parse_mem("output-hotplug {\n reconnect-grace-ms 0\n}").unwrap();
        assert_eq!(c.output_hotplug.reconnect_grace_ms, 0);
    }
}

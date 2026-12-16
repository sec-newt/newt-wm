//! Grace period for monitors that disconnect and come straight back.
//!
//! Some KVM switches and monitors drop the DisplayPort link when the monitors power off, then
//! announce the same monitor again about a second later, over and over for as long as they stay
//! off. Acting on every flap removes and re-adds the output: workspaces move, and clients such as
//! lock screens create a new surface (and new GPU buffers) for every "new" monitor. A lock screen
//! that leaks one 4K surface per flap can fill VRAM and then system RAM in a few hours.
//!
//! The tty backend parks a disconnect here instead of removing the output. If the same monitor
//! comes back on the same connector before the grace period ends, the output simply carries on.
//! If not, the timer fires and the output is removed as usual.

use std::collections::HashMap;
use std::hash::Hash;

/// What to do with a monitor that just connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reconnect<Crtc> {
    /// The same monitor came back on the same CRTC: keep the existing output, add nothing.
    Resume,
    /// The same monitor came back on a different CRTC, or a different monitor took its
    /// connector: remove the parked output on the old CRTC now, then add the new one as usual.
    Replace {
        old_crtc: Crtc,
        /// Whether it is the parked monitor itself (on another CRTC), not a different one.
        same_monitor: bool,
    },
    /// Not a monitor we were waiting for.
    New,
}

#[derive(Debug)]
struct Pending<Conn, Token> {
    connector: Conn,
    /// Make, model and serial (or the connector name), to make sure it's the same monitor.
    identity: String,
    token: Token,
}

/// Disconnects waiting out their grace period, keyed by CRTC.
#[derive(Debug)]
pub struct PendingDisconnects<Crtc, Conn, Token> {
    pending: HashMap<Crtc, Pending<Conn, Token>>,
}

impl<Crtc, Conn, Token> Default for PendingDisconnects<Crtc, Conn, Token> {
    fn default() -> Self {
        Self {
            pending: HashMap::new(),
        }
    }
}

impl<Crtc, Conn, Token> PendingDisconnects<Crtc, Conn, Token>
where
    Crtc: Copy + Eq + Hash,
    Conn: Copy + Eq,
{
    /// Parks a disconnect. Returns the timer token of an older entry for the same CRTC, which
    /// the caller must cancel.
    pub fn park(
        &mut self,
        crtc: Crtc,
        connector: Conn,
        identity: String,
        token: Token,
    ) -> Option<Token> {
        self.pending
            .insert(
                crtc,
                Pending {
                    connector,
                    identity,
                    token,
                },
            )
            .map(|old| old.token)
    }

    pub fn contains(&self, crtc: &Crtc) -> bool {
        self.pending.contains_key(crtc)
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    /// Decides what a new connection means. On `Resume` and `Replace` the entry is removed and
    /// its timer token returned, which the caller must cancel.
    pub fn reconnect(
        &mut self,
        crtc: Crtc,
        connector: Conn,
        identity: &str,
    ) -> (Reconnect<Crtc>, Option<Token>) {
        // A connector shows one monitor at a time: whatever arrives on it ends the wait.
        let found = self
            .pending
            .iter()
            .find(|(_, p)| p.connector == connector)
            .map(|(c, p)| (*c, p.identity == identity));

        let Some((old_crtc, same_monitor)) = found else {
            return (Reconnect::New, None);
        };

        let token = self.pending.remove(&old_crtc).map(|p| p.token);
        if same_monitor && old_crtc == crtc {
            (Reconnect::Resume, token)
        } else {
            (
                Reconnect::Replace {
                    old_crtc,
                    same_monitor,
                },
                token,
            )
        }
    }

    /// Ends the grace period for one CRTC, because its timer fired or another monitor took the
    /// CRTC. Returns the timer token if it was still pending, meaning the caller should remove
    /// the output now (and cancel the timer, unless it is the one firing).
    pub fn take(&mut self, crtc: Crtc) -> Option<Token> {
        self.pending.remove(&crtc).map(|p| p.token)
    }

    /// Ends the wait for a monitor with this identity, wherever it was: it just showed up on
    /// another connector. Returns its CRTC and timer token.
    pub fn take_identity(&mut self, identity: &str) -> Option<(Crtc, Token)> {
        let crtc = self
            .pending
            .iter()
            .find(|(_, p)| p.identity == identity)
            .map(|(c, _)| *c)?;
        self.pending.remove(&crtc).map(|p| (crtc, p.token))
    }

    /// Removes every entry, returning their CRTCs and timer tokens (device removed or the grace
    /// period turned off).
    pub fn drain(&mut self) -> Vec<(Crtc, Token)> {
        self.pending.drain().map(|(c, p)| (c, p.token)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type P = PendingDisconnects<u32, u32, &'static str>;

    #[test]
    fn same_monitor_same_crtc_resumes() {
        let mut p = P::default();
        assert_eq!(p.park(1, 10, "Dell U2720Q ABC".into(), "t1"), None);
        assert!(p.contains(&1));

        let (what, token) = p.reconnect(1, 10, "Dell U2720Q ABC");
        assert_eq!(what, Reconnect::Resume);
        assert_eq!(token, Some("t1"));
        assert!(p.is_empty());
        // The timer was cancelled by the caller; a stray fire must do nothing.
        assert_eq!(p.take(1), None);
    }

    #[test]
    fn same_monitor_other_crtc_replaces() {
        let mut p = P::default();
        p.park(1, 10, "Dell U2720Q ABC".into(), "t1");

        let (what, token) = p.reconnect(2, 10, "Dell U2720Q ABC");
        assert_eq!(
            what,
            Reconnect::Replace {
                old_crtc: 1,
                same_monitor: true
            }
        );
        assert_eq!(token, Some("t1"));
        assert!(p.is_empty());
    }

    #[test]
    fn replace_onto_crtc_held_by_another_parked_monitor() {
        // Monitor A was on CRTC 1, monitor B on CRTC 2; both flapped and are parked.
        let mut p = P::default();
        p.park(1, 10, "A".into(), "tA");
        p.park(2, 11, "B".into(), "tB");

        // A comes back but gets CRTC 2.
        let (what, token) = p.reconnect(2, 10, "A");
        assert_eq!(
            what,
            Reconnect::Replace {
                old_crtc: 1,
                same_monitor: true
            }
        );
        assert_eq!(token, Some("tA"));

        // The caller must then release B's claim on CRTC 2, or A stays hidden until B's timer.
        assert_eq!(p.take(2), Some("tB"));
        assert!(p.is_empty());
    }

    #[test]
    fn different_monitor_on_same_connector_replaces() {
        let mut p = P::default();
        p.park(1, 10, "Dell U2720Q ABC".into(), "t1");

        // The old monitor's output goes now rather than at the end of its grace period.
        let (what, token) = p.reconnect(1, 10, "LG 27UL850 XYZ");
        assert_eq!(
            what,
            Reconnect::Replace {
                old_crtc: 1,
                same_monitor: false
            }
        );
        assert_eq!(token, Some("t1"));
        assert!(p.is_empty());

        // Also when the new monitor gets a different CRTC.
        p.park(1, 10, "Dell U2720Q ABC".into(), "t2");
        let (what, token) = p.reconnect(2, 10, "LG 27UL850 XYZ");
        assert_eq!(
            what,
            Reconnect::Replace {
                old_crtc: 1,
                same_monitor: false
            }
        );
        assert_eq!(token, Some("t2"));
    }

    #[test]
    fn other_connector_is_new() {
        let mut p = P::default();
        p.park(1, 10, "Dell U2720Q ABC".into(), "t1");
        assert_eq!(p.reconnect(2, 11, "Dell U2720Q ABC").0, Reconnect::New);
        // The caller then retires every parked entry for a monitor with that identity.
        p.park(3, 12, "Dell U2720Q ABC".into(), "t3");
        let mut taken = vec![
            p.take_identity("Dell U2720Q ABC").unwrap(),
            p.take_identity("Dell U2720Q ABC").unwrap(),
        ];
        taken.sort();
        assert_eq!(taken, vec![(1, "t1"), (3, "t3")]);
        assert!(p.is_empty());
        assert_eq!(p.take_identity("Dell U2720Q ABC"), None);
    }

    #[test]
    fn expiry_removes_once() {
        let mut p = P::default();
        p.park(1, 10, "A".into(), "t1");
        assert_eq!(p.take(1), Some("t1"));
        assert_eq!(p.take(1), None);
    }

    #[test]
    fn repark_returns_old_token() {
        let mut p = P::default();
        p.park(1, 10, "A".into(), "t1");
        assert_eq!(p.park(1, 10, "A".into(), "t2"), Some("t1"));
    }

    #[test]
    fn drain_returns_everything() {
        let mut p = P::default();
        p.park(1, 10, "A".into(), "t1");
        p.park(2, 11, "B".into(), "t2");
        let mut all = p.drain();
        all.sort();
        assert_eq!(all, vec![(1, "t1"), (2, "t2")]);
        assert!(p.is_empty());
    }
}

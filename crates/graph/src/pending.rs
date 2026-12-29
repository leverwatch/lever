//! An upgrade that is already scheduled: the contract stores new code and the time from
//! which it may be put in place.

use serde::Serialize;

use crate::instance::{Executable, Instance, LeafValue};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PendingUpgrade {
    /// Unix time from which the scheduled code can be put in place.
    pub ready_at: u64,
    /// Wasm hash waiting, when the contract stores it.
    pub code: Option<String>,
    /// Storage path of the deadline, e.g. `UpgradeDeadline`.
    pub path: String,
}

impl PendingUpgrade {
    /// The deadline is still ahead, so there is a wait left.
    pub fn waiting(&self, now: u64) -> bool {
        self.ready_at > now
    }
}

/// Stored upgrade deadlines are set back to zero when an upgrade is applied or called off, so
/// one ahead of `now` is a scheduled upgrade. A deadline already past counts only while the
/// contract also stores waiting code that differs from the code it runs.
pub fn pending_upgrade(inst: &Instance, now: u64) -> Option<PendingUpgrade> {
    let (path, ready_at) = deadline(inst)?;
    let running = match &inst.executable {
        Executable::Wasm { hash } => hash.as_str(),
        _ => return None,
    };
    let code = inst.leaves.iter().find_map(|l| {
        let p = l.path.to_ascii_lowercase();
        let waiting = ["future", "pending", "proposed", "next", "new"]
            .iter()
            .any(|w| p.contains(w))
            && ["wasm", "hash", "code"].iter().any(|w| p.contains(w));
        match &l.value {
            LeafValue::Bytes(b) if waiting && b.len() == 64 => Some(b.clone()),
            _ => None,
        }
    });
    if code.as_deref() == Some(running) {
        return None;
    }
    let ahead = ready_at > now && ready_at <= now + 400 * 86_400;
    (ahead || (ready_at <= now && code.is_some())).then_some(PendingUpgrade {
        ready_at,
        code,
        path,
    })
}

/// The stored upgrade deadline, when there is a plausible one (after 2020).
pub fn deadline(inst: &Instance) -> Option<(String, u64)> {
    inst.leaves.iter().find_map(|l| {
        let p = l.path.to_ascii_lowercase();
        if !p.contains("upgrade")
            || !["deadline", "time", "eta", "ready", "unlock"]
                .iter()
                .any(|w| p.contains(w))
        {
            return None;
        }
        match &l.value {
            LeafValue::Int(n) => n
                .parse::<u64>()
                .ok()
                .filter(|t| *t > 1_577_836_800 && *t < 10_000_000_000)
                .map(|t| (l.path.clone(), t)),
            _ => None,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::Leaf;
    use crate::Address;

    const NOW: u64 = 1_798_295_700;

    #[test]
    fn the_wait_is_over_at_the_deadline_itself() {
        let p = |ready_at| PendingUpgrade {
            ready_at,
            code: None,
            path: String::new(),
        };
        assert!(p(NOW + 1).waiting(NOW));
        assert!(!p(NOW).waiting(NOW) && !p(NOW - 1).waiting(NOW));
    }

    fn inst(running: &str, deadline: u64, code: Option<&str>) -> Instance {
        let mut leaves = vec![Leaf {
            path: "UpgradeDeadline".into(),
            value: LeafValue::Int(deadline.to_string()),
        }];
        if let Some(c) = code {
            leaves.push(Leaf {
                path: "FutureWASM".into(),
                value: LeafValue::Bytes(c.into()),
            });
        }
        Instance {
            contract: Address::Contract("C".into()),
            executable: Executable::Wasm {
                hash: running.into(),
            },
            leaves,
            last_modified_ledger: 1,
        }
    }

    #[test]
    fn a_deadline_ahead_is_a_scheduled_upgrade() {
        let (old, new) = ("a".repeat(64), "b".repeat(64));
        // as read from an Aquarius router on 26 Dec 2026, 2.5 hours before its deadline
        let p = pending_upgrade(&inst(&old, 1_798_304_604, Some(&new)), NOW).unwrap();
        assert_eq!(
            (p.ready_at, p.code.as_deref()),
            (1_798_304_604, Some(new.as_str()))
        );
        assert!(pending_upgrade(&inst(&old, 1_798_304_604, None), NOW).is_some());
    }

    #[test]
    fn an_applied_or_cleared_upgrade_is_not_pending() {
        let (old, new) = ("a".repeat(64), "b".repeat(64));
        // cleared deadline, with the last waiting code still stored
        assert_eq!(pending_upgrade(&inst(&new, 0, Some(&new)), NOW), None);
        assert_eq!(pending_upgrade(&inst(&old, 0, Some(&new)), NOW), None);
        // the waiting code is already the running code
        assert_eq!(
            pending_upgrade(&inst(&new, NOW + 60, Some(&new)), NOW),
            None
        );
        // past the deadline: only while different code is waiting
        assert!(pending_upgrade(&inst(&old, NOW - 60, Some(&new)), NOW).is_some());
        assert_eq!(pending_upgrade(&inst(&old, NOW - 60, None), NOW), None);
    }
}

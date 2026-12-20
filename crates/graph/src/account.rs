//! Who can act for a classic G account.
//!
//! When a contract calls `require_auth` on a G address, the Soroban host
//! (soroban-env-host 30.0.1, builtin_contracts/account_contract.rs) needs at
//! least one signature, accepts only ed25519 keys (the master key at its
//! master weight, or ed25519 signers), rejects any key of weight 0, caps the
//! signatures at 20, and requires the summed weight to reach the account's
//! MEDIUM threshold.
//!
//! Changing the account's own signers is a classic set_options operation at
//! the HIGH threshold, so we report that separately: whoever can meet it can
//! rewire who controls everything the account controls.

use lever_rpc::Account;

/// Soroban accepts at most this many signatures for one account.
pub const MAX_SOROBAN_SIGNATURES: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Control {
    /// No set of keys can reach the threshold.
    Locked,
    /// `needed` of the `of` usable keys must sign (the fewest that reach the threshold).
    Keys {
        needed: usize,
        of: usize,
        threshold: u8,
    },
}

#[derive(Debug, Clone)]
pub struct AccountControl {
    pub account: String,
    /// Authorizing contract calls (medium threshold, ed25519 keys only).
    pub contract_calls: Control,
    /// Changing signers and thresholds (high threshold, classic).
    pub rewire: Control,
    /// Signers Soroban ignores: pre-authorized transactions, hash-x, signed payloads.
    pub other_signers: Vec<String>,
    pub last_modified_ledger: u32,
}

/// The fewest keys whose weights reach `threshold`. At least one signature is
/// always required, even when the threshold is 0.
pub fn keys_needed(weights: &[u8], threshold: u8, max_signatures: usize) -> Control {
    let mut usable: Vec<u32> = weights
        .iter()
        .filter(|w| **w > 0)
        .map(|w| *w as u32)
        .collect();
    usable.sort_unstable_by(|a, b| b.cmp(a));
    let mut sum = 0u32;
    for (i, w) in usable.iter().enumerate().take(max_signatures) {
        sum += w;
        if sum >= threshold as u32 {
            return Control::Keys {
                needed: i + 1,
                of: usable.len(),
                threshold,
            };
        }
    }
    Control::Locked
}

pub fn control(account: &Account) -> AccountControl {
    let ed25519: Vec<u8> = account
        .signers
        .iter()
        .filter(|s| s.kind == "ed25519_public_key")
        .map(|s| s.weight)
        .collect();
    let all: Vec<u8> = account.signers.iter().map(|s| s.weight).collect();
    AccountControl {
        account: account.id.clone(),
        contract_calls: keys_needed(&ed25519, account.thresholds.med, MAX_SOROBAN_SIGNATURES),
        // classic transactions take up to 20 signatures as well
        rewire: keys_needed(&all, account.thresholds.high, 20),
        other_signers: account
            .signers
            .iter()
            .filter(|s| s.kind != "ed25519_public_key")
            .map(|s| format!("{} ({})", s.key, s.kind))
            .collect(),
        last_modified_ledger: account.last_modified_ledger,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_key_with_zero_thresholds_still_needs_one_signature() {
        assert_eq!(
            keys_needed(&[1], 0, 20),
            Control::Keys {
                needed: 1,
                of: 1,
                threshold: 0
            }
        );
    }

    #[test]
    fn master_weight_zero_and_no_signers_is_locked() {
        assert_eq!(keys_needed(&[0], 0, 20), Control::Locked);
        assert_eq!(keys_needed(&[], 0, 20), Control::Locked);
    }

    #[test]
    fn two_of_three() {
        assert_eq!(
            keys_needed(&[1, 1, 1], 2, 20),
            Control::Keys {
                needed: 2,
                of: 3,
                threshold: 2
            }
        );
    }

    #[test]
    fn heavy_key_alone_can_meet_threshold() {
        assert_eq!(
            keys_needed(&[1, 2, 1], 2, 20),
            Control::Keys {
                needed: 1,
                of: 3,
                threshold: 2
            }
        );
    }

    #[test]
    fn unreachable_threshold_is_locked() {
        assert_eq!(keys_needed(&[1, 1], 3, 20), Control::Locked);
    }

    #[test]
    fn signature_cap_can_lock_an_account() {
        assert_eq!(keys_needed(&[1; 25], 21, 20), Control::Locked);
        assert_eq!(
            keys_needed(&[1; 25], 20, 20),
            Control::Keys {
                needed: 20,
                of: 25,
                threshold: 20
            }
        );
    }

    /// Checks the greedy answer against every subset for small accounts.
    #[test]
    fn greedy_matches_brute_force() {
        fn brute(w: &[u8], t: u8) -> Option<usize> {
            let n = w.len();
            (1u32..(1 << n))
                .filter(|m| {
                    let ws: Vec<u8> = (0..n).filter(|i| m & (1 << i) != 0).map(|i| w[i]).collect();
                    ws.iter().all(|x| *x > 0)
                        && ws.iter().map(|x| *x as u32).sum::<u32>() >= t as u32
                })
                .map(|m| m.count_ones() as usize)
                .min()
        }
        for a in 0..4u8 {
            for b in 0..4u8 {
                for c in 0..4u8 {
                    for d in 0..4u8 {
                        let w = [a, b, c, d];
                        for t in 0..14u8 {
                            let got = match keys_needed(&w, t, 20) {
                                Control::Keys { needed, .. } => Some(needed),
                                Control::Locked => None,
                            };
                            assert_eq!(got, brute(&w, t), "weights {w:?} threshold {t}");
                        }
                    }
                }
            }
        }
    }
}

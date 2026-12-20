//! Host functions that matter for who-can-do-what.
//!
//! Module and function codes copied from env.json in soroban-env-common 30.0.1
//! (the host interface for Protocol 30). Soroban imports use these short codes,
//! not the readable names.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Power {
    /// Swap the contract's own executable.
    ReplaceOwnCode,
    /// Deploy new contract instances.
    DeployContracts,
    /// Publish executable tags other contracts can run (Protocol 28 shared executables).
    PublishExecutableRefs,
    /// Upload new Wasm to the ledger.
    UploadWasm,
    /// Ask an address to authorize the call.
    RequireAuth,
}

#[derive(Debug, PartialEq, Eq)]
pub struct HostFn {
    pub module: &'static str,
    pub code: &'static str,
    pub name: &'static str,
    pub min_protocol: u32,
    pub power: Option<Power>,
}

pub static HOST_FNS: &[HostFn] = &[
    HostFn {
        module: "l",
        code: "6",
        name: "update_current_contract_wasm",
        min_protocol: 0,
        power: Some(Power::ReplaceOwnCode),
    },
    HostFn {
        module: "l",
        code: "j",
        name: "update_current_contract_executable_ref",
        min_protocol: 28,
        power: Some(Power::ReplaceOwnCode),
    },
    HostFn {
        module: "l",
        code: "3",
        name: "create_contract",
        min_protocol: 0,
        power: Some(Power::DeployContracts),
    },
    HostFn {
        module: "l",
        code: "e",
        name: "create_contract_with_constructor",
        min_protocol: 22,
        power: Some(Power::DeployContracts),
    },
    HostFn {
        module: "l",
        code: "i",
        name: "create_external_ref_contract",
        min_protocol: 28,
        power: Some(Power::DeployContracts),
    },
    HostFn {
        module: "l",
        code: "h",
        name: "create_executable_tag",
        min_protocol: 28,
        power: Some(Power::PublishExecutableRefs),
    },
    HostFn {
        module: "l",
        code: "5",
        name: "upload_wasm",
        min_protocol: 0,
        power: Some(Power::UploadWasm),
    },
    HostFn {
        module: "a",
        code: "0",
        name: "require_auth",
        min_protocol: 0,
        power: Some(Power::RequireAuth),
    },
    HostFn {
        module: "a",
        code: "_",
        name: "require_auth_for_args",
        min_protocol: 0,
        power: Some(Power::RequireAuth),
    },
];

pub(crate) fn lookup(module: &str, code: &str) -> Option<&'static HostFn> {
    HOST_FNS
        .iter()
        .find(|f| f.module == module && f.code == code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn codes_are_unique() {
        let mut seen = HashSet::new();
        for f in HOST_FNS {
            assert!(
                seen.insert((f.module, f.code)),
                "duplicate {}.{}",
                f.module,
                f.code
            );
        }
    }
}

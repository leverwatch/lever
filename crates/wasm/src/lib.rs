//! What a Soroban contract's wasm is able to do, read from the binary itself.
//!
//! Soroban contracts reach the host only through imported functions, so the
//! import table is a complete list of host capabilities the code can use.
//! If a contract does not import a function that replaces its executable, no
//! call into it can replace that executable.

pub mod compare;
mod host;
pub mod privilege;
pub mod spec;

pub use host::{HostFn, Power, HOST_FNS};
pub use privilege::Category;
pub use spec::Function;

use wasmparser::{Parser, Payload, TypeRef};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not a valid wasm module: {0}")]
    Parse(String),
    #[error("unreadable contract spec: {0}")]
    Spec(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    pub module: String,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct WasmFacts {
    /// Every function import, in file order.
    pub imports: Vec<Import>,
    /// Imports we recognise from the host interface, with what they allow.
    pub host_fns: Vec<&'static HostFn>,
    /// Exported function names: the contract's public entry points.
    pub exports: Vec<String>,
    /// Names of custom sections, e.g. contractspecv0, contractmetav0.
    pub custom_sections: Vec<String>,
    /// Raw contractspecv0 bytes, if the contract ships a spec.
    pub spec: Option<Vec<u8>>,
}

impl WasmFacts {
    pub fn has(&self, power: Power) -> bool {
        self.host_fns.iter().any(|f| f.power == Some(power))
    }

    /// The contract can swap its own code, by Wasm hash or by an external reference.
    pub fn can_replace_own_code(&self) -> bool {
        self.has(Power::ReplaceOwnCode)
    }

    pub fn custom_section(&self, name: &str) -> bool {
        self.custom_sections.iter().any(|s| s == name)
    }

    /// Functions the spec declares. Empty when there is no spec.
    pub fn functions(&self) -> Result<Vec<Function>, Error> {
        match &self.spec {
            Some(bytes) => spec::functions(bytes),
            None => Ok(Vec::new()),
        }
    }

    /// Declared functions that look like admin actions, with their category.
    pub fn privileged(&self) -> Result<Vec<(Function, Category)>, Error> {
        let replace = self.can_replace_own_code();
        let deploys = self.has(Power::DeployContracts);
        Ok(self
            .functions()?
            .into_iter()
            .filter_map(|f| privilege::classify(&f, replace).map(|c| (f, c)))
            // a code hash in a contract that cannot deploy is a setting, not code it deploys
            .map(|(f, c)| match c {
                Category::SetDeployCode if !deploys => (f, Category::SetParameters),
                other => (f, other),
            })
            .collect())
    }
}

pub fn analyze(wasm: &[u8]) -> Result<WasmFacts, Error> {
    let mut facts = WasmFacts {
        imports: Vec::new(),
        host_fns: Vec::new(),
        exports: Vec::new(),
        custom_sections: Vec::new(),
        spec: None,
    };
    for payload in Parser::new(0).parse_all(wasm) {
        match payload.map_err(|e| Error::Parse(e.to_string()))? {
            Payload::ImportSection(reader) => {
                for import in reader {
                    let import = import.map_err(|e| Error::Parse(e.to_string()))?;
                    if !matches!(import.ty, TypeRef::Func(_)) {
                        continue;
                    }
                    if let Some(f) = host::lookup(import.module, import.name) {
                        facts.host_fns.push(f);
                    }
                    facts.imports.push(Import {
                        module: import.module.to_string(),
                        name: import.name.to_string(),
                    });
                }
            }
            Payload::ExportSection(reader) => {
                for export in reader {
                    let export = export.map_err(|e| Error::Parse(e.to_string()))?;
                    if export.kind == wasmparser::ExternalKind::Func {
                        facts.exports.push(export.name.to_string());
                    }
                }
            }
            Payload::CustomSection(section) => {
                // a module may carry several spec sections; they concatenate
                if section.name() == "contractspecv0" {
                    facts
                        .spec
                        .get_or_insert_with(Vec::new)
                        .extend_from_slice(section.data());
                }
                facts.custom_sections.push(section.name().to_string());
            }
            _ => {}
        }
    }
    Ok(facts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_wasm() {
        assert!(analyze(b"not wasm").is_err());
    }

    #[test]
    fn empty_module_has_no_powers() {
        let f = analyze(b"\0asm\x01\0\0\0").unwrap();
        assert!(f.imports.is_empty());
        assert!(!f.can_replace_own_code());
    }
}

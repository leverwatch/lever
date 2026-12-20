//! What a Soroban contract's wasm is able to do, read from the binary itself.
//!
//! Soroban contracts reach the host only through imported functions, so the
//! import table is a complete list of host capabilities the code can use.
//! If a contract does not import a function that replaces its executable, no
//! call into it can replace that executable.

mod host;

pub use host::{HostFn, Power, HOST_FNS};

use wasmparser::{Parser, Payload, TypeRef};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not a valid wasm module: {0}")]
    Parse(String),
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
}

pub fn analyze(wasm: &[u8]) -> Result<WasmFacts, Error> {
    let mut facts = WasmFacts {
        imports: Vec::new(),
        host_fns: Vec::new(),
        exports: Vec::new(),
        custom_sections: Vec::new(),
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

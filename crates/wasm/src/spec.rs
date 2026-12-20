//! The contract's own description of its functions, from the contractspecv0 section.

use std::io::Cursor;

use stellar_xdr::{Limited, Limits, ReadXdr, ScSpecEntry, ScSpecTypeDef};

use crate::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input {
    pub name: String,
    pub ty: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    pub name: String,
    pub inputs: Vec<Input>,
    pub doc: String,
}

impl Function {
    pub fn takes(&self, ty: &str) -> bool {
        self.inputs.iter().any(|i| i.ty == ty)
    }
}

/// Function entries from a contractspecv0 section. Other entry kinds (types,
/// errors, events) are skipped.
pub fn functions(section: &[u8]) -> Result<Vec<Function>, Error> {
    let mut reader = Limited::new(Cursor::new(section), Limits::none());
    let mut out = Vec::new();
    for entry in ScSpecEntry::read_xdr_iter(&mut reader) {
        let entry = entry.map_err(|e| Error::Spec(e.to_string()))?;
        if let ScSpecEntry::FunctionV0(f) = entry {
            out.push(Function {
                name: f.name.0.to_utf8_string_lossy(),
                inputs: f
                    .inputs
                    .iter()
                    .map(|i| Input {
                        name: i.name.to_utf8_string_lossy(),
                        ty: type_name(&i.type_),
                    })
                    .collect(),
                doc: f.doc.to_utf8_string_lossy(),
            });
        }
    }
    Ok(out)
}

pub fn type_name(t: &ScSpecTypeDef) -> String {
    use ScSpecTypeDef as T;
    match t {
        T::Val => "Val".into(),
        T::Bool => "bool".into(),
        T::Void => "()".into(),
        T::Error => "Error".into(),
        T::U32 => "u32".into(),
        T::I32 => "i32".into(),
        T::U64 => "u64".into(),
        T::I64 => "i64".into(),
        T::Timepoint => "Timepoint".into(),
        T::Duration => "Duration".into(),
        T::U128 => "u128".into(),
        T::I128 => "i128".into(),
        T::U256 => "u256".into(),
        T::I256 => "i256".into(),
        T::Bytes => "Bytes".into(),
        T::String => "String".into(),
        T::Symbol => "Symbol".into(),
        T::Address => "Address".into(),
        T::MuxedAddress => "MuxedAddress".into(),
        T::Option(o) => format!("Option<{}>", type_name(&o.value_type)),
        T::Result(r) => format!(
            "Result<{}, {}>",
            type_name(&r.ok_type),
            type_name(&r.error_type)
        ),
        T::Vec(v) => format!("Vec<{}>", type_name(&v.element_type)),
        T::Map(m) => format!(
            "Map<{}, {}>",
            type_name(&m.key_type),
            type_name(&m.value_type)
        ),
        T::Tuple(t) => format!(
            "({})",
            t.value_types
                .iter()
                .map(type_name)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        T::BytesN(b) => format!("BytesN<{}>", b.n),
        T::Udt(u) => u.name.to_utf8_string_lossy(),
    }
}

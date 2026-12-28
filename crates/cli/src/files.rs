//! Reading and writing the files kept between runs.

use std::path::{Path, PathBuf};

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::Res;

/// SHA-256 as lowercase hex.
pub fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `sha256sum`-format lines for every file under `dir`, sorted by path, so the
/// hash of this one file stands for the whole published version.
pub fn sha256_sums(dir: &Path) -> Res<String> {
    fn walk(dir: &Path, base: &Path, out: &mut Vec<(String, PathBuf)>) -> std::io::Result<()> {
        for e in std::fs::read_dir(dir)? {
            let p = e?.path();
            if p.is_dir() {
                walk(&p, base, out)?;
            } else if p.file_name().is_some_and(|n| n != "SHA256SUMS") {
                let rel = p
                    .strip_prefix(base)
                    .unwrap_or(&p)
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push((rel, p));
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    walk(dir, dir, &mut files)?;
    files.sort();
    let mut text = String::new();
    for (rel, p) in files {
        let h = sha256(&std::fs::read(&p)?);
        text.push_str(&format!("{h}  {rel}\n"));
    }
    Ok(text)
}

/// A JSON list kept between runs: a missing file is an empty list, a damaged one is an error,
/// never a silent restart.
pub fn load_list(path: &Path) -> Res<Vec<Value>> {
    match std::fs::read_to_string(path) {
        Ok(t) => serde_json::from_str(&t).map_err(|e| {
            format!(
                "{} cannot be read ({e}); fix or move it, then run again",
                path.display()
            )
            .into()
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.into()),
    }
}

pub fn write_atomically(path: &Path, text: &str) -> Res<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_run_log_is_an_error_not_a_fresh_start() {
        let dir = std::env::temp_dir().join(format!("lever-load-list-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let missing = load_list(&dir.join("none.json")).unwrap();
        assert!(missing.is_empty());
        std::fs::write(dir.join("runs.json"), "[{\"time\": \"2026-12-22T").unwrap();
        assert!(load_list(&dir.join("runs.json")).is_err());
        std::fs::write(dir.join("ok.json"), "[{\"a\": 1}]").unwrap();
        assert_eq!(load_list(&dir.join("ok.json")).unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

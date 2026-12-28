use std::path::Path;

fn rust_sources(dir: &Path, out: &mut String) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push_str(&std::fs::read_to_string(&path).unwrap());
        }
    }
}

#[test]
fn threats_name_real_tests() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let list = std::fs::read_to_string(root.join("docs/threats.md")).unwrap();
    let mut code = String::new();
    rust_sources(&root.join("crates"), &mut code);

    // the last column of every row
    let named: Vec<&str> = list
        .lines()
        .filter(|l| l.starts_with("| ") && !l.starts_with("| ---") && !l.ends_with("| Test |"))
        .flat_map(|l| {
            l.rsplit(" | ")
                .next()
                .unwrap()
                .split('`')
                .skip(1)
                .step_by(2)
        })
        .collect();
    assert!(named.len() > 15, "only {} tests found", named.len());
    for name in named {
        assert!(
            code.contains(&format!("fn {name}()")),
            "docs/threats.md names a test that does not exist: {name}"
        );
    }
}

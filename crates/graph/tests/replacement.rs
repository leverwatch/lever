//! A recorded mainnet simulation proves whether a call replaces code, by the network's own event.

use lever_graph::callers::emits_code_replacement;

const AGGREGATOR: &str = "CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4";

fn events(needle: &str, want: bool) -> Vec<String> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/rpc");
    for e in std::fs::read_dir(dir).unwrap() {
        let text = std::fs::read_to_string(e.unwrap().path()).unwrap();
        if !text.contains("simulateTransaction") {
            continue;
        }
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        let list: Vec<String> = find(&v, "events")
            .and_then(|x| x.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|s| s.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        if !list.is_empty() && emits_code_replacement(&list, needle) == want {
            return list;
        }
    }
    panic!("no recorded simulation for {needle}");
}

fn find<'a>(v: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    match v {
        serde_json::Value::Object(m) => {
            m.get(key).or_else(|| m.values().find_map(|x| find(x, key)))
        }
        serde_json::Value::Array(a) => a.iter().find_map(|x| find(x, key)),
        _ => None,
    }
}

#[test]
fn the_aggregator_upgrade_replaces_code_and_only_its_own() {
    let list = events(AGGREGATOR, true);
    // the same events say nothing about another contract
    assert!(!emits_code_replacement(
        &list,
        "CCUN4RXU5VNDHSF4S4RKV4ZJYMX2YWKOH6L4AKEKVNVDQ7HY5QIAO4UB"
    ));
    assert!(!emits_code_replacement(&[], AGGREGATOR));
}

//! Helpers shared by the wire-format parity tests.
use serde_json::Value;

/// Apply one corpus case's patches (ops: `set`, `add`, `remove`, `duplicate`) to a fixture.
pub fn patched_document(base: &str, case: &Value) -> Value {
    let mut document: Value = serde_json::from_str(base).unwrap();
    for patch in case["patches"].as_array().into_iter().flatten() {
        let path = patch["path"].as_str().unwrap();
        match patch["op"].as_str().unwrap() {
            "set" => *document.pointer_mut(path).unwrap() = patch["value"].clone(),
            "remove" | "add" => {
                let (parent, key) = path.rsplit_once('/').unwrap();
                let object = document
                    .pointer_mut(parent)
                    .unwrap()
                    .as_object_mut()
                    .unwrap();
                if patch["op"] == "remove" {
                    object.remove(key).unwrap();
                } else {
                    object.insert(key.to_owned(), patch["value"].clone());
                }
            }
            "duplicate" => {
                let items = document.pointer_mut(path).unwrap().as_array_mut().unwrap();
                items.push(items[0].clone());
            }
            _ => panic!("unknown patch"),
        }
    }
    document
}

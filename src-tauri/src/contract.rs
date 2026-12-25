//! `contracts/ipc.json` holds what the native side and the frontend send each
//! other. The tests of both sides compare themselves with it, so a change on
//! one side alone fails a test instead of failing in the app. It does not say
//! which reply belongs to which command.

use serde_json::{Map, Value};

pub(crate) fn section(name: &str) -> Map<String, Value> {
    let mut contract: Map<String, Value> =
        serde_json::from_str(include_str!("../../contracts/ipc.json"))
            .expect("contracts/ipc.json should be a JSON object");
    match contract.remove(name) {
        Some(Value::Object(section)) => section,
        _ => panic!("contracts/ipc.json has no section {name:?}"),
    }
}

pub(crate) fn entry(section_name: &str, name: &str) -> Value {
    section(section_name)
        .remove(name)
        .unwrap_or_else(|| panic!("contracts/ipc.json has no {name:?} in {section_name:?}"))
}

/// Lists every variant of an enum without data. The `match` has no wildcard,
/// so this stops compiling when a variant is missing.
macro_rules! every_variant {
    ($name:ident { $($variant:ident),+ $(,)? }) => {{
        fn _is_complete(value: $name) {
            match value {
                $($name::$variant => {})+
            }
        }
        [$($name::$variant),+]
    }};
}

pub(crate) use every_variant;

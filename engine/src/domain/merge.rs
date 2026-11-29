//! The deep merge the contract's `update` uses, for `dev.apply` and the fixtures' merge cases.

use serde_json::{Map, Value};

const DELETE_KEY: &str = "__delete__";

/// Applies `patch` to `target`: objects merge key by key, arrays and scalars (and `null`)
/// replace, and `{"__delete__": true}` as a value removes the key.
pub fn merge(target: &mut Value, patch: &Value) {
    let Value::Object(patch_fields) = patch else {
        patch.clone_into(target);
        return;
    };
    if !target.is_object() {
        *target = Value::Object(Map::new());
    }
    let Some(target_fields) = target.as_object_mut() else {
        return;
    };
    for (key, value) in patch_fields {
        if is_delete_marker(value) {
            target_fields.remove(key);
        } else {
            merge(
                target_fields.entry(key.clone()).or_insert(Value::Null),
                value,
            );
        }
    }
}

fn is_delete_marker(value: &Value) -> bool {
    matches!(value, Value::Object(fields) if fields.len() == 1 && fields.get(DELETE_KEY) == Some(&Value::Bool(true)))
}

#[cfg(test)]
mod tests {
    use super::merge;
    use serde_json::{Value, json};

    #[test]
    fn cases_from_fixtures() {
        let cases: Vec<Value> =
            serde_json::from_str(include_str!("../../../fixtures/merge-cases.json")).unwrap();
        assert!(cases.len() >= 5, "expected the 5 merge cases");
        for case in cases {
            let mut target = case["target"].clone();
            merge(&mut target, &case["patch"]);
            assert_eq!(target, case["expected"], "{}", case["name"]);
        }
    }

    #[test]
    fn delete_marker_inside_a_new_object_is_not_kept() {
        let mut target = json!({});
        merge(
            &mut target,
            &json!({"a": {"b": 1, "c": {"__delete__": true}}}),
        );
        assert_eq!(target, json!({"a": {"b": 1}}));
    }

    #[test]
    fn object_over_a_scalar_replaces_it() {
        let mut target = json!({"a": 1});
        merge(&mut target, &json!({"a": {"b": 2}}));
        assert_eq!(target, json!({"a": {"b": 2}}));
    }

    #[test]
    fn scalar_over_an_object_replaces_it() {
        let mut target = json!({"a": {"b": 2}});
        merge(&mut target, &json!({"a": 7}));
        assert_eq!(target, json!({"a": 7}));
    }

    #[test]
    fn deleting_a_missing_key_does_nothing() {
        let mut target = json!({"a": 1});
        merge(&mut target, &json!({"b": {"__delete__": true}}));
        assert_eq!(target, json!({"a": 1}));
    }

    #[test]
    fn a_marker_with_more_keys_is_plain_data() {
        let mut target = json!({});
        merge(&mut target, &json!({"a": {"__delete__": true, "x": 1}}));
        assert_eq!(target, json!({"a": {"__delete__": true, "x": 1}}));
    }
}

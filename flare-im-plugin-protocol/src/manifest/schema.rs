//! Bounds and local-reference rules for schemas in manifests.
use super::*;

pub(super) fn schema(value: &Value, field: &str) -> Result<()> {
    ensure(
        value.is_object()
            && (value.get("type").is_some()
                || value.get("$ref").is_some()
                || value.get("oneOf").is_some()),
        field,
        "expected typed JSON schema",
    )?;
    schema_local_refs(value, field)
}

pub(super) fn schema_local_refs(value: &Value, field: &str) -> Result<()> {
    fn local_refs(value: &Value, field: &str, budget: &mut usize) -> Result<()> {
        ensure(*budget > 0, field, "schema complexity limit exceeded")?;
        *budget -= 1;
        match value {
            Value::Object(object) => {
                for (key, child) in object {
                    if key == "$ref" || key == "$dynamicRef" {
                        ensure(
                            child
                                .as_str()
                                .is_some_and(|reference| reference.starts_with('#')),
                            field,
                            "external schema references are forbidden",
                        )?;
                    }
                    local_refs(child, field, budget)?;
                }
            }
            Value::Array(array) => {
                for child in array {
                    local_refs(child, field, budget)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    local_refs(value, field, &mut 8192)
}

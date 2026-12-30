use crate::json::Value;
use crate::vjson;
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub enum PropType {
    String,
    Integer,
    Number,
    Boolean,
    StringArray,
}

#[derive(Debug, Clone)]
pub struct PropSpec {
    pub kind: PropType,
    pub description: &'static str,
    pub required: bool,
    pub min: Option<i64>,
    pub max: Option<i64>,
    pub enum_values: Option<&'static [&'static str]>,
}

impl PropSpec {
    pub fn opt_str(description: &'static str) -> Self {
        Self {
            kind: PropType::String,
            description,
            required: false,
            min: None,
            max: None,
            enum_values: None,
        }
    }

    pub fn req_str(description: &'static str) -> Self {
        Self {
            kind: PropType::String,
            description,
            required: true,
            min: None,
            max: None,
            enum_values: None,
        }
    }

    pub fn opt_enum(description: &'static str, values: &'static [&'static str]) -> Self {
        Self {
            kind: PropType::String,
            description,
            required: false,
            min: None,
            max: None,
            enum_values: Some(values),
        }
    }

    pub fn req_enum(description: &'static str, values: &'static [&'static str]) -> Self {
        Self {
            kind: PropType::String,
            description,
            required: true,
            min: None,
            max: None,
            enum_values: Some(values),
        }
    }

    pub fn opt_int(description: &'static str, min: i64, max: i64) -> Self {
        Self {
            kind: PropType::Integer,
            description,
            required: false,
            min: Some(min),
            max: Some(max),
            enum_values: None,
        }
    }

    pub fn opt_str_array(description: &'static str) -> Self {
        Self {
            kind: PropType::StringArray,
            description,
            required: false,
            min: None,
            max: None,
            enum_values: None,
        }
    }

    pub fn to_json_schema(&self) -> Value {
        let mut obj = BTreeMap::new();
        match self.kind {
            PropType::String => {
                obj.insert("type".into(), Value::String("string".into()));
            }
            PropType::Integer => {
                obj.insert("type".into(), Value::String("integer".into()));
            }
            PropType::Number => {
                obj.insert("type".into(), Value::String("number".into()));
            }
            PropType::Boolean => {
                obj.insert("type".into(), Value::String("boolean".into()));
            }
            PropType::StringArray => {
                obj.insert("type".into(), Value::String("array".into()));
                obj.insert("items".into(), vjson!({ "type": "string" }));
            }
        }
        obj.insert("description".into(), Value::String(self.description.into()));
        if let Some(m) = self.min {
            obj.insert("minimum".into(), Value::from(m));
        }
        if let Some(m) = self.max {
            obj.insert("maximum".into(), Value::from(m));
        }
        if let Some(enums) = self.enum_values {
            obj.insert(
                "enum".into(),
                Value::Array(enums.iter().map(|s| Value::from(*s)).collect()),
            );
        }
        Value::Object(obj)
    }
}

/// Builds a strict JSON Schema (`additionalProperties: false`) for MCP tool registration.
pub fn build_tool_schema(props: &[(&'static str, PropSpec)]) -> Value {
    let mut properties = BTreeMap::new();
    let mut required = Vec::new();
    for (name, spec) in props {
        properties.insert((*name).to_string(), spec.to_json_schema());
        if spec.required {
            required.push(Value::String((*name).to_string()));
        }
    }
    let mut schema = BTreeMap::new();
    schema.insert("type".into(), Value::String("object".into()));
    schema.insert("properties".into(), Value::Object(properties));
    schema.insert("additionalProperties".into(), Value::Bool(false));
    if !required.is_empty() {
        schema.insert("required".into(), Value::Array(required));
    }
    Value::Object(schema)
}

/// Strictly validates incoming MCP `tools/call` arguments against the declared schema.
/// Rejects unknown keys, missing required fields, wrong JSON types, invalid enums, and out-of-range integers.
pub fn validate_args(args: &Value, props: &[(&'static str, PropSpec)]) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    let empty = BTreeMap::new();
    let map = match args {
        Value::Null => &empty,
        Value::Object(m) => m,
        _ => return Err(vec!["arguments must be a JSON object".into()]),
    };

    for key in map.keys() {
        if !props.iter().any(|(name, _)| name == key) {
            errors.push(format!("unexpected argument '{key}'"));
        }
    }

    for (name, spec) in props {
        let Some(val) = map.get(*name) else {
            if spec.required {
                errors.push(format!("missing required argument '{name}'"));
            }
            continue;
        };
        if val.is_null() {
            if spec.required {
                errors.push(format!("required argument '{name}' must not be null"));
            }
            continue;
        }
        match spec.kind {
            PropType::String => {
                let Some(s) = val.as_str() else {
                    errors.push(format!("argument '{name}' must be a string"));
                    continue;
                };
                if let Some(allowed) = spec.enum_values
                    && !allowed.contains(&s)
                {
                    errors.push(format!(
                        "argument '{name}' must be one of [{}], got '{s}'",
                        allowed.join(", ")
                    ));
                }
            }
            PropType::Integer => {
                let Some(i) = val.as_i64() else {
                    errors.push(format!("argument '{name}' must be an integer"));
                    continue;
                };
                if let Some(min) = spec.min
                    && i < min
                {
                    errors.push(format!("argument '{name}' must be >= {min}, got {i}"));
                }
                if let Some(max) = spec.max
                    && i > max
                {
                    errors.push(format!("argument '{name}' must be <= {max}, got {i}"));
                }
            }
            PropType::Number => {
                if val.as_f64().is_none() {
                    errors.push(format!("argument '{name}' must be a number"));
                }
            }
            PropType::Boolean => {
                if val.as_bool().is_none() {
                    errors.push(format!("argument '{name}' must be a boolean"));
                }
            }
            PropType::StringArray => {
                let Some(arr) = val.as_array() else {
                    errors.push(format!("argument '{name}' must be an array of strings"));
                    continue;
                };
                if arr.iter().any(|x| x.as_str().is_none()) {
                    errors.push(format!("argument '{name}' entries must all be strings"));
                }
            }
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_strict_mcp_arguments() {
        let props = [
            (
                "status",
                PropSpec::req_enum("outcome", &["passed", "failed"]),
            ),
            ("limit", PropSpec::opt_int("max", 1, 50)),
        ];
        assert!(validate_args(&vjson!({ "status": "passed", "limit": 10 }), &props).is_ok());
        assert!(validate_args(&vjson!({ "status": "maybe" }), &props).is_err());
        assert!(validate_args(&vjson!({ "status": "passed", "limit": 99 }), &props).is_err());
        assert!(validate_args(&vjson!({ "status": "passed", "extra": true }), &props).is_err());
        assert!(validate_args(&vjson!({}), &props).is_err());
    }
}

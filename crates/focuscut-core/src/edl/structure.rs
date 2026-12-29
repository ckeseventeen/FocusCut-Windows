use crate::edl::limits::SchemaLimits;
use crate::edl::validator::{EdlValidationError, EdlValidationErrorCode};
use serde_json::{Map, Value};

pub fn check_root(root: &Value) -> Vec<EdlValidationError> {
    let mut errors = Vec::new();
    let Some(obj) = root.as_object() else {
        errors.push(EdlValidationError::new(
            EdlValidationErrorCode::MalformedJson,
            "$",
            "timeline.json root must be a JSON object",
        ));
        return errors;
    };

    require_exact_int(obj, "schemaVersion", "$", &mut errors);

    match obj.get("segments") {
        Some(Value::Array(arr)) => {
            for (idx, item) in arr.iter().enumerate() {
                check_segment(item, &format!("$.segments[{idx}]"), &mut errors);
            }
        }
        Some(_) => errors.push(EdlValidationError::new(
            EdlValidationErrorCode::InvalidFieldType,
            "$.segments",
            "segments must be an array",
        )),
        None => errors.push(EdlValidationError::new(
            EdlValidationErrorCode::MissingField,
            "$.segments",
            "missing required field 'segments'",
        )),
    }

    if let Some(zooms_val) = obj.get("zooms") {
        match zooms_val {
            Value::Array(arr) => {
                for (idx, item) in arr.iter().enumerate() {
                    check_zoom(item, &format!("$.zooms[{idx}]"), &mut errors);
                }
            }
            _ => errors.push(EdlValidationError::new(
                EdlValidationErrorCode::InvalidFieldType,
                "$.zooms",
                "zooms must be an array",
            )),
        }
    }

    errors
}

fn check_segment(val: &Value, path: &str, errors: &mut Vec<EdlValidationError>) {
    let Some(obj) = val.as_object() else {
        errors.push(EdlValidationError::new(
            EdlValidationErrorCode::InvalidFieldType,
            path,
            "segment entry must be an object",
        ));
        return;
    };

    require_string(obj, "id", path, errors);
    require_exact_int(obj, "sourceStartUs", path, errors);
    require_exact_int(obj, "sourceEndUs", path, errors);

    if let Some(status) = require_string(obj, "status", path, errors) {
        if !SchemaLimits::ALLOWED_STATUSES.contains(&status.as_str()) {
            errors.push(EdlValidationError::new(
                EdlValidationErrorCode::InvalidEnumValue,
                format!("{path}.status"),
                format!("invalid status '{status}', expected keep|cut"),
            ));
        }
    }

    if let Some(layout_val) = obj.get("layout") {
        if !layout_val.is_null() {
            match layout_val.as_str() {
                Some(s) if SchemaLimits::ALLOWED_LAYOUTS.contains(&s) => {}
                Some(s) => errors.push(EdlValidationError::new(
                    EdlValidationErrorCode::InvalidEnumValue,
                    format!("{path}.layout"),
                    format!("invalid layout '{s}', expected mac_with_pip|ios_showcase"),
                )),
                None => errors.push(EdlValidationError::new(
                    EdlValidationErrorCode::InvalidFieldType,
                    format!("{path}.layout"),
                    "layout must be a string",
                )),
            }
        }
    }

    if let Some(fade_val) = obj.get("audioFadeUs") {
        if !fade_val.is_null() && !is_strict_int(fade_val) {
            errors.push(EdlValidationError::new(
                EdlValidationErrorCode::InvalidFieldType,
                format!("{path}.audioFadeUs"),
                "audioFadeUs must be an integer (microseconds, no floats or booleans)",
            ));
        }
    }
}

fn check_zoom(val: &Value, path: &str, errors: &mut Vec<EdlValidationError>) {
    let Some(obj) = val.as_object() else {
        errors.push(EdlValidationError::new(
            EdlValidationErrorCode::InvalidFieldType,
            path,
            "zoom entry must be an object",
        ));
        return;
    };

    require_string(obj, "id", path, errors);
    require_exact_int(obj, "sourceStartUs", path, errors);
    require_exact_int(obj, "sourceEndUs", path, errors);
    require_number(obj, "scale", path, errors);

    match obj.get("targetPoint") {
        Some(Value::Object(tp)) => {
            require_number(tp, "x", &format!("{path}.targetPoint"), errors);
            require_number(tp, "y", &format!("{path}.targetPoint"), errors);
        }
        Some(_) => errors.push(EdlValidationError::new(
            EdlValidationErrorCode::InvalidFieldType,
            format!("{path}.targetPoint"),
            "targetPoint must be an object with x and y",
        )),
        None => errors.push(EdlValidationError::new(
            EdlValidationErrorCode::MissingField,
            format!("{path}.targetPoint"),
            "missing required field 'targetPoint'",
        )),
    }

    if let Some(easing_val) = obj.get("easing") {
        match easing_val.as_str() {
            Some(s) if SchemaLimits::ALLOWED_EASINGS.contains(&s) => {}
            Some(s) => errors.push(EdlValidationError::new(
                EdlValidationErrorCode::InvalidEnumValue,
                format!("{path}.easing"),
                format!("invalid easing '{s}', expected spring"),
            )),
            None => errors.push(EdlValidationError::new(
                EdlValidationErrorCode::InvalidFieldType,
                format!("{path}.easing"),
                "easing must be a string",
            )),
        }
    }
}

fn is_strict_int(v: &Value) -> bool {
    match v {
        Value::Number(n) => n.is_i64() || n.is_u64(),
        _ => false,
    }
}

fn require_exact_int(obj: &Map<String, Value>, key: &str, parent: &str, errors: &mut Vec<EdlValidationError>) {
    let path = format!("{parent}.{key}");
    match obj.get(key) {
        None => errors.push(EdlValidationError::new(
            EdlValidationErrorCode::MissingField,
            path,
            format!("missing required integer field '{key}'"),
        )),
        Some(v) if is_strict_int(v) => {}
        Some(_) => errors.push(EdlValidationError::new(
            EdlValidationErrorCode::InvalidFieldType,
            path,
            format!("field '{key}' must be an exact integer (no floats/booleans/strings)"),
        )),
    }
}

fn require_string(
    obj: &Map<String, Value>,
    key: &str,
    parent: &str,
    errors: &mut Vec<EdlValidationError>,
) -> Option<String> {
    let path = format!("{parent}.{key}");
    match obj.get(key) {
        None => {
            errors.push(EdlValidationError::new(
                EdlValidationErrorCode::MissingField,
                path,
                format!("missing required string field '{key}'"),
            ));
            None
        }
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => {
            errors.push(EdlValidationError::new(
                EdlValidationErrorCode::InvalidFieldType,
                path,
                format!("field '{key}' must be a string"),
            ));
            None
        }
    }
}

fn require_number(obj: &Map<String, Value>, key: &str, parent: &str, errors: &mut Vec<EdlValidationError>) {
    let path = format!("{parent}.{key}");
    match obj.get(key) {
        None => errors.push(EdlValidationError::new(
            EdlValidationErrorCode::MissingField,
            path,
            format!("missing required numeric field '{key}'"),
        )),
        Some(Value::Number(n)) if n.as_f64().is_some_and(|x| x.is_finite()) => {}
        Some(_) => errors.push(EdlValidationError::new(
            EdlValidationErrorCode::InvalidFieldType,
            path,
            format!("field '{key}' must be a finite number"),
        )),
    }
}

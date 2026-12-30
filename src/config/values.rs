// The shapes a value of a gates file may have, whatever field holds it.
use crate::js::regex;
use serde_json::Value;

pub(super) fn whole(value: &Value) -> Option<f64> {
    value.as_f64().filter(|number| number.is_finite() && number.fract() == 0.0)
}

pub(super) fn report_chars(value: &Value) -> Option<f64> {
    whole(value).filter(|number| *number > 0.0)
}

pub(super) const REPORT_CHARS_SHAPE: &str = "maxReportChars is a whole number, 1 or more";

pub(super) fn is_pattern(value: Option<&Value>) -> bool {
    value.and_then(Value::as_str).is_some_and(|pattern| regex(pattern).is_ok())
}

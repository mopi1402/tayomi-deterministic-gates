// Whether what a state file holds is the state of a session: a file of another version, or one cut short, is not read.
use crate::js::{is_string_record, string_array};
use serde_json::Value;

fn absent_or(value: Option<&Value>, is: impl Fn(&Value) -> bool) -> bool {
    value.is_none_or(is)
}

fn is_gates_files(value: &Value) -> bool {
    value.as_object().is_some_and(|files| {
        absent_or(files.get("shared"), Value::is_string) && absent_or(files.get("local"), Value::is_string)
    })
}

fn is_waiver(value: &Value) -> bool {
    value.as_object().is_some_and(|waiver| {
        waiver.get("reason").is_some_and(Value::is_string) && waiver.get("report").is_some_and(Value::is_string)
    })
}

fn is_send_backs(value: &Value) -> bool {
    value.as_object().is_some_and(|sent| {
        sent.get("count").is_some_and(Value::is_number)
            && sent.get("waivers").and_then(Value::as_object).is_some_and(|waivers| waivers.values().all(is_waiver))
            && sent.get("reports").is_some_and(is_string_record)
    })
}

fn is_turn_state(value: &Value) -> bool {
    value.as_object().is_some_and(|turn| {
        turn.get("start").is_some_and(Value::is_string)
            && absent_or(turn.get("head"), Value::is_string)
            && absent_or(turn.get("at"), Value::is_number)
            && turn.get("baselines").is_some_and(is_string_record)
            && turn.get("config").is_some_and(is_gates_files)
            && turn.get("checked").is_some_and(Value::is_boolean)
            && absent_or(turn.get("sendBacks"), is_send_backs)
    })
}

fn is_there(value: &Value) -> bool {
    value.as_object().is_some_and(|there| {
        there.get("known").and_then(string_array).is_some() && there.get("made").and_then(string_array).is_some()
    })
}

fn all(value: &Value, is: impl Fn(&Value) -> bool) -> bool {
    value.as_object().is_some_and(|record| record.values().all(is))
}

pub(super) fn is_session_state(value: &Value) -> bool {
    value.as_object().is_some_and(|state| {
        absent_or(state.get("current"), Value::is_string)
            && state.get("turns").is_some_and(|turns| all(turns, is_turn_state))
            && absent_or(state.get("told"), |told| all(told, |list| string_array(list).is_some()))
            && absent_or(state.get("conductTold"), |told| string_array(told).is_some())
            && absent_or(state.get("there"), |there| all(there, is_there))
    })
}

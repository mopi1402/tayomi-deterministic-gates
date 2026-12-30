// A turn as the state file of its session holds it, and back.
use super::{Record, SendBacks, TurnState, Waiver};
use crate::config::GatesFiles;
use serde_json::{Value, json};

fn pairs(value: Option<&Value>) -> Vec<(String, String)> {
    let record = value.and_then(Value::as_object);
    record
        .map(|record| {
            record.iter().map(|(key, value)| (key.clone(), value.as_str().unwrap_or_default().to_string())).collect()
        })
        .unwrap_or_default()
}

fn record_of(pairs: &[(String, String)]) -> Value {
    Value::Object(pairs.iter().map(|(key, value)| (key.clone(), Value::String(value.clone()))).collect())
}

fn text(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_string)
}

pub(super) fn turn_of(value: &Value) -> TurnState {
    let sent = value.get("sendBacks").map(|sent| SendBacks {
        count: sent.get("count").and_then(Value::as_f64).unwrap_or(0.0),
        waivers: sent
            .get("waivers")
            .and_then(Value::as_object)
            .map(|waivers| {
                waivers
                    .iter()
                    .map(|(gate, waiver)| {
                        let field = |name: &str| text(waiver.get(name)).unwrap_or_default();
                        (gate.clone(), Waiver { reason: field("reason"), report: field("report") })
                    })
                    .collect()
            })
            .unwrap_or_default(),
        reports: pairs(sent.get("reports")),
    });
    TurnState {
        start: text(value.get("start")).unwrap_or_default(),
        head: text(value.get("head")),
        at: value.get("at").and_then(Value::as_f64).map(|at| at as i64),
        baselines: pairs(value.get("baselines")),
        config: GatesFiles {
            shared: text(value.get("config").and_then(|config| config.get("shared"))),
            local: text(value.get("config").and_then(|config| config.get("local"))),
        },
        checked: value.get("checked").and_then(Value::as_bool).unwrap_or(false),
        send_backs: sent,
    }
}

fn whole(number: f64) -> Value {
    if number.fract() == 0.0 && number.abs() < 9e15 { json!(number as i64) } else { json!(number) }
}

pub(super) fn turn_value(turn: &TurnState) -> Value {
    let mut value = Record::new();
    value.insert("start".into(), json!(turn.start));
    if let Some(head) = &turn.head {
        value.insert("head".into(), json!(head));
    }
    if let Some(at) = turn.at {
        value.insert("at".into(), json!(at));
    }
    value.insert("baselines".into(), record_of(&turn.baselines));
    let mut config = Record::new();
    if let Some(shared) = &turn.config.shared {
        config.insert("shared".into(), json!(shared));
    }
    if let Some(local) = &turn.config.local {
        config.insert("local".into(), json!(local));
    }
    value.insert("config".into(), Value::Object(config));
    value.insert("checked".into(), json!(turn.checked));
    if let Some(sent) = &turn.send_backs {
        let waivers: Record = sent
            .waivers
            .iter()
            .map(|(gate, waiver)| (gate.clone(), json!({ "reason": waiver.reason, "report": waiver.report })))
            .collect();
        let reports = record_of(&sent.reports);
        value.insert("sendBacks".into(), json!({ "count": whole(sent.count), "waivers": waivers, "reports": reports }));
    }
    Value::Object(value)
}

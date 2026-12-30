// What the engine takes from JavaScript and Node, said again here so that it answers as the gates files written for
// them expect: how a text is trimmed, cut and sorted, how a path is joined, where the temporary folder is.
use regress::Regex;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::io::Read;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub type Res<T> = Result<T, String>;

fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

pub fn trim(text: &str) -> &str {
    text.trim_matches(is_js_space)
}

pub fn trim_end(text: &str) -> &str {
    text.trim_end_matches(is_js_space)
}

/** The length of a text as JavaScript counts it. */
pub fn len16(text: &str) -> usize {
    text.encode_utf16().count()
}

/** The order JavaScript sorts texts in. */
pub fn cmp16(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

pub fn sort16(list: &mut [String]) {
    list.sort_by(|a, b| cmp16(a, b));
}

/** The items, each once, in the order they first come. */
pub fn unique(list: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for item in list {
        if !seen.contains(&item) {
            seen.push(item);
        }
    }
    seen
}

pub fn normalize(path: &str) -> String {
    if path.is_empty() {
        return ".".into();
    }
    let absolute = path.starts_with('/');
    let trailing = path.ends_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|last| *last != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push("..");
                }
            }
            other => parts.push(other),
        }
    }
    let mut joined = parts.join("/");
    if joined.is_empty() {
        return if absolute {
            "/".into()
        } else if trailing {
            "./".into()
        } else {
            ".".into()
        };
    }
    if trailing {
        joined.push('/');
    }
    if absolute { format!("/{joined}") } else { joined }
}

pub fn join(parts: &[&str]) -> String {
    let joined = parts.iter().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join("/");
    if joined.is_empty() { ".".into() } else { normalize(&joined) }
}

pub fn resolve(parts: &[&str]) -> String {
    let mut path = String::new();
    for part in parts.iter().rev().filter(|part| !part.is_empty()) {
        path = if path.is_empty() { (*part).to_string() } else { format!("{part}/{path}") };
        if path.starts_with('/') {
            break;
        }
    }
    if !path.starts_with('/') {
        let cwd = cwd();
        path = if path.is_empty() { cwd } else { format!("{cwd}/{path}") };
    }
    let resolved = normalize(&path);
    if resolved.len() > 1 && resolved.ends_with('/') { resolved[..resolved.len() - 1].to_string() } else { resolved }
}

pub fn cwd() -> String {
    std::env::current_dir().map(|dir| dir.to_string_lossy().into_owned()).unwrap_or_else(|_| "/".into())
}

pub fn dirname(file: &str) -> String {
    match file.rfind('/') {
        None => ".".into(),
        Some(0) => "/".into(),
        Some(at) => file[..at].to_string(),
    }
}

pub fn basename(file: &str) -> &str {
    file.rsplit('/').next().unwrap_or(file)
}

pub fn exists(path: &str) -> bool {
    Path::new(path).exists()
}

pub fn tmpdir() -> String {
    let set = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    let mut path = set("TMPDIR").or_else(|| set("TMP")).or_else(|| set("TEMP")).unwrap_or_else(|| "/tmp".into());
    if path.len() > 1 && path.ends_with('/') {
        path.pop();
    }
    path
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|since| since.as_millis() as i64).unwrap_or(0)
}

/** When a file last changed, in milliseconds, or 0 when it is not there. */
pub fn changed_at(path: &str) -> f64 {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
        .map(|since| since.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

pub fn random_hex(bytes: usize) -> String {
    let mut buffer = vec![0u8; bytes];
    let read = std::fs::File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut buffer));
    if read.is_err() {
        let seed = SystemTime::now().duration_since(UNIX_EPOCH).map(|since| since.as_nanos()).unwrap_or(0);
        let mixed = seed ^ ((std::process::id() as u128) << 64);
        for (at, byte) in buffer.iter_mut().enumerate() {
            *byte = (mixed >> ((at % 16) * 8)) as u8;
        }
    }
    buffer.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn sha16(text: &str) -> String {
    Sha256::digest(text.as_bytes()).iter().take(8).map(|byte| format!("{byte:02x}")).collect()
}

pub fn regex(pattern: &str) -> Res<Regex> {
    Regex::new(pattern).map_err(|error| error.to_string())
}

pub fn regex_flags(pattern: &str, flags: &str) -> Res<Regex> {
    Regex::with_flags(pattern, flags).map_err(|error| error.to_string())
}

pub fn test(pattern: &Regex, text: &str) -> bool {
    pattern.find(text).is_some()
}

pub fn remove_all(pattern: &Regex, text: &str) -> String {
    let mut kept = String::new();
    let mut at = 0;
    for found in pattern.find_iter(text) {
        if found.start() < at {
            continue;
        }
        kept.push_str(&text[at..found.start()]);
        at = found.end();
    }
    kept.push_str(&text[at..]);
    kept
}

pub fn parse_json(text: &str) -> Option<Value> {
    serde_json::from_str(text).ok()
}

pub fn read_json_file(path: &str) -> Option<Value> {
    parse_json(&std::fs::read_to_string(path).ok()?)
}

pub fn string_array(value: &Value) -> Option<Vec<String>> {
    value.as_array()?.iter().map(|entry| entry.as_str().map(str::to_string)).collect()
}

pub fn is_string_record(value: &Value) -> bool {
    value.as_object().is_some_and(|record| record.values().all(Value::is_string))
}

/** The characters JavaScript keeps of a word for a file name: letters, digits, the underscore and the hyphen. */
pub fn word_chars(text: &str) -> String {
    text.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect()
}

// Node's own pattern, from lib/internal/util/inspect.js of Node 24.
const ANSI: &str = r"(?:\u001B\][\s\S]*?(?:\u0007|\u001B\u005C|\u009C))|[\u001B\u009B][[\]()#;?]*(?:\d{1,4}(?:[;:]\d{0,4})*)?[\dA-PR-TZcf-nq-uy=><~]";

pub fn strip_vt(text: &str) -> String {
    if !text.contains('\u{1b}') && !text.contains('\u{9b}') {
        return text.to_string();
    }
    match regex(ANSI) {
        Ok(ansi) => remove_all(&ansi, text),
        Err(_) => text.to_string(),
    }
}

/** A number as JavaScript prints it with one decimal: a tie goes up, where Rust would go to the even digit. */
pub fn to_fixed1(value: f64) -> String {
    let quarters = value * 4.0;
    if quarters.fract() == 0.0 && (value * 2.0).fract() != 0.0 {
        return format!("{:.1}", ((value * 10.0).floor() + 1.0) / 10.0);
    }
    format!("{value:.1}")
}

pub fn round(value: f64) -> i64 {
    (value + 0.5).floor() as i64
}

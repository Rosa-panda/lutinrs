//! `cargo lutinrs mcp`: the operations of [`crate::remote`] as an MCP server on
//! stdin and stdout, so that an AI can use an app the way a person does.
use crate::remote::{Device, Result};
use serde_json::{json, Value};
use std::io::{BufRead, Write};

const GUIDE: &str = "Operates an Android app built with LutinRS. Start with `screen`: it lists the whole page as text, \
including parts scrolled out of view. Controls have stable names such as `rule.save` or `rule.action:2`; `tap` takes a name or the \
visible text. Every operation returns the page after it. `wait` for slow work instead of asking again. System dialogs, file pickers and \
other apps are not part of the page: use the device_* tools for them.";

/// Name, description, properties as (name, type, description), required ones first.
type Tool = (&'static str, &'static str, &'static [(&'static str, &'static str, &'static str)], usize);
const TOOLS: &[Tool] = &[
    ("screen", "Read the current page of the app as text, with the names of its controls.", &[], 0),
    ("tap", "Tap a button, switch, item or list row.", &[
        ("target", "string", "Control name, or text it shows"),
        ("hold", "boolean", "Long press instead"),
    ], 1),
    ("row", "Tap a row of a list by number.", &[
        ("index", "integer", "Row number as listed"),
        ("list", "string", "List name; not needed if the page has one list"),
        ("action", "string", "Name of one of the row's own actions, or `hold` for a long press"),
    ], 1),
    ("rows", "Read rows of a list, also those not shown by `screen`.", &[
        ("from", "integer", "First row number"),
        ("count", "integer", "How many rows, 50 by default"),
        ("containing", "string", "Only rows with this text"),
        ("list", "string", "List name; not needed if the page has one list"),
    ], 1),
    ("type", "Replace the text of a field.", &[
        ("field", "string", "Field name, or its current text or hint"),
        ("text", "string", "New content; may have several lines"),
        ("submit", "boolean", "Press the keyboard's search key afterwards"),
    ], 2),
    ("read", "Read the full text of a field that `screen` shortened.", &[("field", "string", "Field name")], 1),
    ("back", "Go back, like the system gesture.", &[], 0),
    ("wait", "Wait until the page contains a text.", &[
        ("text", "string", "Text to wait for"),
        ("seconds", "integer", "Longest time to wait, 10 by default"),
    ], 1),
    ("scroll", "Scroll a list to a row. Reading and tapping do not need it.", &[
        ("index", "integer", "Row number"),
        ("list", "string", "List name; not needed if the page has one list"),
    ], 1),
    ("touch", "Move a finger over a control marked `pointer`, such as a chart.", &[
        ("target", "string", "Control name"),
        ("points", "string", "`x y` per line, each from 0 to 1 of its size: down, moves, up"),
    ], 2),
    ("drag", "Drag a control marked `drag`.", &[
        ("target", "string", "Control name"),
        ("x", "number", "Distance to the right in widths of the control"),
        ("y", "number", "Distance down in heights of the control"),
    ], 3),
    ("start_app", "Open an app, or bring it back to the front.", &[("package", "string", "Package name; not needed if set already")], 0),
    ("apps", "List running apps that can be operated.", &[], 0),
    ("devices", "List connected devices.", &[], 0),
    ("screenshot", "See the whole device screen as an image.", &[], 0),
    ("device_screen", "Read what any app or system dialog shows, with positions.", &[], 0),
    ("device_tap", "Tap anywhere on the device: give the text, or x and y in screenshot pixels.", &[
        ("text", "string", "Text shown by device_screen"),
        ("x", "integer", "Pixels from the left"),
        ("y", "integer", "Pixels from the top"),
    ], 0),
    ("device_key", "Press a system key.", &[("key", "string", "BACK, HOME, ENTER, WAKEUP, …")], 1),
];

fn tools() -> Value {
    let one = |(name, description, properties, required): &Tool| {
        let shape: serde_json::Map<String, Value> = properties.iter()
            .map(|(name, kind, about)| (name.to_string(), json!({ "type": kind, "description": about }))).collect();
        let required: Vec<&str> = properties[..*required].iter().map(|p| p.0).collect();
        json!({
            "name": name,
            "description": description,
            "inputSchema": { "type": "object", "properties": shape, "required": required },
        })
    };
    TOOLS.iter().map(one).collect()
}

enum Output {
    Text(String),
    Png(Vec<u8>),
}
fn call(device: &mut Device, name: &str, input: &Value) -> Result<Output> {
    // Models send numbers as text and the other way round.
    let get = |key: &str| match &input[key] {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    };
    let or = |key: &str, default: &str| Some(get(key)).filter(|s| !s.is_empty()).unwrap_or(default.into());
    let on = |key: &str| get(key) == "true";
    let done = |()| Output::Text("Done. Use device_screen, screenshot or screen to see the result".into());
    let text = match name {
        "screen" | "back" => device.ask(&[name]),
        "tap" => device.ask(&[if on("hold") { "hold" } else { "tap" }, &get("target")]),
        "row" => device.ask(&["row", &get("list"), &get("index"), &get("action")]),
        "rows" => device.ask(&["rows", &get("list"), &or("from", "0"), &or("count", "50"), &get("containing")]),
        "type" => {
            let typed = device.ask(&["type", &get("field"), &get("text")])?;
            // The field may have been named by its old text, which is gone now.
            if on("submit") { device.ask(&["submit", &get("field")]) } else { Ok(typed) }
        }
        "read" => device.ask(&["read", &get("field")]),
        "wait" => device.ask(&["wait", &or("seconds", "10"), &get("text")]),
        "scroll" => device.ask(&["scroll", &get("list"), &get("index")]),
        "touch" => device.ask(&["touch", &get("target"), get("points").trim()]),
        "drag" => device.ask(&["drag", &get("target"), &get("x"), &get("y")]),
        "start_app" => device.start(Some(get("package")).filter(|p| !p.is_empty())),
        "apps" => device.apps().map(|apps| if apps.is_empty() { "None are running".into() } else { apps.join("\n") }),
        "devices" => device.devices(),
        "screenshot" => return device.screenshot().map(Output::Png),
        "device_screen" => device.device_screen(),
        "device_tap" => {
            let at = |key| get(key).parse::<f64>().map(|n| n as i32).map_err(|_| "Give a text, or both x and y".to_owned());
            return match get("text") {
                text if text.is_empty() => device.device_tap(at("x")?, at("y")?).map(done),
                text => device.device_tap_text(&text).map(done),
            };
        }
        "device_key" => return device.device_key(&get("key")).map(done),
        _ => Err(format!("There is no tool {name:?}")),
    };
    text.map(Output::Text)
}

fn base64(data: &[u8]) -> String {
    const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for part in data.chunks(3) {
        let word = (0..3).fold(0u32, |n, i| n << 8 | *part.get(i).unwrap_or(&0) as u32);
        for i in 0..4 {
            out.push(if i <= part.len() { SET[(word >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// Protocol versions this server speaks, newest first.
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// Serve until the client closes the input.
pub fn serve(mut device: Device) -> std::io::Result<()> {
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        if let Some(answer) = reply(&mut device, &line?) {
            writeln!(out, "{answer}")?;
            out.flush()?;
        }
    }
    Ok(())
}
/// The answer to one line of input, if it needs one.
fn reply(device: &mut Device, line: &str) -> Option<Value> {
    if line.trim().is_empty() {
        return None;
    }
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        // JSON-RPC: a request that cannot be parsed gets a parse error with a null ID.
        let error = json!({ "code": -32700, "message": "Parse error: each line must be one JSON-RPC message" });
        return Some(json!({ "jsonrpc": "2.0", "id": null, "error": error }));
    };
    // Notifications have no ID and get no answer.
    let id = message.get("id").filter(|_| message.get("method").is_some())?;
    let input = &message["params"];
    let result = match message["method"].as_str().unwrap_or("") {
        "initialize" => {
            // Agree to the client's version if known, otherwise offer the newest one.
            let asked = input["protocolVersion"].as_str().unwrap_or("");
            let version = VERSIONS.into_iter().find(|v| *v == asked).unwrap_or(VERSIONS[0]);
            json!({
                "protocolVersion": version,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "lutinrs", "version": env!("CARGO_PKG_VERSION") },
                "instructions": GUIDE,
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools() }),
        "tools/call" => {
            let result = call(device, input["name"].as_str().unwrap_or(""), &input["arguments"]);
            let failed = result.is_err();
            let content = match result {
                Ok(Output::Png(png)) => json!({ "type": "image", "data": base64(&png), "mimeType": "image/png" }),
                Ok(Output::Text(text)) | Err(text) => json!({ "type": "text", "text": text }),
            };
            json!({ "content": [content], "isError": failed })
        }
        other => {
            let error = json!({ "code": -32601, "message": format!("Unknown method {other}") });
            return Some(json!({ "jsonrpc": "2.0", "id": id, "error": error }));
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_json_gets_a_parse_error_and_versions_are_negotiated() {
        let mut device = Device::new(None, None);
        let error = reply(&mut device, "not json").unwrap();
        assert_eq!(error["error"]["code"], -32700);
        assert!(error["id"].is_null());
        assert_eq!(reply(&mut device, ""), None);
        assert_eq!(reply(&mut device, r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#), None);
        let version = |asked: &str| {
            let line = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": asked } });
            reply(&mut Device::new(None, None), &line.to_string()).unwrap()["result"]["protocolVersion"].clone()
        };
        assert_eq!(version("2025-03-26"), "2025-03-26");
        assert_eq!(version("1999-01-01"), VERSIONS[0]);
        let ping = reply(&mut device, r#"{"jsonrpc":"2.0","id":"a","method":"ping"}"#).unwrap();
        assert_eq!(ping, json!({ "jsonrpc": "2.0", "id": "a", "result": {} }));
    }

    #[test]
    fn base64_pads() {
        for (from, to) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg==")] {
            assert_eq!(base64(from.as_bytes()), to);
        }
    }
}

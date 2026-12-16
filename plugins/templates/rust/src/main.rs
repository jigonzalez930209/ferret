//! A Ferret plugin: one JSON-RPC request on stdin, one response on stdout.
use std::io::BufRead;
use std::path::Path;

use serde_json::{Value, json};

fn shout(paths: &[Value]) -> Result<Value, String> {
    let mut made = Vec::new();
    for p in paths.iter().filter_map(Value::as_str) {
        let path = Path::new(p);
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("txt");
        let target = path.with_file_name(format!("{stem}.upper.{ext}"));
        std::fs::write(&target, text.to_uppercase()).map_err(|e| e.to_string())?;
        made.push(target.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned());
    }
    Ok(json!({"message": format!("Made {}", made.join(", ")), "refresh": true}))
}

fn handle(request: &Value) -> Result<Value, String> {
    let params = &request["params"];
    match request["method"].as_str() {
        Some("action/run") if params["action"] == "shout" => {
            shout(params["paths"].as_array().map(Vec::as_slice).unwrap_or_default())
        }
        Some("preview/render") => {
            let path = params["path"].as_str().ok_or("missing path")?;
            let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
            Ok(json!({"text": text.chars().take(20_000).collect::<String>()}))
        }
        Some("widget/render") => Ok(json!({"message": "Hello", "text": "from a Rust plugin"})),
        other => Err(format!("unknown request: {other:?}")),
    }
}

fn main() {
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    let request: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
    let reply = match handle(&request) {
        Ok(result) => json!({"jsonrpc": "2.0", "id": request["id"], "result": result}),
        Err(message) => json!({"jsonrpc": "2.0", "id": request["id"], "error": {"code": 1, "message": message}}),
    };
    println!("{reply}");
}

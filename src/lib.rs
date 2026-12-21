//! Device features exposed to the pages shown by the browser (src/main.rs).
pub mod escpos;
pub mod files;
#[cfg(unix)]
pub mod serial;
pub mod transport;

use base64::Engine;
use serde_json::{json, Value};
use std::{collections::HashMap, time::{Duration, Instant}};

/// Printer API: {method: "get" | "print" | "test" | "printNetwork", args}
pub fn printer_call(body: &Value) -> Result<Value, String> {
    let args = &body["args"];
    let content = || args["content"].as_str().ok_or("missing content".to_string());
    match body["method"].as_str().unwrap_or("") {
        "get" => Ok(Value::Array(transport::list())),
        "print" | "test" => {
            let addr = args["index"].as_str().ok_or("missing index")?;
            transport::send(addr, &escpos::parse(content()?)?)?;
            Ok(Value::Null)
        }
        "printNetwork" => {
            let host = args["host"].as_str().ok_or("missing host")?;
            let port = args["port"].as_u64().or_else(|| args["port"].as_str()?.parse().ok()).ok_or("bad port")?;
            transport::send_network(host, port as u16, &escpos::parse(content()?)?)?;
            Ok(Value::Null)
        }
        m => Err(format!("unknown method {m}")),
    }
}

/// Serial API: {method: "list" | "write", args: {port?, baud?, data (base64)}}
#[cfg(unix)]
pub fn serial_call(body: &Value) -> Result<Value, String> {
    let args = &body["args"];
    match body["method"].as_str().unwrap_or("") {
        "list" => Ok(json!(serial::list())),
        "write" => {
            let data = base64::engine::general_purpose::STANDARD
                .decode(args["data"].as_str().ok_or("missing data")?).map_err(|e| e.to_string())?;
            serial::open(&serial_path(args["port"].as_str())?, args["baud"].as_u64())?.write(&data)?;
            Ok(json!(data.len()))
        }
        m => Err(format!("unknown method {m}")),
    }
}
// ponytail: no serial on Windows yet; add a COMx backend (serialport crate) when a Windows kiosk needs it
#[cfg(not(unix))]
pub fn serial_call(_: &Value) -> Result<Value, String> { Err("serial port not supported on this OS yet".into()) }

#[cfg(unix)]
pub fn serial_path(asked: Option<&str>) -> Result<String, String> {
    asked.filter(|s| !s.is_empty()).map(String::from)
        .or_else(|| serial::list().into_iter().next())
        .ok_or("no serial port found (is the adapter plugged?)".into())
}

/// Printer list with a grace period: a printer that vanishes stays listed for GRACE, because the on-board hub of some
/// tablets drops ports for a few seconds at a time and the page would otherwise blink.
#[derive(Default)]
pub struct PrinterWatch { seen: HashMap<String, (Value, Instant)>, last: Option<String> }

impl PrinterWatch {
    const GRACE: Duration = Duration::from_secs(8);

    /// Feed a fresh scan; returns the JSON list when it differs from the last one returned.
    pub fn update(&mut self, list: Vec<Value>) -> Option<String> {
        let now = Instant::now();
        for p in list {
            let addr = p["address"].as_str().unwrap_or("").to_string();
            // when the device could not be opened the name falls back to "USB vid:pid": keep the real name seen before
            let keep_old = p["name"].as_str().map_or(false, |n| n.starts_with("USB "))
                && self.seen.get(&addr).map_or(false, |(o, _)| !o["name"].as_str().unwrap_or("USB ").starts_with("USB "));
            let v = if keep_old { self.seen[&addr].0.clone() } else { p };
            self.seen.insert(addr, (v, now));
        }
        self.seen.retain(|_, (_, t)| now.duration_since(*t) < Self::GRACE);
        let mut out: Vec<(&String, &Value)> = self.seen.iter().map(|(k, (v, _))| (k, v)).collect();
        out.sort_by(|a, b| a.0.cmp(b.0));
        let json = Value::Array(out.into_iter().map(|(_, v)| v.clone()).collect()).to_string();
        if self.last.as_deref() == Some(json.as_str()) { return None; }
        self.last = Some(json.clone());
        Some(json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printer_watch_reports_changes_only_and_keeps_real_names() {
        let mut w = PrinterWatch::default();
        let p = |n: &str| json!({"name": n, "address": "usb:0416:5011"});
        assert!(w.update(vec![p("POS-80")]).unwrap().contains("POS-80"));
        assert_eq!(w.update(vec![p("POS-80")]), None, "same list twice = no event");
        assert_eq!(w.update(vec![p("USB 0416:5011")]), None, "fallback name must not replace the real one");
        assert_eq!(w.update(vec![]), None, "a vanished printer stays during the grace period");
    }
}

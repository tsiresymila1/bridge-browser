//! WebFS for the embedded browser (same methods and answers as the old Flutter FileService).
//! A remote page must not get the whole disk: every path is taken relative to one root folder ("/a/b.txt" and "a/b.txt"
//! are both <root>/a/b.txt, ".." is refused). Files the user chose in the native picker (WebFS.pick) may also be read.
use base64::Engine;
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fs,
    path::{Component, Path, PathBuf},
    time::UNIX_EPOCH,
};

/// <data dir>/bridge-browser (config.json lives here too).
pub fn app_data_dir() -> PathBuf {
    let env = |k| std::env::var_os(k).map(PathBuf::from);
    let home = env("HOME").unwrap_or_else(|| ".".into());
    let base = if cfg!(windows) { env("APPDATA").unwrap_or(home) }
        else if cfg!(target_os = "macos") { home.join("Library/Application Support") }
        else { env("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share")) };
    base.join("bridge-browser")
}

/// <app data dir>/files, or $BRIDGE_FILES_ROOT.
pub fn default_root() -> PathBuf {
    if let Ok(r) = std::env::var("BRIDGE_FILES_ROOT") { return r.into(); }
    app_data_dir().join("files")
}

fn resolve(root: &Path, path: &str) -> Result<PathBuf, String> {
    let mut out = root.to_path_buf();
    for c in Path::new(path).components() {
        match c {
            Component::Normal(p) => out.push(p),
            Component::RootDir | Component::CurDir => {}
            _ => return Err(format!("path not allowed: {path}")),
        }
    }
    Ok(out)
}

pub fn file_call(root: &Path, picked: &HashSet<String>, body: &Value) -> Result<Value, String> {
    let args = &body["args"];
    let path = args["path"].as_str().ok_or("missing path")?;
    let method = body["method"].as_str().unwrap_or("");
    // a file the user picked is readable where it is; everything else lives under root
    let p = if picked.contains(path) && matches!(method, "read" | "readBinary" | "exists" | "stat") { PathBuf::from(path) } else { resolve(root, path)? };
    let e = |e: std::io::Error| format!("{method} {path}: {e}");
    let parent = |p: &Path| p.parent().map_or(Ok(()), fs::create_dir_all);
    Ok(match method {
        "read" => if p.is_file() { json!(fs::read_to_string(&p).map_err(e)?) } else { Value::Null },
        "readBinary" => json!(base64::engine::general_purpose::STANDARD.encode(fs::read(&p).map_err(e)?)),
        "write" => {
            parent(&p).map_err(e)?;
            fs::write(&p, args["content"].as_str().unwrap_or("")).map_err(e)?;
            json!(true)
        }
        "writeBinary" => {
            let bytes = base64::engine::general_purpose::STANDARD.decode(args["content"].as_str().unwrap_or("")).map_err(|x| x.to_string())?;
            parent(&p).map_err(e)?;
            fs::write(&p, bytes).map_err(e)?;
            json!(true)
        }
        "delete" | "deleteFile" => { if p.is_file() { fs::remove_file(&p).map_err(e)?; } json!(true) }
        "createDir" => { fs::create_dir_all(&p).map_err(e)?; json!(true) }
        "deleteDir" => { if p.is_dir() { fs::remove_dir_all(&p).map_err(e)?; } json!(true) }
        "exists" => json!(p.exists()),
        "stat" => {
            let m = fs::metadata(&p).map_err(e)?;
            let modified = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64);
            json!({"size": m.len(), "modified": modified, "isDir": m.is_dir()})
        }
        "rename" => {
            let to = resolve(root, args["newPath"].as_str().ok_or("missing newPath")?)?;
            if p.exists() { parent(&to).map_err(e)?; fs::rename(&p, &to).map_err(e)?; }
            json!(true)
        }
        "list" => {
            if !p.is_dir() { return Ok(json!([])); }
            let mut v: Vec<Value> = fs::read_dir(&p).map_err(e)?.flatten().map(|d| {
                let name = d.file_name().to_string_lossy().into_owned();
                json!({"path": format!("{}/{name}", path.trim_end_matches('/')), "name": name, "isDir": d.path().is_dir()})
            }).collect();
            v.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
            json!(v)
        }
        m => return Err(format!("unknown method {m}")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_stay_under_root() {
        let root = std::env::temp_dir().join(format!("bridge-files-{}", std::process::id()));
        let none = HashSet::new();
        let call = |m: &str, a: Value| file_call(&root, &none, &json!({"method": m, "args": a}));
        assert_eq!(call("write", json!({"path": "/a/b.txt", "content": "hé"})).unwrap(), json!(true));
        assert_eq!(call("read", json!({"path": "a/b.txt"})).unwrap(), json!("hé"));
        assert_eq!(call("writeBinary", json!({"path": "a/c.bin", "content": "AP8="})).unwrap(), json!(true));
        assert_eq!(call("readBinary", json!({"path": "a/c.bin"})).unwrap(), json!("AP8="));
        assert_eq!(call("list", json!({"path": "a"})).unwrap()[0]["path"], json!("a/b.txt"));
        call("rename", json!({"path": "a/b.txt", "newPath": "a/d.txt"})).unwrap();
        assert_eq!(call("exists", json!({"path": "a/d.txt"})).unwrap(), json!(true));
        assert_eq!(call("read", json!({"path": "missing"})).unwrap(), Value::Null);
        for bad in ["../x", "a/../../x"] { assert!(call("write", json!({"path": bad, "content": ""})).is_err(), "{bad}"); }
        assert!(call("rename", json!({"path": "a/d.txt", "newPath": "../../etc/x"})).is_err());
        // a picked file is readable outside root, never writable
        let picked = HashSet::from([root.join("a/d.txt").to_string_lossy().into_owned()]);
        let outside = picked.iter().next().unwrap().clone();
        assert!(file_call(&root, &picked, &json!({"method": "read", "args": {"path": outside}})).is_ok());
        call("deleteDir", json!({"path": "/"})).unwrap();
        assert!(!root.exists());
    }
}

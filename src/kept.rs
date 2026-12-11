//! Copies kept in the data directory of what a platform's tool last said:
//! one JSON document per file under a schema, read whole and written whole.
//! A view reads them and runs no tool, and says when each was read.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use pk_cli_core::CliError;
use serde_json::Value;

pub fn read_json(path: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// A kept copy that cannot be used, and how to get one that can.
pub fn unusable(path: &Path, why: impl std::fmt::Display, again: &str) -> String {
    format!("{}: {why}; {again}", path.display())
}

/// Why a kept copy was not read.
#[derive(Debug, PartialEq)]
pub enum Fault {
    /// The file could not be read now; what it holds is not known.
    Unread(String),
    /// It was read, and this version cannot use it.
    Unusable(String),
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Fault::Unread(why) | Fault::Unusable(why) => f.write_str(why),
        }
    }
}

impl From<Fault> for String {
    fn from(f: Fault) -> String {
        f.to_string()
    }
}

/// The copy at `path`, whose schema (at the JSON pointer `at`) must be
/// `want`. `None` when nothing was kept yet; a fault when the copy is there
/// and cannot be used, so it is not taken for never read.
pub fn read(path: &Path, at: &str, want: &str, again: &str) -> Result<Option<Value>, Fault> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(Fault::Unread(format!("{}: {e}", path.display()))),
    };
    let v: Value =
        serde_json::from_slice(&bytes).map_err(|e| Fault::Unusable(unusable(path, e, again)))?;
    let found = v.pointer(at).unwrap_or(&Value::Null);
    if found != want {
        let why = format!("schema {found}, expected {want}");
        return Err(Fault::Unusable(unusable(path, why, again)));
    }
    Ok(Some(v))
}

/// Write a kept copy whole or not at all. The temporary file's name is this
/// call's own, so two writers never share one.
pub fn write(path: &Path, v: &Value) -> Result<(), CliError> {
    static N: AtomicU64 = AtomicU64::new(0);
    let failed = |e: &dyn std::fmt::Display| CliError::Other(format!("{}: {e}", path.display()));
    let bytes = serde_json::to_vec_pretty(v).map_err(|e| failed(&e))?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("kept.json");
    let tmp = path.with_file_name(format!(
        ".{name}.{}-{}.tmp",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&tmp, bytes)
        .and_then(|_| std::fs::rename(&tmp, path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            failed(&e)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn writers_of_one_copy_never_share_a_temporary_file() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("copy.json");
        std::thread::scope(|s| {
            for n in 0..8 {
                let path = &path;
                s.spawn(move || {
                    for _ in 0..20 {
                        write(path, &json!({"n": n, "pad": "x".repeat(4096)})).unwrap();
                    }
                });
            }
        });
        assert!(read_json(&path).unwrap()["n"].is_i64());
        assert_eq!(
            std::fs::read_dir(d.path()).unwrap().count(),
            1,
            "nothing left behind"
        );
    }

    #[test]
    fn only_a_copy_under_the_wanted_schema_is_read() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("copy.json");
        assert_eq!(read(&path, "/schema", "x/v1", "again"), Ok(None));
        for text in ["", "{\"schema\": ", "{}", r#"{"schema": "x/v2"}"#] {
            std::fs::write(&path, text).unwrap();
            let e = read(&path, "/schema", "x/v1", "read it again").expect_err(text);
            assert!(
                matches!(&e, Fault::Unusable(why) if why.ends_with("; read it again")),
                "{e}"
            );
        }
        let e = read(d.path(), "/schema", "x/v1", "again").unwrap_err();
        assert!(
            matches!(e, Fault::Unread(_)),
            "a folder, not a bad copy: {e}"
        );
        std::fs::write(&path, r#"{"doc": {"schema": "x/v1"}}"#).unwrap();
        assert!(read(&path, "/doc/schema", "x/v1", "again")
            .unwrap()
            .is_some());
    }
}

//! The account's direct-message threads, read by the snapshot when the
//! phone copy carries them (`phone_messages`) and kept as one file per
//! platform: each thread's name, time and last message, newest first.
//! `pixoo community messages` gives only the last message of each thread,
//! and does not say whose it is. Other people's words: shown as text.
//! The person's user id is not kept.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::inbox::LOCK_WAIT;
use crate::kept::{self, Fault};
use crate::platforms::Cli;
use crate::runner::{self, PlatformLock};
use crate::store::now;

pub const SCHEMA: &str = "creator-portal-messages/v1";
const MESSAGES: &str = "pixoo-community-messages/v1";
const AGAIN: &str = "the next snapshot reads them again";

fn path(data: &Path, platform: &str) -> PathBuf {
    data.join("messages")
        .join(format!("{}.json", runner::safe_name(platform)))
}

/// What is kept for `platform`, if anything.
pub fn kept(data: &Path, platform: &str) -> Result<Option<Value>, Fault> {
    kept::read(&path(data, platform), "/schema", SCHEMA, AGAIN)
}

/// The fields of a messages document the portal keeps.
pub fn shape(doc: &Value, at: &str) -> Value {
    let threads: Vec<Value> = doc["threads"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| {
            json!({
                "name": t["name"].as_str(),
                "date": t["date"].as_str(),
                "last_message": t["last_message"].as_str().unwrap_or(""),
            })
        })
        .collect();
    json!({
        "schema": SCHEMA,
        "read_at": at,
        "threads": threads,
        "total": doc["total"].as_u64(),
        "truncated": doc["truncated"].as_bool().unwrap_or(false),
    })
}

/// The kept file, when there is one.
pub fn kept_file(data: &Path, platform: &str) -> Option<PathBuf> {
    Some(path(data, platform)).filter(|p| p.exists())
}

/// Delete what is kept: run by each snapshot while `phone_messages` is off,
/// so the threads do not outlive the switch. A delete that fails is a
/// warning, so the owner is not told they are gone when they are not.
pub fn forget(data: &Path, platform: &str) -> Option<String> {
    let file = path(data, platform);
    match std::fs::remove_file(&file) {
        Ok(()) => None,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => Some(format!(
            "messages: the kept threads could not be deleted ({}: {e})",
            file.display()
        )),
    }
}

/// Read the threads with the platform's tool, under its lock, and keep
/// them in place of the last copy. A read or write that fails is one
/// warning, and the last copy stays.
pub fn read(cli: &Cli, data: &Path) -> Vec<String> {
    let got = match PlatformLock::acquire(data, &cli.cfg.name, LOCK_WAIT) {
        Ok(Some(_lock)) => cli.pixoo_doc("messages", MESSAGES),
        Ok(None) => return vec!["messages: another of the portal's calls on this platform is running; the next snapshot reads them".into()],
        Err(e) => return vec![format!("messages: {e}")],
    };
    let doc = match got {
        Ok(v) if v["threads"].is_array() => shape(&v, &now()),
        Ok(_) => {
            return vec!["messages: the document holds no threads; the last copy stays".into()]
        }
        Err(p) => return vec![format!("messages: {}", p.detail)],
    };
    let file = path(data, &cli.cfg.name);
    let written = file
        .parent()
        .map_or(Ok(()), crate::paths::ensure_private_dir)
        .and_then(|()| kept::write(&file, &doc));
    match written {
        Ok(()) => Vec::new(),
        Err(e) => vec![format!("messages: not kept: {e}")],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_delete_that_fails_is_said() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(
            forget(d.path(), "divoom"),
            None,
            "nothing kept is nothing to say"
        );
        std::fs::create_dir_all(path(d.path(), "divoom").join("inside")).unwrap();
        assert!(forget(d.path(), "divoom")
            .unwrap()
            .contains("could not be deleted"));
    }

    #[test]
    fn a_thread_keeps_its_name_time_and_last_message_and_no_id() {
        let v = shape(
            &json!({"schema": MESSAGES, "total": 3, "truncated": true, "threads": [
                {"user_id": 900001, "name": "Commenter A", "date": "2026-12-10T12:00:00Z", "last_message": "Lovely work"},
                {"user_id": 900002, "name": null, "date": null, "last_message": "Hi"}]}),
            "2026-12-10T13:00:00Z",
        );
        assert_eq!(v["threads"][0]["name"], "Commenter A");
        assert!(v["threads"][1]["name"].is_null());
        assert_eq!(v["truncated"], true);
        assert!(!v.to_string().contains("900001"), "no user id");
    }
}

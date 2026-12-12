//! The account's own standing on a platform whose tool reports it, read by
//! the snapshot and kept as one file per platform: today `pixoo community
//! rewards` (level, points, experience, today's missions) and `contest` (the
//! gallery's running contest and Divoom's announcements).
//!
//! Only named fields are kept, so nothing the tool adds later (an id, a
//! name) reaches the store or the phone copy unseen. Each part carries the
//! time it was read; a part whose read fails keeps its last copy and age.

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::extra::Pace;
use crate::kept::{self, Fault};
use crate::platforms::Cli;
use crate::runner;
use crate::store::now;

pub const SCHEMA: &str = "creator-portal-account/v1";
const REWARDS: &str = "pixoo-community-rewards/v1";
const CONTEST: &str = "pixoo-community-contest/v1";
/// At most this many of Divoom's announcements are kept, newest first.
const ANNOUNCEMENTS: usize = 10;
const AGAIN: &str = "the next snapshot reads it again";

fn path(data: &Path, platform: &str) -> PathBuf {
    data.join("account")
        .join(format!("{}.json", runner::safe_name(platform)))
}

/// What is kept for `platform`, if anything.
pub fn kept(data: &Path, platform: &str) -> Result<Option<Value>, Fault> {
    kept::read(&path(data, platform), "/schema", SCHEMA, AGAIN)
}

/// Every platform's kept standing, by platform; a copy that cannot be read
/// is left out (the snapshot's own result says why).
pub fn all(data: &Path, platforms: &[String]) -> Map<String, Value> {
    platforms
        .iter()
        .filter_map(|p| Some((p.clone(), kept(data, p).ok()??)))
        .collect()
}

fn n(v: &Value) -> Value {
    match v.as_i64() {
        Some(x) => json!(x),
        None => Value::Null,
    }
}

fn text(v: &Value) -> Value {
    match v.as_str() {
        Some(s) => json!(s),
        None => Value::Null,
    }
}

/// The fields of a rewards document the portal shows.
pub fn rewards(doc: &Value, at: &str) -> Value {
    let missions: Vec<Value> = doc["missions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| {
            json!({
                "name": text(&m["name"]),
                "done": m["done"].as_bool(),
                "experience": n(&m["experience"]),
                "per_day": n(&m["per_day"]),
            })
        })
        .collect();
    json!({
        "read_at": at,
        "level": n(&doc["level"]),
        "tier": text(&doc["tier"]),
        "points": n(&doc["points"]),
        "experience_to_next_level": n(&doc["experience_to_next_level"]),
        "next_level_experience": n(&doc["next_level_experience"]),
        "missions": missions,
    })
}

/// An address on the web the page may link to, or null.
fn web_address(v: &Value) -> Value {
    match v.as_str() {
        Some(u) if u.starts_with("https://") && !u.contains(char::is_whitespace) => json!(u),
        _ => Value::Null,
    }
}

/// The fields of a contest document the portal shows.
pub fn contest(doc: &Value, at: &str) -> Value {
    let news: Vec<Value> = doc["announcements"]
        .as_array()
        .into_iter()
        .flatten()
        .take(ANNOUNCEMENTS)
        .map(|a| {
            json!({
                "title": text(&a["title"]),
                "date": text(&a["date"]),
                "url": web_address(&a["url"]),
                "pinned": a["pinned"].as_bool(),
            })
        })
        .collect();
    json!({
        "read_at": at,
        "running": doc["key"].is_string(),
        "key": text(&doc["key"]),
        "entry_title_prefix": text(&doc["entry_title_prefix"]),
        "entries": n(&doc["entries"]),
        "artists": n(&doc["artists"]),
        "announcements": news,
    })
}

/// The fields without which a document says nothing: a tool that renamed
/// them under the same schema would otherwise replace a good copy with
/// dashes marked as just read.
fn holds(key: &str, doc: &Value) -> bool {
    match key {
        "rewards" => doc.get("level").is_some_and(|v| !v.is_null()),
        _ => doc.get("key").is_some() && doc.get("announcements").is_some_and(Value::is_array),
    }
}

/// Read each part with the platform's tool, at `pace`, and keep what was
/// read over the last copy. Never fails the platform: each part that could
/// not be read, and a copy that could not be kept, is a warning, and the
/// last copy stays with its reading time.
pub fn read(cli: &Cli, data: &Path, pace: &mut Pace) {
    let platform = cli.cfg.name.clone();
    let file = path(data, &platform);
    let mut doc = match kept(data, &platform) {
        Ok(Some(v)) => v,
        Ok(None) => json!({"schema": SCHEMA}),
        // A newer portal's copy, or a damaged one: moved aside, not lost.
        Err(Fault::Unusable(why)) => {
            let stamp = now().replace([':', '-'], "");
            let aside = file.with_extension(format!("set-aside-{stamp}.json"));
            if let Err(e) = std::fs::rename(&file, &aside) {
                return pace.warnings.push(format!("account: {why}; it could not be set aside ({e}), so nothing was written over it"));
            }
            pace.warnings
                .push(format!("account: {why}; set aside as {}", aside.display()));
            json!({"schema": SCHEMA})
        }
        Err(Fault::Unread(why)) => return pace.warnings.push(format!("account: {why}")),
    };
    // `rewards` asks for the profile and the missions; `contest` for the
    // contest, its entries and the announcements.
    for (key, want, requests, shape) in [
        ("rewards", REWARDS, 2, rewards as fn(&Value, &str) -> Value),
        ("contest", CONTEST, 3, contest),
    ] {
        let what = format!("account {key}");
        match pace.ask(&what, requests, || cli.pixoo_doc(key, &[], want)) {
            Some(v) if holds(key, &v) => doc[key] = shape(&v, &now()),
            Some(_) => pace.warnings.push(format!(
                "account {key}: the document holds none of the fields read; the last copy stays"
            )),
            None => {}
        }
    }
    let kept = file
        .parent()
        .map_or(Ok(()), crate::paths::ensure_private_dir)
        .and_then(|()| kept::write(&file, &doc));
    if let Err(e) = kept {
        pace.warnings.push(format!("account: not kept: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: &str = "2026-12-10T12:00:00Z";

    #[test]
    fn only_the_named_fields_are_kept() {
        let r = rewards(
            &json!({"schema": REWARDS, "level": 7, "tier": "Silver", "points": 120, "user_id": 900001,
                    "experience_to_next_level": 40, "next_level_experience": 300,
                    "missions": [{"key": "like", "name": "Like a post", "done": true, "experience": 5, "per_day": 3}]}),
            AT,
        );
        assert_eq!(r["level"], 7);
        assert_eq!(r["missions"][0]["name"], "Like a post");
        assert!(r.get("user_id").is_none());
        assert!(r["missions"][0].get("key").is_none());

        let c = contest(
            &json!({"schema": CONTEST, "key": "EXAMPLE", "entry_title_prefix": "EXAMPLE+", "entries": 12, "artists": 9,
                    "announcements": [{"forum_id": 900002, "title": "Winners", "date": "2026-12-01", "url": "https://divoom.example/a", "pinned": true},
                                      {"forum_id": 900003, "title": "Odd", "date": null, "url": "javascript:alert(1)", "pinned": false}]}),
            AT,
        );
        assert_eq!(c["running"], true);
        assert_eq!(c["announcements"][0]["url"], "https://divoom.example/a");
        assert!(c["announcements"][0].get("forum_id").is_none());
        assert!(
            c["announcements"][1]["url"].is_null(),
            "only https addresses"
        );
    }

    #[test]
    fn unreported_is_null_not_zero() {
        let r = rewards(&json!({"schema": REWARDS}), AT);
        assert!(r["level"].is_null() && r["points"].is_null());
        let c = contest(&json!({"schema": CONTEST, "key": null}), AT);
        assert_eq!(c["running"], false);
        assert!(c["entries"].is_null());
    }

    #[test]
    fn a_document_without_its_fields_is_not_a_reading() {
        assert!(holds("rewards", &json!({"level": 3})));
        assert!(!holds("rewards", &json!({"lvl": 3})));
        assert!(holds("contest", &json!({"key": null, "announcements": []})));
        assert!(!holds("contest", &json!({"announcements": []})));
    }

    #[test]
    fn all_skips_what_was_never_kept() {
        let d = tempfile::tempdir().unwrap();
        assert!(all(d.path(), &["divoom".into()]).is_empty());
        let file = path(d.path(), "divoom");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        kept::write(
            &file,
            &json!({"schema": SCHEMA, "rewards": rewards(&json!({"level": 3}), AT)}),
        )
        .unwrap();
        assert_eq!(
            all(d.path(), &["divoom".into()])["divoom"]["rewards"]["level"],
            3
        );
    }
}

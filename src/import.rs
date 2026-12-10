//! A watcher's counts log, imported into the store: JSON lines of
//! `{"v": 1, "at", "followers", "posts": [{"id", "title", "posted",
//! "likes", "comments", "views"}]}`. Each line becomes that hour's counts,
//! kept only where the store has none for the post and hour, so the log and
//! the portal's own snapshots never count an hour twice. The import resumes
//! where it stopped; a line still being written (no newline yet) waits for
//! the next run, and a line that does not parse is skipped.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use pk_cli_core::CliError;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use serde_json::Value;

use crate::store::{hour_of, now, sql, Store};

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Imported {
    pub path: String,
    pub lines: usize,
    pub skipped: usize,
    pub counts: usize,
}

fn id(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn n(v: &Value) -> Option<i64> {
    v.as_i64().filter(|x| *x >= 0)
}

/// The `at` of the log's newest complete line that parses, read from the
/// file's last 256 KiB. `None` when the file is missing or holds no such
/// line there.
pub fn last_at(path: &Path) -> Option<jiff::Timestamp> {
    const TAIL: u64 = 256 * 1024;
    let mut f = std::fs::File::open(path).ok()?;
    let size = f.metadata().ok()?.len();
    let start = size.saturating_sub(TAIL);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);
    let mut lines: Vec<&str> = text.split('\n').collect();
    // The last piece has no newline yet (still being written, or empty).
    lines.pop();
    if start > 0 && !lines.is_empty() {
        // The first piece began mid-line.
        lines.remove(0);
    }
    lines.iter().rev().find_map(|l| {
        let v: Value = serde_json::from_str(l).ok()?;
        (v.get("v")?.as_i64()? == 1).then_some(())?;
        v.get("at")?.as_str()?.parse().ok()
    })
}

pub fn counts_log(store: &mut Store, path: &Path, platform: &str) -> Result<Imported, CliError> {
    let key = path.display().to_string();
    let mut out = Imported {
        path: key.clone(),
        ..Default::default()
    };
    let mut f = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(CliError::Other(format!("cannot read {key}: {e}"))),
    };
    let size = f
        .metadata()
        .map_err(|e| CliError::Other(format!("{key}: {e}")))?
        .len();
    let done: Option<(i64, i64)> = store
        .conn
        .query_row(
            "SELECT offset, size FROM imports WHERE path = ?1",
            params![key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(sql)?;
    // A log that shrank was replaced: read it from the start.
    let start = match done {
        Some((offset, _)) if (offset as u64) <= size => offset as u64,
        _ => 0,
    };
    if start == size {
        return Ok(out);
    }
    f.seek(SeekFrom::Start(start))
        .map_err(|e| CliError::Other(format!("{key}: {e}")))?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf)
        .map_err(|e| CliError::Other(format!("{key}: {e}")))?;
    let Some(end) = buf.iter().rposition(|b| *b == b'\n') else {
        return Ok(out);
    };
    let complete = &buf[..=end];

    // A platform with one known account gets the counts under its id, so a
    // log line and a snapshot in the same hour land on the same row.
    let account: String = store
        .conn
        .query_row(
            "SELECT CASE WHEN COUNT(*) = 1 THEN MAX(id) ELSE '' END FROM accounts WHERE platform = ?1",
            params![platform],
            |r| r.get(0),
        )
        .map_err(sql)?;

    let tx = store.conn.transaction().map_err(sql)?;
    for line in complete
        .split(|b| *b == b'\n')
        .filter(|l| !l.iter().all(u8::is_ascii_whitespace))
    {
        let parsed: Option<Value> = serde_json::from_slice(line).ok();
        let Some(v) = parsed.filter(|v| v["v"].as_i64() == Some(1)) else {
            out.skipped += 1;
            continue;
        };
        let Some(t) = v["at"]
            .as_str()
            .and_then(|t| t.parse::<jiff::Timestamp>().ok())
        else {
            out.skipped += 1;
            continue;
        };
        let (hour, at) = (hour_of(t), crate::store::stamp(t));
        out.lines += 1;
        if let Some(followers) = n(&v["followers"]) {
            tx.execute(
                "INSERT OR IGNORE INTO account_counts (platform, account_id, hour, at, followers) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![platform, account, hour, at, followers],
            )
            .map_err(sql)?;
        }
        for p in v["posts"].as_array().into_iter().flatten() {
            let Some(post) = id(&p["id"]) else { continue };
            tx.execute(
                "INSERT OR IGNORE INTO posts (platform, id, title, published_at, first_seen, last_seen) VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                params![platform, post, p["title"].as_str(), p["posted"].as_str(), at],
            )
            .map_err(sql)?;
            out.counts += tx
                .execute(
                    "INSERT OR IGNORE INTO counts (platform, post_id, hour, at, views, likes, comments) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![platform, post, hour, at, n(&p["views"]), n(&p["likes"]), n(&p["comments"])],
                )
                .map_err(sql)?;
        }
    }
    tx.execute(
        "INSERT INTO imports (path, offset, size, at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (path) DO UPDATE SET offset = excluded.offset, size = excluded.size, at = excluded.at",
        params![key, (start + end as u64 + 1) as i64, size as i64, now()],
    )
    .map_err(sql)?;
    tx.commit().map_err(sql)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(s: &Store, q: &str) -> i64 {
        s.conn.query_row(q, [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn a_log_is_imported_once_and_resumed_after_its_last_full_line() {
        let d = tempfile::tempdir().unwrap();
        let mut s = Store::open(&d.path().join("data")).unwrap();
        let log = d.path().join("stats.jsonl");
        let line = |at: &str, views: u32| {
            format!(
                r#"{{"v": 1, "at": "{at}", "followers": 7, "posts": [{{"id": 900002, "title": "Snowy Harbour", "posted": "2026-11-20T16:00:00Z", "likes": 3, "comments": 0, "views": {views}}}]}}"#
            )
        };
        std::fs::write(
            &log,
            format!(
                "{}\nnot json\n{}",
                line("2026-12-10T05:32:00Z", 10),
                &line("2026-12-10T06:31:00Z", 20)[..40]
            ),
        )
        .unwrap();
        let r = counts_log(&mut s, &log, "divoom").unwrap();
        assert_eq!(
            (r.lines, r.skipped, r.counts),
            (1, 1, 1),
            "the torn last line waits"
        );
        std::fs::write(
            &log,
            format!(
                "{}\nnot json\n{}\n",
                line("2026-12-10T05:32:00Z", 10),
                line("2026-12-10T06:31:00Z", 20)
            ),
        )
        .unwrap();
        let r = counts_log(&mut s, &log, "divoom").unwrap();
        assert_eq!((r.lines, r.counts), (1, 1));
        assert_eq!(
            counts_log(&mut s, &log, "divoom").unwrap().lines,
            0,
            "nothing new"
        );
        assert_eq!(count(&s, "SELECT COUNT(*) FROM counts"), 2);
        assert_eq!(
            count(
                &s,
                "SELECT views FROM counts WHERE hour = '2026-12-10T06:00:00Z'"
            ),
            20
        );
        let shares: Option<i64> = s
            .conn
            .query_row("SELECT shares FROM counts LIMIT 1", [], |r| r.get(0))
            .unwrap();
        assert_eq!(shares, None, "a count the log does not carry stays null");
        assert_eq!(count(&s, "SELECT COUNT(*) FROM account_counts"), 2);
    }

    #[test]
    fn the_newest_complete_line_dates_the_log() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stats.jsonl");
        assert_eq!(last_at(&path), None);
        std::fs::write(
            &path,
            "{\"v\":1,\"at\":\"2026-12-09T20:49:00Z\",\"posts\":[]}\n{\"v\":1,\"at\":\"2026-12-09T21:49:00Z\",\"posts\":[]}\nnot json\n{\"v\":1,\"at\":\"2026-12-09T22:4",
        )
        .unwrap();
        assert_eq!(
            last_at(&path),
            Some("2026-12-09T21:49:00Z".parse().unwrap()),
            "a line still being written and one that does not parse are passed over"
        );
    }

    #[test]
    fn a_snapshot_already_stored_for_the_hour_wins() {
        let d = tempfile::tempdir().unwrap();
        let mut s = Store::open(&d.path().join("data")).unwrap();
        let mut p = pk_cli_social::Post::new("divoom", "900002");
        p.counts.views = Some(99);
        s.store_posts(&[p], "2026-12-10T05:00:00Z", "2026-12-10T05:07:00Z")
            .unwrap();
        let log = d.path().join("stats.jsonl");
        std::fs::write(&log, "{\"v\":1,\"at\":\"2026-12-10T05:32:00Z\",\"followers\":7,\"posts\":[{\"id\":900002,\"views\":10}]}\n").unwrap();
        assert_eq!(counts_log(&mut s, &log, "divoom").unwrap().counts, 0);
        assert_eq!(count(&s, "SELECT views FROM counts"), 99);
    }
}

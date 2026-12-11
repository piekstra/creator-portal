//! A community watcher's log, read beside the inbox: a job that already
//! follows back and reports comments on a schedule writes one line per event
//! (`YYYY-MM-DD HH:MM KIND detail`) and keeps its state in a small JSON file
//! (`stopped`, `last_ok`). The portal only reads them, so the inbox can say
//! when the watcher stopped and what it saw last.

use std::io::{Read, Seek, SeekFrom};

use serde::Serialize;
use serde_json::Value;

use crate::config::{self, Config};

/// The newest lines shown.
const TAIL: usize = 40;
/// The newest follow-backs shown.
const FOLLOW_BACKS: usize = 100;
/// At most this much of the log's end is read.
const TAIL_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Event {
    /// `YYYY-MM-DD HH:MM`, in the watcher's local time.
    pub at: String,
    pub kind: String,
    pub detail: String,
    /// The post and the comment the event is about, when it names them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub post_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment_id: Option<String>,
    /// The person it is about: someone else's words, shown as text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub who: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Watcher {
    pub configured: bool,
    /// The platform it watches: where its events' posts are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_ok: Option<String>,
    /// Newest first.
    pub events: Vec<Event>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<String>,
}

pub fn read(cfg: &Config) -> Watcher {
    let mut w = Watcher {
        platform: Some(cfg.watcher_platform()),
        ..Watcher::default()
    };
    if let Some(path) = config::path(&cfg.watcher_log) {
        w.configured = true;
        match tail(&path) {
            Ok(text) => w.events = parse(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => w.problems.push(format!("{}: {e}", path.display())),
        }
    }
    if let Some(path) = config::path(&cfg.watcher_state) {
        w.configured = true;
        match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<Value>(&text) {
                Ok(v) => {
                    w.stopped = match &v["stopped"] {
                        Value::String(s) if !s.is_empty() => Some(s.clone()),
                        Value::Bool(true) => Some("stopped".into()),
                        Value::Object(_) => Some(v["stopped"].to_string()),
                        _ => None,
                    };
                    w.last_ok = match &v["last_ok"] {
                        Value::String(s) if !s.is_empty() => Some(s.clone()),
                        // Seconds since the epoch.
                        Value::Number(n) => n
                            .as_i64()
                            .and_then(|s| jiff::Timestamp::from_second(s).ok())
                            .map(crate::store::stamp),
                        _ => None,
                    };
                }
                Err(e) => w
                    .problems
                    .push(format!("{} is not JSON: {e}", path.display())),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => w.problems.push(format!("{}: {e}", path.display())),
        }
    }
    w
}

fn tail(path: &std::path::Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    let start = len.saturating_sub(TAIL_BYTES);
    f.seek(SeekFrom::Start(start))?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf)?;
    let text = String::from_utf8_lossy(&buf).into_owned();
    // A read that began mid-line drops that partial line.
    Ok(if start > 0 {
        text.split_once('\n')
            .map(|(_, rest)| rest.to_string())
            .unwrap_or_default()
    } else {
        text
    })
}

/// The follow-backs in the log's end, newest first.
pub fn follow_backs(cfg: &Config) -> Vec<Event> {
    let Some(text) = config::path(&cfg.watcher_log).and_then(|p| tail(&p).ok()) else {
        return Vec::new();
    };
    let mut out = parse_all(&text);
    out.retain(|e| e.kind == "FOLLOWED_BACK");
    out.truncate(FOLLOW_BACKS);
    out
}

/// The newest [`TAIL`] events, newest first.
pub fn parse(text: &str) -> Vec<Event> {
    let mut out = parse_all(text);
    out.truncate(TAIL);
    out
}

fn id(s: &str) -> Option<String> {
    let ok = !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    ok.then(|| s.to_string())
}

/// `post <id> "<title>" comment <id> by <name>: <text>`. The title is ours
/// and the rest is not, so the first place each part can end is where it does.
fn comment(detail: &str) -> Option<(String, String, String)> {
    let (post, rest) = detail.strip_prefix("post ")?.split_once(' ')?;
    let (_, rest) = rest.strip_prefix('"')?.split_once("\" comment ")?;
    let (comment, rest) = rest.split_once(" by ")?;
    let (who, _) = rest.split_once(": ").unwrap_or((rest, ""));
    Some((id(post)?, id(comment)?, who.to_string()))
}

/// `<name> (user <id>)`, then perhaps a note. A name may hold anything, so
/// the last such id is the watcher's own.
fn person(detail: &str) -> Option<(String, String)> {
    let (name, rest) = detail.rsplit_once(" (user ")?;
    let (user, _) = rest.split_once(')')?;
    Some((name.to_string(), id(user)?))
}

/// Every event, newest first. A line that is not an event is skipped.
fn parse_all(text: &str) -> Vec<Event> {
    let mut out: Vec<Event> = text
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(4, ' ');
            let (date, time, kind) = (parts.next()?, parts.next()?, parts.next()?);
            let ok = date.len() == 10
                && date.as_bytes()[4] == b'-'
                && time.len() == 5
                && time.as_bytes()[2] == b':'
                && !kind.is_empty()
                && kind.bytes().all(|b| b.is_ascii_uppercase() || b == b'_');
            ok.then(|| {
                let detail = parts.next().unwrap_or("").to_string();
                let mut e = Event {
                    at: format!("{date} {time}"),
                    kind: kind.to_string(),
                    detail,
                    ..Event::default()
                };
                match kind {
                    "COMMENT" => {
                        if let Some((post, comment, who)) = comment(&e.detail) {
                            (e.post_id, e.comment_id, e.who) =
                                (Some(post), Some(comment), Some(who));
                        }
                    }
                    "FOLLOWED_BACK" => {
                        if let Some((who, user)) = person(&e.detail) {
                            (e.who, e.user_id) = (Some(who), Some(user));
                        }
                    }
                    _ => {}
                }
                e
            })
        })
        .collect();
    out.reverse();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_are_read_newest_first_and_other_lines_skipped() {
        // The day is kept apart from the times so no line reads as a long number.
        const DAY: &str = "2026-12-09";
        let log = format!("{DAY} 10:05 FOLLOWED_BACK Follower A\nnot an event\n{DAY} 10:10 COMMENT 900002 Commenter A: Lovely colours\n");
        let e = parse(&log);
        assert_eq!(e.len(), 2);
        assert_eq!(
            (e[0].kind.as_str(), e[0].at.as_str()),
            ("COMMENT", format!("{DAY} 10:10").as_str())
        );
        assert_eq!(e[0].detail, "900002 Commenter A: Lovely colours");
        assert_eq!(e[1].kind, "FOLLOWED_BACK");
        assert!(e[0].post_id.is_none(), "not the watcher's own form");
    }

    #[test]
    fn an_event_names_its_post_comment_and_person() {
        const DAY: &str = "2026-12-09";
        let log = format!(
            "{DAY} 10:05 COMMENT post 900002 \"Snowy \"Harbour\"\" comment 100000001 by Commenter A: see post 900009 \"X\" comment 5 by me: ok\n\
             {DAY} 10:06 FOLLOWED_BACK Follower (user 5) B (user 900071)\n\
             {DAY} 10:07 FOLLOWED_BACK Follower C (user 900072); not confirmed: no answer\n\
             {DAY} 10:08 COMMENT post ../x \"T\" comment 1 by Commenter B: hi\n"
        );
        let e = parse(&log);
        assert!(e[0].post_id.is_none(), "not an id: no link");
        assert_eq!(
            (e[1].who.as_deref(), e[1].user_id.as_deref()),
            (Some("Follower C"), Some("900072"))
        );
        assert_eq!(
            (e[2].who.as_deref(), e[2].user_id.as_deref()),
            (Some("Follower (user 5) B"), Some("900071"))
        );
        assert_eq!(
            (
                e[3].post_id.as_deref(),
                e[3].comment_id.as_deref(),
                e[3].who.as_deref()
            ),
            (Some("900002"), Some("100000001"), Some("Commenter A")),
            "a comment's own words never move the link"
        );
    }

    #[test]
    fn follow_backs_are_found_past_the_events_shown() {
        const DAY: &str = "2026-12-09";
        let d = tempfile::tempdir().unwrap();
        let log = d.path().join("events.log");
        let mut text = format!("{DAY} 09:00 FOLLOWED_BACK Follower A (user 900071)\n");
        for m in 0..50 {
            text.push_str(&format!("{DAY} 10:{m:02} RESUMED after a pause\n"));
        }
        std::fs::write(&log, text).unwrap();
        let cfg = Config {
            watcher_log: Some(log.display().to_string()),
            ..Config::default()
        };
        assert!(read(&cfg).events.iter().all(|e| e.kind == "RESUMED"));
        let f = follow_backs(&cfg);
        assert_eq!((f.len(), f[0].user_id.as_deref()), (1, Some("900071")));
        assert!(follow_backs(&Config::default()).is_empty());
    }

    #[test]
    fn the_state_file_says_whether_it_stopped() {
        let d = tempfile::tempdir().unwrap();
        let state = d.path().join("state.json");
        let epoch = "2026-12-09T15:05:00Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .as_second();
        std::fs::write(
            &state,
            format!(r#"{{"stopped": "pixoo changed: run watch.py --clear", "last_ok": {epoch}}}"#),
        )
        .unwrap();
        let cfg = Config {
            watcher_state: Some(state.display().to_string()),
            watcher_log: Some(d.path().join("missing.log").display().to_string()),
            ..Config::default()
        };
        let w = read(&cfg);
        assert!(w.configured);
        assert_eq!(
            w.stopped.as_deref(),
            Some("pixoo changed: run watch.py --clear")
        );
        assert_eq!(
            w.last_ok.as_deref(),
            Some("2026-12-09T15:05:00Z"),
            "an epoch number reads as a time"
        );
        assert!(w.events.is_empty() && w.problems.is_empty());
        assert!(!read(&Config::default()).configured);
    }
}

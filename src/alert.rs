//! Telling the owner, away from the screen, that a scheduled snapshot
//! stopped reading a platform, or reads it again.
//!
//! The configured `alert_command` (a program, then its arguments) is run
//! at most once per scheduled run, and only for a run with such news, with
//! the message as its last argument, for at most [`ALERT_TIMEOUT`]. It is
//! called like a platform's tool: a scheduled run calls only a command,
//! binary and arguments alike, that has run at the screen (`creator-portal
//! alert` sends a test and allows it), and one that timed out is not
//! called again until it has. An alert that fails does not fail the run.
//! Its news is kept and goes with the next scheduled run's message, so a
//! stop is not lost and is not sent twice. Nothing is retried within a run.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use pk_cli_core::CliError;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::config::Config;
use crate::kept;
use crate::runner::{self, Raw};
use crate::snapshot::PlatformResult;
use crate::store::Store;

pub const ALERT_TIMEOUT: Duration = if cfg!(test) {
    Duration::from_secs(2)
} else {
    Duration::from_secs(30)
};

/// The name the alert command a person allowed is kept under, beside the
/// platforms' binaries.
const BINARY_KEY: &str = "alert_command";

/// The most of a tool's own message an alert quotes.
const DETAIL_CHARS: usize = 300;

/// News no alert could carry yet, in the data directory.
const UNSENT_FILE: &str = "alerts-unsent.json";
const UNSENT_SCHEMA: &str = "creator-portal-alerts-unsent/v1";
/// The most unsent news kept; the oldest goes first.
const UNSENT_MAX: usize = 20;

/// States in which a run did not read the platform.
pub fn stopped(state: &str) -> bool {
    matches!(
        state,
        "held" | "signin" | "blocked" | "missing" | "unavailable" | "timeout" | "failed"
    )
}

/// One platform's news.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// The hour of the run it came from.
    pub hour: String,
    pub platform: String,
    /// The state it stopped in, or `ok` when it reads again.
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// What a scheduled run did about its news.
#[derive(Debug, Clone, Serialize)]
pub struct Sent {
    /// This run's news.
    pub events: Vec<Event>,
    /// How many items of earlier runs' unsent news went with it.
    pub earlier: usize,
    pub sent: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The news in one run's results: each platform that stopped in a state
/// its last scheduled run was not in, and each that reads again after
/// stopping. `before` holds each platform's state after the last scheduled
/// run. A hold that follows a timeout is the timeout's own consequence.
pub fn events(
    hour: &str,
    before: &HashMap<String, String>,
    results: &[PlatformResult],
) -> Vec<Event> {
    results
        .iter()
        .filter(|r| {
            let prev = before.get(&r.platform).map(String::as_str);
            if stopped(&r.state) {
                prev != Some(r.state.as_str()) && !(r.state == "held" && prev == Some("timeout"))
            } else {
                r.state == "ok" && prev.is_some_and(stopped)
            }
        })
        .map(|r| Event {
            hour: hour.to_string(),
            platform: r.platform.clone(),
            state: r.state.clone(),
            detail: r.detail.clone().filter(|_| r.state != "ok"),
        })
        .collect()
}

/// The words the portal's pages use for a state.
fn label(state: &str) -> &str {
    match state {
        "ok" => "reads again",
        "held" => "Held for you",
        "signin" => "Sign-in needs renewing",
        "blocked" => "App blocked",
        "missing" => "CLI not installed",
        "unavailable" => "Not social/v1",
        "timeout" => "Timed out",
        "failed" => "Failed",
        other => other,
    }
}

/// The alert's text: the run's hour and a line for each platform of its
/// news, then the news earlier runs could not send, each with its hour.
pub fn message(hour: &str, events: &[Event], earlier: &[Event]) -> String {
    let line = |e: &Event| {
        let mut l = format!("{}: {}", e.platform, label(&e.state));
        if let Some(d) = &e.detail {
            let clipped: String = d.chars().take(DETAIL_CHARS).collect();
            let more = if clipped.len() < d.len() { "…" } else { "" };
            l.push_str(&format!(" ({clipped}{more})"));
        }
        l
    };
    let mut text = format!("creator-portal, scheduled snapshot of {hour}:");
    for e in events {
        text.push('\n');
        text.push_str(&line(e));
    }
    if !earlier.is_empty() {
        text.push_str("\nNot sent at the time:");
        for e in earlier {
            text.push_str(&format!("\n{} {}", e.hour, line(e)));
        }
    }
    text
}

/// What a person allows by running `alert` at the screen: the binary and
/// every argument, so a changed argument (another profile, which may read
/// another keychain item) is a command not yet run at the screen.
fn approved_as(path: &Path, lead: &[String]) -> String {
    let all: Vec<String> = std::iter::once(path.display().to_string())
        .chain(lead.iter().cloned())
        .collect();
    serde_json::to_string(&all).expect("strings serialize")
}

/// The alert tool a scheduled run may call: none when `alert_command` is
/// not set, and the reason when it may not be called.
fn unattended(cfg: &Config, store: &Store) -> Result<Option<PathBuf>, String> {
    let Some((program, lead)) = cfg.alert_command.split_first() else {
        return Ok(None);
    };
    let path = runner::resolve(program).ok_or_else(|| format!("{program} is not installed"))?;
    let allowed = store
        .accepted_binary(BINARY_KEY)
        .map_err(|e| e.to_string())?;
    match allowed {
        Some((cmd, hash)) if cmd == approved_as(&path, lead) && hash == runner::cdhash(&path) => {
            Ok(Some(path))
        }
        _ => Err(format!(
            "this alert_command (this build of {program}, with these arguments) has not run here at the \
             screen yet; its first keychain read may ask for permission. Run `creator-portal alert` at the screen"
        )),
    }
}

/// News earlier runs could not send, and why a kept copy could not be read.
fn unsent(store: &Store) -> (Vec<Event>, Option<String>) {
    let path = store.dir.join(UNSENT_FILE);
    let again = "the next alert that is not sent replaces it";
    match kept::read(&path, "/schema", UNSENT_SCHEMA, again) {
        Ok(None) => (Vec::new(), None),
        Ok(Some(v)) => match serde_json::from_value(v["events"].clone()) {
            Ok(events) => (events, None),
            Err(e) => (Vec::new(), Some(kept::unusable(&path, e, again))),
        },
        Err(fault) => (Vec::new(), Some(fault.to_string())),
    }
}

/// Keep `events` for the next run's alert (the newest [`UNSENT_MAX`]), or
/// remove the kept copy when there are none.
fn keep_unsent(store: &Store, events: &[Event]) -> Result<(), CliError> {
    let path = store.dir.join(UNSENT_FILE);
    if events.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(CliError::Other(format!("{}: {e}", path.display())))
            }
            _ => Ok(()),
        };
    }
    let from = events.len().saturating_sub(UNSENT_MAX);
    kept::write(
        &path,
        &json!({"schema": UNSENT_SCHEMA, "events": &events[from..]}),
    )
}

/// Run the alert tool once with `text` last. The error says why it
/// failed, and whether it ran out of time.
fn call(path: &Path, lead: &[String], text: &str) -> Result<(), (String, bool)> {
    let mut args = lead.to_vec();
    args.push(text.to_string());
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    match runner::run_raw(path, &args, ALERT_TIMEOUT) {
        Raw::Exited { code: Some(0), .. } => Ok(()),
        Raw::Exited {
            code,
            stdout,
            stderr,
        } => {
            let code = code.map_or("on a signal".to_string(), |c| format!("{c}"));
            let said = [stderr, stdout]
                .iter()
                .find_map(|s| {
                    s.lines()
                        .rev()
                        .find(|l| !l.trim().is_empty())
                        .map(str::trim)
                        .map(String::from)
                })
                .unwrap_or_default();
            Err((format!("{name} exited {code}: {said}"), false))
        }
        Raw::TimedOut(d) => Err((format!("{name} gave no answer in {} s", d.as_secs()), true)),
        Raw::Missing(p) => Err((format!("{p} is not installed"), false)),
        Raw::CouldNotStart(e) => Err((format!("{name} could not start: {e}"), false)),
    }
}

/// After a scheduled run: send its news and any earlier runs could not,
/// in one call, when there is some and an `alert_command` is set. Never an
/// error: what went wrong is in the result, and unsent news is kept.
pub fn after_run(cfg: &Config, store: &Store, hour: &str, events: Vec<Event>) -> Option<Sent> {
    if cfg.alert_command.is_empty() {
        return None;
    }
    let (earlier, unreadable) = unsent(store);
    if events.is_empty() && earlier.is_empty() && unreadable.is_none() {
        return None;
    }
    let all: Vec<Event> = earlier.iter().chain(&events).cloned().collect();
    let mut notes: Vec<String> = Vec::new();
    let sent = if all.is_empty() {
        false
    } else {
        match unattended(cfg, store) {
            Ok(Some(path)) => match call(
                &path,
                &cfg.alert_command[1..],
                &message(hour, &events, &earlier),
            ) {
                Ok(()) => true,
                Err((why, timed_out)) => {
                    notes.push(why);
                    if timed_out {
                        // Most likely a dialog waiting for a person: no more
                        // unattended calls until one runs it at the screen.
                        let _ = store.forget_binary(BINARY_KEY);
                        notes.push(
                            "scheduled runs send no alert until `creator-portal alert` runs at the screen"
                                .into(),
                        );
                    }
                    false
                }
            },
            Ok(None) => return None,
            Err(why) => {
                notes.push(why);
                false
            }
        }
    };
    if !all.is_empty() {
        if let Err(e) = keep_unsent(store, if sent { &[] } else { &all }) {
            notes.push(if sent {
                format!("the news sent could not be cleared, and may go again: {e}")
            } else {
                format!("the news could not be kept for the next run: {e}")
            });
        }
    }
    if let Some(u) = unreadable {
        notes.push(format!("earlier unsent news could not be read: {u}"));
    }
    Some(Sent {
        events,
        earlier: earlier.len(),
        sent,
        error: (!notes.is_empty()).then(|| notes.join("; ")),
    })
}

/// `creator-portal alert`, at the screen: send `text` now, and once it
/// has gone, let scheduled runs call this command.
pub fn send_now(cfg: &Config, store: &Store, text: &str) -> Result<PathBuf, CliError> {
    let Some((program, lead)) = cfg.alert_command.split_first() else {
        return Err(CliError::Usage(
            "no alert_command: `creator-portal config set alert_command <program>,<argument>,…` \
             (the message is added as the last argument)"
                .into(),
        ));
    };
    let path = runner::resolve(program)
        .ok_or_else(|| CliError::NotFound(format!("{program} is not installed")))?;
    call(&path, lead, text).map_err(|(why, _)| CliError::Upstream(why))?;
    store.accept_binary(
        BINARY_KEY,
        &approved_as(&path, lead),
        runner::cdhash(&path).as_deref(),
    )?;
    Ok(path)
}

/// For `status`: the alert tool, whether a scheduled run may call it, and
/// how much news waits to be sent.
pub fn status(cfg: &Config, store: &Store) -> Option<Value> {
    let program = cfg.alert_command.first()?;
    let r = unattended(cfg, store);
    let (waiting, unreadable) = unsent(store);
    Some(
        json!({"program": program, "ready": r.is_ok(), "detail": r.err(),
                "unsent": waiting.len(), "unsent_error": unreadable}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(platform: &str, state: &str, detail: Option<&str>) -> PlatformResult {
        PlatformResult {
            platform: platform.into(),
            state: state.into(),
            detail: detail.map(String::from),
            mode: None,
            cli_version: None,
            posts: None,
            warnings: vec![],
        }
    }

    #[test]
    fn news_is_a_platform_stopping_in_a_new_state_or_reading_again() {
        let before: HashMap<String, String> = [
            ("divoom", "ok"),
            ("instagram", "blocked"),
            ("facebook", "ok"),
            ("threads", "timeout"),
            ("tiktok", "failed"),
            ("youtube", "signin"),
        ]
        .into_iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
        let results = [
            result("divoom", "failed", Some("the service answered 503")),
            result("instagram", "blocked", Some("still blocked")),
            result("facebook", "busy", None),
            result("threads", "held", Some("a dialog, most likely")),
            result("tiktok", "ok", None),
            result("youtube", "blocked", Some("now blocked")),
            result("example", "held", Some("never run here")),
            result("other", "skipped", Some("stored")),
        ];
        let got = events("2026-01-01T00:00:00Z", &before, &results);
        let names: Vec<(&str, &str)> = got
            .iter()
            .map(|e| (e.platform.as_str(), e.state.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("divoom", "failed"),
                ("tiktok", "ok"),
                ("youtube", "blocked"),
                ("example", "held"),
            ]
        );
        assert_eq!(got[0].detail.as_deref(), Some("the service answered 503"));
        assert_eq!(got[1].detail, None, "reading again needs no detail");
    }

    #[test]
    fn the_message_names_each_platform_in_the_pages_words_then_earlier_unsent_news() {
        let long = "x".repeat(DETAIL_CHARS + 50);
        let text = message(
            "2026-01-01T00:00:00Z",
            &[
                Event {
                    hour: "2026-01-01T00:00:00Z".into(),
                    platform: "instagram".into(),
                    state: "blocked".into(),
                    detail: Some("the app is blocked".into()),
                },
                Event {
                    hour: "2026-01-01T00:00:00Z".into(),
                    platform: "youtube".into(),
                    state: "failed".into(),
                    detail: Some(long),
                },
                Event {
                    hour: "2026-01-01T00:00:00Z".into(),
                    platform: "tiktok".into(),
                    state: "ok".into(),
                    detail: None,
                },
            ],
            &[Event {
                hour: "2025-12-31T23:00:00Z".into(),
                platform: "threads".into(),
                state: "signin".into(),
                detail: Some("signed out".into()),
            }],
        );
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines[0],
            "creator-portal, scheduled snapshot of 2026-01-01T00:00:00Z:"
        );
        assert_eq!(lines[1], "instagram: App blocked (the app is blocked)");
        assert_eq!(
            lines[2],
            format!("youtube: Failed ({}…)", "x".repeat(DETAIL_CHARS))
        );
        assert_eq!(lines[3], "tiktok: reads again");
        assert_eq!(lines[4], "Not sent at the time:");
        assert_eq!(
            lines[5],
            "2025-12-31T23:00:00Z threads: Sign-in needs renewing (signed out)"
        );
        assert_eq!(lines.len(), 6);
    }
}

//! Telling the owner, away from the screen, that a scheduled snapshot
//! stopped reading a platform, or reads it again.
//!
//! The configured `alert_command` (a program, then its arguments) is run
//! once for each scheduled run that has such news, with the message as its
//! last argument, for at most [`ALERT_TIMEOUT`]. It is called like a
//! platform's tool: a scheduled run calls only a binary that has run at
//! the screen (`creator-portal alert` sends a test and allows it), and one
//! that timed out is not called again until it has. An alert that fails
//! is reported in the run's output and does not fail the run. It is not
//! sent again: there is no retry.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use pk_cli_core::CliError;
use serde::Serialize;
use serde_json::{json, Value};

use crate::config::Config;
use crate::runner::{self, Raw};
use crate::snapshot::PlatformResult;
use crate::store::Store;

pub const ALERT_TIMEOUT: Duration = if cfg!(test) {
    Duration::from_secs(2)
} else {
    Duration::from_secs(30)
};

/// The name the alert tool's allowed binary is kept under, beside the
/// platforms' own.
const BINARY_KEY: &str = "alert_command";

/// The most of a tool's own message an alert quotes.
const DETAIL_CHARS: usize = 300;

/// States in which a run did not read the platform.
pub fn stopped(state: &str) -> bool {
    matches!(
        state,
        "held" | "signin" | "blocked" | "missing" | "unavailable" | "timeout" | "failed"
    )
}

/// One platform's news.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Event {
    pub platform: String,
    /// The state it stopped in, or `ok` when it reads again.
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// What a scheduled run did about its news.
#[derive(Debug, Clone, Serialize)]
pub struct Sent {
    pub events: Vec<Event>,
    pub sent: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The news in one run's results: each platform that stopped in a state
/// its last recorded run was not in, and each that reads again after
/// stopping. `before` holds each platform's state after the last scheduled run. A hold
/// that follows a timeout is the timeout's own consequence, not news.
pub fn events(before: &HashMap<String, String>, results: &[PlatformResult]) -> Vec<Event> {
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

/// The alert's text: the run's hour, then a line for each platform.
pub fn message(hour: &str, events: &[Event]) -> String {
    let mut text = format!("creator-portal, scheduled snapshot of {hour}:");
    for e in events {
        text.push_str(&format!("\n{}: {}", e.platform, label(&e.state)));
        if let Some(d) = &e.detail {
            let clipped: String = d.chars().take(DETAIL_CHARS).collect();
            let more = if clipped.len() < d.len() { "…" } else { "" };
            text.push_str(&format!(" ({clipped}{more})"));
        }
    }
    text
}

/// The alert tool a scheduled run may call: none when `alert_command` is
/// not set, and the reason when it may not be called.
fn unattended(cfg: &Config, store: &Store) -> Result<Option<PathBuf>, String> {
    let Some(program) = cfg.alert_command.first() else {
        return Ok(None);
    };
    let path = runner::resolve(program).ok_or_else(|| format!("{program} is not installed"))?;
    let allowed = store
        .accepted_binary(BINARY_KEY)
        .map_err(|e| e.to_string())?;
    match allowed {
        Some((p, hash)) if p == path.display().to_string() && hash == runner::cdhash(&path) => {
            Ok(Some(path))
        }
        _ => Err(format!(
            "{program} is a build that has not run here at the screen yet; its first keychain read may ask \
             for permission. Run `creator-portal alert` at the screen"
        )),
    }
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

/// After a scheduled run: send its news once, if there is any and an
/// `alert_command` is set. Never an error: what went wrong is in the result.
pub fn after_run(cfg: &Config, store: &Store, hour: &str, events: Vec<Event>) -> Option<Sent> {
    if events.is_empty() || cfg.alert_command.is_empty() {
        return None;
    }
    let outcome = match unattended(cfg, store) {
        Ok(Some(path)) => match call(&path, &cfg.alert_command[1..], &message(hour, &events)) {
            Ok(()) => Ok(()),
            Err((why, timed_out)) => {
                if timed_out {
                    // Most likely a dialog waiting for a person: no more
                    // unattended calls until one runs it at the screen.
                    let _ = store.forget_binary(BINARY_KEY);
                    Err(format!(
                        "{why}; scheduled runs send no alert until `creator-portal alert` runs at the screen"
                    ))
                } else {
                    Err(why)
                }
            }
        },
        Ok(None) => return None,
        Err(why) => Err(why),
    };
    Some(Sent {
        events,
        sent: outcome.is_ok(),
        error: outcome.err(),
    })
}

/// `creator-portal alert`, at the screen: send `text` now, and once it
/// has gone, let scheduled runs call this binary of the tool.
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
        &path.display().to_string(),
        runner::cdhash(&path).as_deref(),
    )?;
    Ok(path)
}

/// For `status`: the alert tool, and whether a scheduled run may call it.
pub fn status(cfg: &Config, store: &Store) -> Option<Value> {
    let program = cfg.alert_command.first()?;
    let r = unattended(cfg, store);
    Some(json!({"program": program, "ready": r.is_ok(), "detail": r.err()}))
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
        let got = events(&before, &results);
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
    fn the_message_names_each_platform_in_the_pages_words_and_clips_long_details() {
        let long = "x".repeat(DETAIL_CHARS + 50);
        let text = message(
            "2026-01-01T00:00:00Z",
            &[
                Event {
                    platform: "instagram".into(),
                    state: "blocked".into(),
                    detail: Some("the app is blocked".into()),
                },
                Event {
                    platform: "youtube".into(),
                    state: "failed".into(),
                    detail: Some(long),
                },
                Event {
                    platform: "tiktok".into(),
                    state: "ok".into(),
                    detail: None,
                },
            ],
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
    }
}

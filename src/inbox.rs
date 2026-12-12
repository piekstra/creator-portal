//! Comments waiting for an answer, and replies sent exactly once.
//!
//! The inbox is read fresh from each platform's `comments unanswered`, never
//! from the snapshot store. A reply goes through two steps the person sees:
//! a preview, which re-reads the comment's thread and runs the CLI's own
//! `--dry-run`, then the send, which re-reads the thread again under the
//! platform's lock and passes `--force` for exactly the action previewed.
//! A send that times out is unknown, not failed: the thread is read again,
//! and the reply is never retried on its own. Every attempt is recorded with
//! the comment it answers.

use std::time::Duration;

use pk_cli_social::{mark_answered, schema, Comment, CommentReply, Waiting};
use serde::Serialize;

use crate::config::{Config, PlatformCfg};
use crate::platforms::{app_blocked, parse, Cli, Problem};
use crate::profile;
use crate::runner::{Outcome, PlatformLock};
use crate::store::{ReplyAttempt, Store};

/// How long a reply waits for another of the portal's calls on the same
/// platform before it says busy.
pub const LOCK_WAIT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Serialize)]
pub struct PlatformState {
    pub platform: String,
    /// `ok`, or the [`Problem`] state.
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    pub can_reply: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub posts_checked: Option<u64>,
    pub truncated: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub failed_posts: Vec<pk_cli_social::FailedPost>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Inbox {
    pub read_at: String,
    pub platforms: Vec<PlatformState>,
    pub unanswered: Vec<Waiting>,
}

/// Read every platform's unanswered comments now, each under its lock, the
/// platforms side by side.
pub fn read(cfg: &Config, data: &std::path::Path, only: &[String]) -> Inbox {
    let platforms: Vec<PlatformCfg> = cfg
        .platforms()
        .into_iter()
        .filter(|p| only.is_empty() || only.contains(&p.name))
        .collect();
    let results: Vec<(PlatformState, Vec<Waiting>)> = std::thread::scope(|s| {
        let handles: Vec<_> = platforms
            .iter()
            .map(|p| s.spawn(move || read_one(p, data)))
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("inbox reader panicked"))
            .collect()
    });
    let mut unanswered = Vec::new();
    let mut states = Vec::new();
    for (st, rows) in results {
        unanswered.extend(rows);
        states.push(st);
    }
    unanswered.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Inbox {
        read_at: crate::store::now(),
        platforms: states,
        unanswered,
    }
}

const SEEN_FILE: &str = "inbox-seen.json";
const SEEN_SCHEMA: &str = "creator-portal-inbox-seen/v1";

/// Keep how many comments waited on each platform read, and when: numbers
/// only, for the phone copy. A platform not read keeps its last numbers.
pub fn keep_seen(data: &std::path::Path, inbox: &Inbox) -> Result<(), pk_cli_core::CliError> {
    let mut platforms = match seen(data) {
        Some(serde_json::Value::Object(m)) => m,
        _ => serde_json::Map::new(),
    };
    for p in inbox.platforms.iter().filter(|p| p.state == "ok") {
        let waiting = inbox
            .unanswered
            .iter()
            .filter(|w| w.platform == p.platform)
            .count();
        platforms.insert(
            p.platform.clone(),
            serde_json::json!({
                "read_at": inbox.read_at,
                "waiting": waiting,
                "more": p.truncated || !p.failed_posts.is_empty(),
            }),
        );
    }
    crate::paths::ensure_private_dir(data)?;
    crate::kept::write(
        &data.join(SEEN_FILE),
        &serde_json::json!({"schema": SEEN_SCHEMA, "platforms": platforms}),
    )
}

/// What `keep_seen` kept, by platform; `None` when the inbox was never read.
pub fn seen(data: &std::path::Path) -> Option<serde_json::Value> {
    let again = "read the inbox again";
    crate::kept::read(&data.join(SEEN_FILE), "/schema", SEEN_SCHEMA, again)
        .ok()
        .flatten()
        .map(|v| v["platforms"].clone())
}

fn failed(p: &PlatformCfg, problem: Problem) -> (PlatformState, Vec<Waiting>) {
    (
        PlatformState {
            platform: p.name.clone(),
            state: problem.state.to_string(),
            detail: Some(problem.detail),
            mode: None,
            can_reply: false,
            posts_checked: None,
            truncated: false,
            failed_posts: Vec::new(),
        },
        Vec::new(),
    )
}

fn read_one(p: &PlatformCfg, data: &std::path::Path) -> (PlatformState, Vec<Waiting>) {
    let lock = match PlatformLock::acquire(data, &p.name, LOCK_WAIT) {
        Ok(Some(l)) => l,
        Ok(None) => {
            return failed(
                p,
                Problem::new(
                    "busy",
                    "another of the portal's calls on this platform is running",
                ),
            )
        }
        Err(e) => return failed(p, Problem::new("failed", e.to_string())),
    };
    let cli = match Cli::probe(p) {
        Ok(c) => c,
        Err(problem) => return failed(p, problem),
    };
    let got = profile::check(&cli, data).and_then(|()| cli.unanswered());
    drop(lock);
    match got {
        Ok(u) => {
            let rows: Vec<Waiting> = u
                .unanswered
                .into_iter()
                .filter(|w| w.platform == p.name)
                .collect();
            (
                PlatformState {
                    platform: p.name.clone(),
                    state: "ok".into(),
                    detail: None,
                    mode: Some(cli.mode.as_str().into()),
                    can_reply: cli.mode.can_reply(),
                    posts_checked: Some(u.posts_checked),
                    truncated: u.truncated,
                    failed_posts: u.failed_posts,
                },
                rows,
            )
        }
        Err(problem) => failed(p, problem),
    }
}

/// One reply, exactly as previewed and as sent.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, serde::Deserialize)]
pub struct Action {
    pub platform: String,
    pub post_id: String,
    pub comment_id: String,
    pub text: String,
    #[serde(default)]
    pub like: bool,
}

impl Action {
    pub fn check(&self) -> Result<(), String> {
        let t = self.text.trim();
        if t.is_empty() {
            return Err("the reply is empty".into());
        }
        if t.chars().count() > 2000 {
            return Err("the reply is over 2,000 characters".into());
        }
        if self.post_id.is_empty() || self.comment_id.is_empty() {
            return Err("a reply needs the post and the comment".into());
        }
        Ok(())
    }
}

/// What a re-read of the thread says about the comment.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ThreadCheck {
    /// Still waiting for an answer from us.
    Waiting,
    /// A reply of ours follows it: someone (the owner in the app, a session,
    /// a watcher) answered.
    Answered { reply_id: String, text: String },
    /// The comment is ours.
    Ours,
    /// The comment is no longer in the thread.
    Gone,
}

/// Find `comment_id` in a post's threads and say whether we answered it.
pub fn check_thread(threads: &mut [Comment], comment_id: &str) -> ThreadCheck {
    for t in threads.iter_mut() {
        mark_answered(t);
        let found = if t.comment_id == comment_id {
            Some(&*t)
        } else {
            t.replies.iter().find(|r| r.comment_id == comment_id)
        };
        if let Some(c) = found {
            if c.yours {
                return ThreadCheck::Ours;
            }
            return match &c.our_reply {
                Some(r) => ThreadCheck::Answered {
                    reply_id: r.comment_id.clone(),
                    text: r.text.clone(),
                },
                None => ThreadCheck::Waiting,
            };
        }
    }
    ThreadCheck::Gone
}

/// A reply of ours with this text after the comment, found on a re-read.
pub fn find_our_reply(threads: &[Comment], comment_id: &str, text: &str) -> Option<String> {
    let text = text.trim();
    for t in threads {
        let after: Vec<&Comment> = if t.comment_id == comment_id {
            t.replies.iter().collect()
        } else if let Some(i) = t.replies.iter().position(|r| r.comment_id == comment_id) {
            t.replies[i + 1..].iter().collect()
        } else {
            continue;
        };
        return after
            .into_iter()
            .find(|r| r.yours && r.text.trim() == text)
            .map(|r| r.comment_id.clone());
    }
    None
}

#[derive(Debug, Clone, Serialize)]
pub struct Preview {
    pub action: Action,
    /// The CLI's own `--dry-run` document.
    pub dry_run: CommentReply,
    /// Earlier attempts on this comment that sent, or may have sent, a reply.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub earlier: Vec<crate::store::ReplyRow>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Sent {
    pub action: Action,
    /// `sent`, `unknown` (no answer in time and the reply is not in the thread
    /// yet: check before trying again), `answered` (someone answered first;
    /// nothing sent), `failed` (the CLI refused; nothing sent).
    pub outcome: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_id: Option<String>,
    pub detail: String,
    pub attempt: i64,
}

/// Errors a person acts on, as one message each.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Refusal {
    /// `invalid`, `busy`, `answered`, `ours`, `gone`, `unavailable`,
    /// `blocked`, `signin`, `profile`, `account`, `never`, `failed`.
    pub state: String,
    pub detail: String,
}

impl Refusal {
    fn new(state: &str, detail: impl Into<String>) -> Self {
        Refusal {
            state: state.into(),
            detail: detail.into(),
        }
    }

    fn from_problem(p: Problem) -> Self {
        Refusal::new(p.state, p.detail)
    }
}

fn reread(cli: &Cli, a: &Action) -> Result<Vec<Comment>, Refusal> {
    cli.thread(&a.post_id).map_err(Refusal::from_problem)
}

fn still_waiting(threads: &mut [Comment], a: &Action) -> Result<(), Refusal> {
    match check_thread(threads, &a.comment_id) {
        ThreadCheck::Waiting => Ok(()),
        ThreadCheck::Answered { reply_id, text } => Err(Refusal::new(
            "answered",
            format!("already answered by reply {reply_id}: {text}"),
        )),
        ThreadCheck::Ours => Err(Refusal::new("ours", "the comment is ours")),
        ThreadCheck::Gone => Err(Refusal::new("gone", "the comment is no longer on the post")),
    }
}

fn open(cfg: &Config, a: &Action) -> Result<Cli, Refusal> {
    a.check().map_err(|e| Refusal::new("invalid", e))?;
    let p = cfg
        .platform(&a.platform)
        .map_err(|e| Refusal::new("invalid", e.to_string()))?;
    let cli = Cli::probe(&p).map_err(Refusal::from_problem)?;
    if !cli.mode.can_reply() {
        return Err(Refusal::new(
            "unavailable",
            format!(
                "{} predates social/v1: reply from its own CLI until it is updated",
                p.program
            ),
        ));
    }
    Ok(cli)
}

fn lock(store: &Store, a: &Action) -> Result<PlatformLock, Refusal> {
    match PlatformLock::acquire(&store.dir, &a.platform, LOCK_WAIT) {
        Ok(Some(l)) => Ok(l),
        Ok(None) => Err(Refusal::new(
            "busy",
            "another of the portal's calls on this platform is running; try again",
        )),
        Err(e) => Err(Refusal::new("failed", e.to_string())),
    }
}

/// Re-read the thread and run the CLI's dry run. Sends nothing.
pub fn preview(cfg: &Config, store: &Store, a: &Action) -> Result<Preview, Refusal> {
    let cli = open(cfg, a)?;
    let _lock = lock(store, a)?;
    profile::check(&cli, &store.dir).map_err(Refusal::from_problem)?;
    let mut threads = reread(&cli, a)?;
    still_waiting(&mut threads, a)?;
    let dry = match cli.reply(&a.post_id, &a.comment_id, &a.text, a.like, true) {
        Outcome::Ok(v) => parse::<CommentReply>(&v, schema::COMMENT_REPLY)
            .map_err(|e| Refusal::new("unavailable", e))?,
        o if app_blocked(&o) => return Err(Refusal::new("blocked", o.describe())),
        o if o.needs_signin() => return Err(Refusal::new("signin", o.describe())),
        o => return Err(Refusal::new("failed", format!("dry run: {}", o.describe()))),
    };
    if !dry.dry_run {
        return Err(Refusal::new(
            "failed",
            "the CLI's dry run did not say it was one; nothing more is sent",
        ));
    }
    let earlier = store
        .earlier_attempts(&a.platform, &a.comment_id)
        .map_err(|e| Refusal::new("failed", e.to_string()))?;
    Ok(Preview {
        action: a.clone(),
        dry_run: dry,
        earlier,
    })
}

/// Send the reply previewed, once. The caller has the person's confirmation
/// of exactly this action.
pub fn send(cfg: &Config, store: &Store, a: &Action) -> Result<Sent, Refusal> {
    let cli = open(cfg, a)?;
    let _lock = lock(store, a)?;
    profile::check(&cli, &store.dir).map_err(Refusal::from_problem)?;
    let mut threads = reread(&cli, a)?;
    still_waiting(&mut threads, a)?;
    let fail = |e: pk_cli_core::CliError| Refusal::new("failed", e.to_string());
    let attempt = store
        .reply_started(&ReplyAttempt {
            platform: a.platform.clone(),
            post_id: a.post_id.clone(),
            comment_id: a.comment_id.clone(),
            text: a.text.clone(),
            like: a.like,
        })
        .map_err(fail)?;
    let finish =
        |outcome: &str, reply_id: Option<String>, detail: String| -> Result<Sent, Refusal> {
            store
                .reply_finished(attempt, outcome, reply_id.as_deref(), &detail)
                .map_err(fail)?;
            Ok(Sent {
                action: a.clone(),
                outcome: outcome.into(),
                reply_id,
                detail,
                attempt,
            })
        };
    let result = cli.reply(&a.post_id, &a.comment_id, &a.text, a.like, false);
    match result {
        Outcome::Ok(v) => match parse::<CommentReply>(&v, schema::COMMENT_REPLY) {
            Ok(r) if !r.dry_run => finish("sent", r.reply_id, "sent".into()),
            Ok(_) => finish(
                "failed",
                None,
                "the CLI answered with a dry run; nothing was sent".into(),
            ),
            Err(e) => unknown(
                &cli,
                a,
                finish,
                format!("the CLI's answer did not match the profile: {e}"),
            ),
        },
        o @ Outcome::TimedOut(_) => unknown(&cli, a, finish, o.describe()),
        o @ Outcome::Failed { code: 5, .. } => unknown(&cli, a, finish, o.describe()),
        o @ Outcome::BadOutput(_) => unknown(&cli, a, finish, o.describe()),
        o => finish(
            "failed",
            None,
            format!("nothing was sent: {}", o.describe()),
        ),
    }
}

/// The send's result is not known: read the thread once more and look for
/// the reply. Never send again.
fn unknown(
    cli: &Cli,
    a: &Action,
    finish: impl Fn(&str, Option<String>, String) -> Result<Sent, Refusal>,
    why: String,
) -> Result<Sent, Refusal> {
    match cli.thread(&a.post_id) {
        Ok(threads) => match find_our_reply(&threads, &a.comment_id, &a.text) {
            Some(id) => finish("sent", Some(id), format!("{why}; the reply is in the thread")),
            None => finish(
                "unknown",
                None,
                format!("{why}; the reply is not in the thread yet. Not retried: look at the thread before trying again"),
            ),
        },
        Err(p) => finish(
            "unknown",
            None,
            format!("{why}; the thread could not be read again ({}). Not retried", p.detail),
        ),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use pk_cli_social::platform;

    fn c(id: &str, yours: bool, text: &str) -> Comment {
        let mut c = Comment::new(
            platform::YOUTUBE,
            "v1",
            id,
            if yours { "Us" } else { "Ana" },
            text,
        );
        c.yours = yours;
        c
    }

    /// An inbox as read: one platform that answered with a comment waiting,
    /// and one that did not answer.
    pub fn read_inbox(read_at: &str) -> Inbox {
        let state = |platform: &str, state: &str| PlatformState {
            platform: platform.into(),
            state: state.into(),
            detail: None,
            mode: None,
            can_reply: true,
            posts_checked: Some(3),
            truncated: false,
            failed_posts: Vec::new(),
        };
        let waiting = serde_json::json!({
            "platform": "divoom",
            "post_id": "900001",
            "comment_id": "100000001",
            "author": "Commenter A",
            "author_id": "900071",
            "text": "Lovely colours",
        });
        Inbox {
            read_at: read_at.into(),
            platforms: vec![state("divoom", "ok"), state("youtube", "signin")],
            unanswered: vec![serde_json::from_value(waiting).unwrap()],
        }
    }

    #[test]
    fn what_the_inbox_held_is_kept_as_numbers_by_the_platforms_that_answered() {
        let dir = tempfile::tempdir().unwrap();
        assert!(seen(dir.path()).is_none(), "never read, so not 0");
        keep_seen(dir.path(), &read_inbox("2026-12-10T12:00:00Z")).unwrap();
        let first = seen(dir.path()).unwrap();
        assert_eq!(
            first["divoom"],
            serde_json::json!({"read_at": "2026-12-10T12:00:00Z", "waiting": 1, "more": false})
        );
        assert!(first.get("youtube").is_none(), "it did not answer");

        let mut again = read_inbox("2026-12-10T13:00:00Z");
        again.platforms[0].state = "failed".into();
        again.platforms[1].state = "ok".into();
        again.platforms[1].truncated = true;
        keep_seen(dir.path(), &again).unwrap();
        let second = seen(dir.path()).unwrap();
        assert_eq!(
            second["divoom"], first["divoom"],
            "still the last reading, with its time"
        );
        assert_eq!(second["youtube"]["waiting"], 0);
        assert_eq!(second["youtube"]["more"], true);
        let kept = std::fs::read_to_string(dir.path().join(SEEN_FILE)).unwrap();
        assert!(!kept.contains("Commenter") && !kept.contains("Lovely"));
    }

    #[test]
    fn a_thread_says_whether_the_comment_still_waits() {
        let mut root = c("1", false, "Lovely");
        root.replies = vec![c("2", true, "Thank you!"), c("3", false, "How?")];
        let mut threads = vec![root];
        assert_eq!(
            check_thread(&mut threads, "1"),
            ThreadCheck::Answered {
                reply_id: "2".into(),
                text: "Thank you!".into()
            }
        );
        assert_eq!(check_thread(&mut threads, "3"), ThreadCheck::Waiting);
        assert_eq!(check_thread(&mut threads, "2"), ThreadCheck::Ours);
        assert_eq!(check_thread(&mut threads, "9"), ThreadCheck::Gone);
    }

    #[test]
    fn a_sent_reply_is_found_after_its_comment_by_its_text() {
        let mut root = c("1", false, "Lovely");
        root.replies = vec![c("2", false, "Agreed"), c("3", true, " Thank you! ")];
        let threads = vec![root];
        assert_eq!(
            find_our_reply(&threads, "1", "Thank you!").as_deref(),
            Some("3")
        );
        assert_eq!(
            find_our_reply(&threads, "2", "Thank you!").as_deref(),
            Some("3")
        );
        assert_eq!(find_our_reply(&threads, "3", "Thank you!"), None);
        assert_eq!(find_our_reply(&threads, "1", "Other words"), None);
    }

    use crate::config::PlatformCfg;
    use std::path::{Path, PathBuf};

    /// The stand-in CLI and its answers, copied to a fresh directory.
    fn fake(dir: &Path, mode: &str) -> (Config, Store, PathBuf) {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fake-social");
        let cli = dir.join("cli");
        std::fs::create_dir_all(&cli).unwrap();
        for f in [
            "cli.sh",
            "thread.json",
            "thread-answered.json",
            "reply-dry.json",
            "reply-sent.json",
        ] {
            std::fs::copy(src.join(f), cli.join(f)).unwrap();
        }
        std::fs::write(cli.join("mode"), mode).unwrap();
        let program = cli.join("cli.sh");
        let p = PlatformCfg {
            name: "youtube".into(),
            program: program.display().to_string(),
            prefix: vec![],
            args: vec![],
            legacy: None,
            disabled: false,
            profile: None,
        };
        let cfg = Config {
            platforms: Some(vec![p]),
            ..Config::default()
        };
        (cfg, Store::open(&dir.join("data")).unwrap(), cli)
    }

    fn action() -> Action {
        Action {
            platform: "youtube".into(),
            post_id: "dummyVid001".into(),
            comment_id: "UgzDummyComment01".into(),
            text: "Thank you!".into(),
            like: false,
        }
    }

    fn sends(cli: &Path) -> usize {
        std::fs::read_to_string(cli.join("calls"))
            .unwrap_or_default()
            .lines()
            .filter(|l| l.contains("--force"))
            .count()
    }

    #[test]
    fn a_preview_rereads_the_thread_and_runs_only_the_dry_run() {
        let d = tempfile::tempdir().unwrap();
        let (cfg, store, cli) = fake(d.path(), "ok");
        let p = preview(&cfg, &store, &action()).unwrap();
        assert!(p.dry_run.dry_run);
        let calls = std::fs::read_to_string(cli.join("calls")).unwrap();
        assert!(
            calls.contains("comments list --json -- dummyVid001"),
            "{calls}"
        );
        assert!(calls.contains(
            "comments reply --json --dry-run -- dummyVid001 UgzDummyComment01 Thank you!"
        ));
        assert_eq!(sends(&cli), 0);
    }

    #[test]
    fn a_reply_is_sent_once_and_recorded() {
        let d = tempfile::tempdir().unwrap();
        let (cfg, store, cli) = fake(d.path(), "ok");
        let s = send(&cfg, &store, &action()).unwrap();
        assert_eq!(
            (s.outcome.as_str(), s.reply_id.as_deref()),
            ("sent", Some("UgzDummyReply01"))
        );
        let again = send(&cfg, &store, &action()).unwrap_err();
        assert_eq!(
            again.state, "answered",
            "the second send finds our reply in the thread"
        );
        assert_eq!(sends(&cli), 1);
        let log = store.reply_log(10).unwrap();
        assert_eq!((log.len(), log[0].outcome.as_str()), (1, "sent"));
    }

    #[test]
    fn a_comment_answered_meanwhile_is_not_answered_again() {
        let d = tempfile::tempdir().unwrap();
        let (cfg, store, cli) = fake(d.path(), "ok");
        preview(&cfg, &store, &action()).unwrap();
        std::fs::write(cli.join("answered"), "").unwrap();
        let r = send(&cfg, &store, &action()).unwrap_err();
        assert_eq!(r.state, "answered");
        assert!(r.detail.contains("UgzDummyReply01"));
        assert_eq!(sends(&cli), 0);
        assert!(
            store.reply_log(10).unwrap().is_empty(),
            "nothing was attempted"
        );
    }

    #[test]
    fn a_send_without_a_clear_answer_is_looked_up_never_retried() {
        let d = tempfile::tempdir().unwrap();
        let (cfg, store, cli) = fake(d.path(), "lost");
        let s = send(&cfg, &store, &action()).unwrap();
        assert_eq!(
            (s.outcome.as_str(), s.reply_id.as_deref()),
            ("sent", Some("UgzDummyReply01")),
            "{}",
            s.detail
        );
        assert_eq!(sends(&cli), 1);

        let d = tempfile::tempdir().unwrap();
        let (cfg, store, cli) = fake(d.path(), "refused");
        let s = send(&cfg, &store, &action()).unwrap();
        assert_eq!(s.outcome, "unknown");
        assert!(s.detail.contains("Not retried"));
        assert_eq!(sends(&cli), 1);
        let p = preview(&cfg, &store, &action()).unwrap();
        assert_eq!(
            p.earlier.len(),
            1,
            "the next preview shows the attempt whose fate is unknown"
        );
    }

    #[test]
    fn a_reply_goes_out_only_as_the_account_stored() {
        let d = tempfile::tempdir().unwrap();
        let (mut cfg, mut store, cli) = fake(d.path(), "ok");
        // The same stand-in behind two profiles of two accounts.
        let dir = d.path().join("profiled");
        std::fs::create_dir_all(&dir).unwrap();
        let script = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/profiled/cli.sh"
        );
        std::os::unix::fs::symlink(script, dir.join("tool")).unwrap();
        for name in ["work", "home"] {
            let body = format!(
                r#"case "$1 $2" in
  "accounts list") echo '{{"schema":"account-list/v1","items":[{{"platform":"youtube","id":"dummy-{name}","name":"Example Studio","followers":null,"following":null,"posts":null}}]}}' ;;
  "posts list") echo '{{"schema":"post-list/v1","items":[]}}' ;;
  *) exec {} "$@" ;;
esac"#,
                cli.join("cli.sh").display()
            );
            std::fs::write(dir.join(format!("tool-{name}")), body).unwrap();
        }
        cfg.platforms.as_mut().unwrap()[0].program = dir.join("tool").display().to_string();
        let hour = "2026-12-12T10:00:00Z";
        let stored = pk_cli_social::Account::new("youtube", "dummy-work", "Example Studio");
        store.store_accounts(&[stored], hour, hour).unwrap();

        assert_eq!(
            preview(&cfg, &store, &action()).unwrap_err().state,
            "profile"
        );
        cfg.set("profile.youtube", "home").unwrap();
        assert_eq!(
            preview(&cfg, &store, &action()).unwrap_err().state,
            "account"
        );
        assert_eq!(send(&cfg, &store, &action()).unwrap_err().state, "account");
        assert_eq!(sends(&cli), 0);
        assert!(store.reply_log(10).unwrap().is_empty());

        cfg.set("profile.youtube", "work").unwrap();
        preview(&cfg, &store, &action()).unwrap();
        assert_eq!(send(&cfg, &store, &action()).unwrap().outcome, "sent");
        let calls = std::fs::read_to_string(dir.join("calls")).unwrap();
        assert!(calls.contains(
            "comments reply --json --profile work --force -- dummyVid001 UgzDummyComment01 Thank you!"
        ));
        let asked = calls.matches("accounts list --json --profile work").count();
        assert_eq!(asked, 2, "for the preview, and again for the send");

        // `work` is signed in to the other account after that: the name is
        // the same, and nothing goes out as it.
        std::fs::copy(dir.join("tool-home"), dir.join("tool-work")).unwrap();
        assert_eq!(
            preview(&cfg, &store, &action()).unwrap_err().state,
            "account"
        );
        assert_eq!(send(&cfg, &store, &action()).unwrap_err().state, "account");
        assert_eq!(sends(&cli), 1);
        assert_eq!(store.reply_log(10).unwrap().len(), 1);

        // Nothing stored to compare with: not taken on trust.
        let empty = Store::open(&d.path().join("empty")).unwrap();
        let p = send(&cfg, &empty, &action()).unwrap_err();
        assert_eq!(p.state, "never");
        assert!(p.detail.contains("snapshot --platform youtube --again"));
        assert_eq!(sends(&cli), 1);
    }

    #[test]
    fn a_reply_the_cli_refuses_is_failed_and_says_nothing_was_sent() {
        let d = tempfile::tempdir().unwrap();
        let (cfg, store, _) = fake(d.path(), "denied");
        let s = send(&cfg, &store, &action()).unwrap();
        assert_eq!(s.outcome, "failed");
        assert!(s.detail.starts_with("nothing was sent"));
    }

    #[test]
    fn an_action_is_checked_before_anything_runs() {
        let a = Action {
            platform: "youtube".into(),
            post_id: "v".into(),
            comment_id: "c".into(),
            text: "  ".into(),
            like: false,
        };
        assert!(a.check().is_err());
        let long = Action {
            text: "x".repeat(2001),
            ..a.clone()
        };
        assert!(long.check().is_err());
        assert!(Action {
            text: "Thanks".into(),
            ..a
        }
        .check()
        .is_ok());
    }
}

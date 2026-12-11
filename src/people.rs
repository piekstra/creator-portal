//! Who comments, who follows, and each post's comment thread.
//!
//! A post's thread is read fresh with its platform tool's `comments list`,
//! only when a person opens the post or asks; followers come from the one
//! tool that lists them (`pixoo community followers` and `following`), and
//! only when asked. What was read is kept, one file per platform in the data
//! directory, so the people on a platform can be joined across its posts
//! without calling a tool. Every list carries the time it was read, and one
//! a tool cannot give is absent with the reason, never empty.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use pk_cli_core::CliError;
use pk_cli_social::{mark_answered, Comment};
use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::inbox::LOCK_WAIT;
use crate::kept;
use crate::platforms::{Cli, Follow, FollowRow, Problem};
use crate::runner::{self, FileLock, PlatformLock};
use crate::store;
use crate::views::PostRow;
use crate::watcher;

const SCHEMA: &str = "creator-portal-people/v1";
/// One refresh of a platform's people at a time; the underscore keeps the
/// name apart from any platform's lock.
const REFRESH_LOCK: &str = "_people-";
/// A refresh stops after this many posts in a row could not be read.
const FAILURES_IN_A_ROW: usize = 3;

/// One post's comments, as the platform's tool last gave them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Thread {
    pub read_at: String,
    /// The tool read only some of the post's comments.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub more: bool,
    pub comments: Vec<Comment>,
}

/// A list of followers, or of those followed, as last read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct FollowList {
    read_at: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    truncated: bool,
    people: Vec<FollowRow>,
}

/// What is kept for one platform.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Kept {
    schema: String,
    platform: String,
    #[serde(default)]
    threads: BTreeMap<String, Thread>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    followers: Option<FollowList>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    following: Option<FollowList>,
}

fn kept_path(data: &Path, platform: &str) -> PathBuf {
    data.join("people")
        .join(format!("{}.json", runner::safe_name(platform)))
}

fn load(data: &Path, platform: &str) -> Result<Kept, String> {
    const AGAIN: &str = "read the comments and followers again";
    let path = kept_path(data, platform);
    match kept::read(&path, "/schema", SCHEMA, AGAIN)? {
        Some(v) => serde_json::from_value(v).map_err(|e| kept::unusable(&path, e, AGAIN)),
        None => Ok(Kept::default()),
    }
}

/// Change what is kept for a platform. The caller holds the platform's lock,
/// so no other call's reading is lost. A copy that cannot be used is begun
/// again: the reading in hand is newer than anything in it.
fn keep(data: &Path, platform: &str, change: impl FnOnce(&mut Kept)) -> Result<(), CliError> {
    let path = kept_path(data, platform);
    if let Some(dir) = path.parent() {
        crate::paths::ensure_private_dir(dir)?;
    }
    let mut k = load(data, platform).unwrap_or_default();
    k.schema = SCHEMA.into();
    k.platform = platform.into();
    change(&mut k);
    let v = serde_json::to_value(&k).map_err(|e| CliError::Other(e.to_string()))?;
    kept::write(&path, &v)
}

fn lock(data: &Path, platform: &str, wait: Duration) -> Result<PlatformLock, Problem> {
    match PlatformLock::acquire(data, platform, wait) {
        Ok(Some(l)) => Ok(l),
        Ok(None) => Err(Problem::new(
            "busy",
            "another of the portal's calls on this platform is running; try again",
        )),
        Err(e) => Err(Problem::new("failed", e.to_string())),
    }
}

fn open(cfg: &Config, platform: &str) -> Result<Cli, Problem> {
    let p = cfg
        .platform(platform)
        .map_err(|e| Problem::new("invalid", e.to_string()))?;
    Cli::probe(&p)
}

// ---- one post's thread -------------------------------------------------------------

/// The thread as last read, without calling a tool.
pub fn kept_thread(data: &Path, platform: &str, post_id: &str) -> Result<Option<Thread>, String> {
    Ok(load(data, platform)?.threads.remove(post_id))
}

/// Read one post's thread now, and keep it.
pub fn read_thread(
    cfg: &Config,
    data: &Path,
    platform: &str,
    post_id: &str,
) -> Result<Thread, Problem> {
    let _lock = lock(data, platform, LOCK_WAIT)?;
    let cli = open(cfg, platform)?;
    fetch(&cli, data, platform, post_id)
}

fn fetch(cli: &Cli, data: &Path, platform: &str, post_id: &str) -> Result<Thread, Problem> {
    let got = cli.comments(post_id)?;
    let mut t = Thread {
        read_at: store::now(),
        more: got.more,
        comments: got.items,
    };
    t.comments.iter_mut().for_each(mark_answered);
    keep(data, platform, |k| {
        k.threads.insert(post_id.to_string(), t.clone());
    })
    .map_err(|e| Problem::new("failed", e.to_string()))?;
    Ok(t)
}

// ---- the people on every platform -----------------------------------------------------

#[derive(Debug, Serialize)]
pub struct People {
    pub platforms: Vec<PlatformPeople>,
    /// The watcher's follow-backs, newest first, and the platform they are on.
    pub follow_backs: Vec<watcher::Event>,
    pub watcher: bool,
    pub watcher_platform: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct PlatformPeople {
    pub platform: String,
    /// Absent until read; see `no_lists` for a tool that cannot list them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub followers: Option<ListRead>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub following: Option<ListRead>,
    /// Why this platform's followers cannot be listed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_lists: Option<String>,
    pub comments: CommentsRead,
    /// Everyone in the lists and the threads, one row each: the newest
    /// commenter first, then everyone else by name.
    pub people: Vec<Person>,
}

#[derive(Debug, Serialize)]
pub struct ListRead {
    pub read_at: String,
    pub count: usize,
    /// The list is cut short: someone missing from it may still be on it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}

/// What the commenters were counted from.
#[derive(Debug, Default, Serialize)]
pub struct CommentsRead {
    /// Posts whose thread was read.
    pub posts: usize,
    /// Posts with comments (or whose platform reports no count) not read yet.
    pub unread: usize,
    /// The oldest of those readings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oldest: Option<String>,
    /// Posts whose thread the platform or its tool cut short.
    pub cut: usize,
    /// Comments by other people in those threads.
    pub comments: usize,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Person {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Someone else's words, shown as text.
    pub name: String,
    /// Null when the lists read cannot tell.
    pub follows_you: Option<bool>,
    pub you_follow: Option<bool>,
    /// Comments in the threads read; null when none of theirs was found and
    /// not every thread was read whole, so there may be one.
    pub comments: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_comment_at: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub posts: Vec<CommentedPost>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct CommentedPost {
    pub post_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub comments: usize,
}

#[derive(Default)]
struct Row {
    id: Option<String>,
    name: String,
    follows_you: Option<bool>,
    you_follow: Option<bool>,
    comments: usize,
    last: Option<(Option<jiff::Timestamp>, String)>,
    posts: BTreeMap<String, usize>,
}

/// Everyone on one platform, joined by account id, or by name for a comment
/// that carries no id.
fn join(k: &Kept, posts: &[&PostRow], all_read: bool) -> Vec<Person> {
    let mut rows: BTreeMap<String, Row> = BTreeMap::new();
    let mut listed = |list: &Option<FollowList>, which: Follow| {
        for p in list.iter().flat_map(|l| &l.people) {
            let r = rows.entry(format!("id:{}", p.id)).or_default();
            r.id = Some(p.id.clone());
            r.name = p.name.clone();
            let (mine, theirs) = match which {
                Follow::Followers => (&mut r.follows_you, &mut r.you_follow),
                Follow::Following => (&mut r.you_follow, &mut r.follows_you),
            };
            *mine = Some(true);
            if theirs.is_none() {
                *theirs = p.mutual;
            }
        }
    };
    // Followers first: being in that list outranks the other list's null.
    listed(&k.followers, Follow::Followers);
    listed(&k.following, Follow::Following);

    for (post_id, t) in &k.threads {
        for c in t
            .comments
            .iter()
            .flat_map(|c| std::iter::once(c).chain(&c.replies))
        {
            if c.yours {
                continue;
            }
            let key = match &c.author_id {
                Some(id) => format!("id:{id}"),
                None => format!("name:{}", c.author),
            };
            let r = rows.entry(key).or_default();
            r.id = c.author_id.clone();
            r.comments += 1;
            *r.posts.entry(post_id.clone()).or_default() += 1;
            let at = c
                .created_at
                .as_ref()
                .map(|s| (s.parse::<jiff::Timestamp>().ok(), s.clone()));
            let newest = at > r.last;
            if r.name.is_empty() || (newest && r.follows_you.is_none() && r.you_follow.is_none()) {
                r.name = c.author.clone();
            }
            if newest {
                r.last = at;
            }
        }
    }

    // A whole list that does not hold someone says they are not on it.
    let whole = |l: &Option<FollowList>| l.as_ref().is_some_and(|l| !l.truncated);
    let titles: BTreeMap<&str, Option<&String>> = posts
        .iter()
        .map(|p| (p.id.as_str(), p.title.as_ref()))
        .collect();
    let mut rows: Vec<Row> = rows.into_values().collect();
    rows.sort_by(|a, b| {
        b.last
            .cmp(&a.last)
            .then(b.comments.cmp(&a.comments))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    rows.into_iter()
        .map(|r| {
            let known = r.id.is_some();
            let mut on: Vec<(String, usize)> = r.posts.into_iter().collect();
            on.sort_by_key(|x| std::cmp::Reverse(x.1));
            Person {
                follows_you: r
                    .follows_you
                    .or((known && whole(&k.followers)).then_some(false)),
                you_follow: r
                    .you_follow
                    .or((known && whole(&k.following)).then_some(false)),
                id: r.id,
                name: r.name,
                comments: (r.comments > 0 || all_read).then_some(r.comments),
                last_comment_at: r.last.map(|(_, s)| s),
                posts: on
                    .into_iter()
                    .map(|(post_id, comments)| CommentedPost {
                        title: titles.get(post_id.as_str()).copied().flatten().cloned(),
                        post_id,
                        comments,
                    })
                    .collect(),
            }
        })
        .collect()
}

/// A post whose thread is worth reading: one with comments, or whose
/// platform does not say.
fn has_comments(p: &PostRow) -> bool {
    p.counts.comments != Some(0)
}

fn comments_read(k: &Kept, posts: &[&PostRow]) -> CommentsRead {
    CommentsRead {
        posts: k.threads.len(),
        unread: posts
            .iter()
            .filter(|p| has_comments(p) && !k.threads.contains_key(&p.id))
            .count(),
        oldest: k.threads.values().map(|t| t.read_at.clone()).min(),
        cut: k
            .threads
            .values()
            .filter(|t| t.more || t.comments.iter().any(|c| c.replies_cut))
            .count(),
        comments: k
            .threads
            .values()
            .flat_map(|t| &t.comments)
            .flat_map(|c| std::iter::once(c).chain(&c.replies))
            .filter(|c| !c.yours)
            .count(),
    }
}

/// Everyone, from what is kept: calls no tool.
pub fn view(cfg: &Config, posts: &[PostRow], data: &Path) -> People {
    let mut out = People {
        platforms: Vec::new(),
        follow_backs: watcher::follow_backs(cfg),
        watcher: cfg.watcher_log.is_some(),
        watcher_platform: cfg.watcher_platform(),
        problems: Vec::new(),
    };
    for p in cfg.platforms() {
        let k = load(data, &p.name).unwrap_or_else(|e| {
            out.problems.push(e);
            Kept::default()
        });
        let on: Vec<&PostRow> = posts.iter().filter(|x| x.platform == p.name).collect();
        let read = |l: &Option<FollowList>| {
            l.as_ref().map(|l| ListRead {
                read_at: l.read_at.clone(),
                count: l.people.len(),
                truncated: l.truncated,
            })
        };
        let comments = comments_read(&k, &on);
        let all_read = comments.posts > 0 && comments.unread == 0 && comments.cut == 0;
        out.platforms.push(PlatformPeople {
            followers: read(&k.followers),
            following: read(&k.following),
            no_lists: (!Cli::lists_follows(&p))
                .then(|| format!("{} has no command that lists followers", p.program)),
            comments,
            people: join(&k, &on, all_read),
            platform: p.name,
        });
    }
    out
}

// ---- refreshing --------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// Every post's thread.
    Comments,
    /// The followers and those followed.
    Followers,
}

#[derive(Debug, Default, Serialize)]
pub struct Refreshed {
    pub platform: String,
    /// Posts' threads read, of how many.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub posts: Option<(usize, usize)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub followers: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub following: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<String>,
}

/// Whether the next call would meet the same problem. A call that waits on
/// the Keychain ends as `timeout` or `signin`: another would only raise
/// another dialog, so nothing more is asked.
fn stops(p: &Problem) -> bool {
    !matches!(p.state, "failed" | "unavailable")
}

/// Read a platform's comments or followers again, because a person asked.
/// The platform's lock is taken for each call, so a reply or the hourly
/// snapshot waits for one call at most.
pub fn refresh(
    cfg: &Config,
    posts: &[PostRow],
    data: &Path,
    platform: &str,
    what: What,
) -> Refreshed {
    let mut r = Refreshed {
        platform: platform.into(),
        ..Refreshed::default()
    };
    let name = format!("{REFRESH_LOCK}{platform}");
    let _one = match FileLock::acquire(data, &name, Duration::from_secs(1)) {
        Ok(Some(l)) => l,
        Ok(None) => {
            r.problems.push(
                "busy: this platform's people are being read already; ask again when that is done"
                    .into(),
            );
            return r;
        }
        Err(e) => {
            r.problems.push(e.to_string());
            return r;
        }
    };
    let cli = match lock(data, platform, LOCK_WAIT).and_then(|_lock| open(cfg, platform)) {
        Ok(c) => c,
        Err(p) => {
            r.problems.push(p.detail);
            return r;
        }
    };
    match what {
        What::Comments => read_every_thread(&cli, posts, data, &mut r),
        What::Followers => read_follows(&cli, data, &mut r),
    }
    r
}

fn read_every_thread(cli: &Cli, posts: &[PostRow], data: &Path, r: &mut Refreshed) {
    let platform = r.platform.clone();
    let mut wanted: Vec<&PostRow> = posts
        .iter()
        .filter(|p| p.platform == platform && has_comments(p))
        .collect();
    // Newest first, so a read that stops part-way has the posts people are on now.
    wanted.sort_by(|a, b| b.published_at.cmp(&a.published_at));
    let (mut read, mut in_a_row) = (0, 0);
    for p in &wanted {
        let got =
            lock(data, &platform, LOCK_WAIT).and_then(|_lock| fetch(cli, data, &platform, &p.id));
        match got {
            Ok(_) => {
                read += 1;
                in_a_row = 0;
            }
            Err(problem) => {
                in_a_row += 1;
                let what = p.title.as_deref().unwrap_or(&p.id);
                r.problems.push(format!("{what}: {}", problem.detail));
                if stops(&problem) || in_a_row == FAILURES_IN_A_ROW {
                    r.problems
                        .push("stopped there; the rest keep what was read before".into());
                    break;
                }
            }
        }
    }
    r.posts = Some((read, wanted.len()));
}

fn read_follows(cli: &Cli, data: &Path, r: &mut Refreshed) {
    if !Cli::lists_follows(&cli.cfg) {
        r.problems.push(format!(
            "{} has no command that lists followers",
            cli.cfg.program
        ));
        return;
    }
    let platform = r.platform.clone();
    for which in [Follow::Followers, Follow::Following] {
        let got = lock(data, &platform, LOCK_WAIT).and_then(|_lock| {
            let (people, truncated) = cli.follows(which)?;
            let n = people.len();
            let list = FollowList {
                read_at: store::now(),
                truncated,
                people,
            };
            keep(data, &platform, |k| match which {
                Follow::Followers => k.followers = Some(list),
                Follow::Following => k.following = Some(list),
            })
            .map_err(|e| Problem::new("failed", e.to_string()))?;
            Ok(n)
        });
        match (which, got) {
            (Follow::Followers, Ok(n)) => r.followers = Some(n),
            (Follow::Following, Ok(n)) => r.following = Some(n),
            (_, Err(p)) => {
                let stop = stops(&p);
                r.problems.push(p.detail);
                if stop {
                    break;
                }
            }
        }
    }
}

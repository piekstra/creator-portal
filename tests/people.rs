//! Comments and people from outside, through a stand-in Pixoo tool that
//! logs every call. Nothing here runs a real tool or reads a real file, and
//! everyone in it is invented.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

struct Env {
    _dir: tempfile::TempDir,
    root: PathBuf,
    tools: PathBuf,
}

fn fixture(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(path)
}

impl Env {
    /// A store of three invented Divoom posts (two with comments), and one
    /// platform more whose tool has no follower list.
    fn new() -> Env {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let tools = root.join("tools");
        std::fs::create_dir_all(&tools).unwrap();
        for f in std::fs::read_dir(fixture("people")).unwrap() {
            let f = f.unwrap();
            std::fs::copy(f.path(), tools.join(f.file_name())).unwrap();
        }
        let at = jiff::Timestamp::now() - jiff::SignedDuration::from_hours(1);
        let line = json!({"v": 1, "at": at.to_string(), "followers": 3, "posts": [
            {"id": 900001, "title": "Example Lantern", "posted": "2026-11-19T13:00:00Z", "likes": 3, "comments": 3, "views": 40},
            {"id": 900002, "title": "Snowy Harbour", "posted": "2026-11-20T16:00:00Z", "likes": 12, "comments": 2, "views": 120},
            {"id": 900003, "title": "Snowy Harbour Clock Face", "posted": "2026-11-20T16:05:00Z", "likes": 0, "comments": 0, "views": 0}
        ]});
        std::fs::write(root.join("stats.jsonl"), format!("{line}\n")).unwrap();
        let cfg = |platforms: Value| {
            json!({
                "watcher_stats": root.join("stats.jsonl").display().to_string(),
                "watcher_log": root.join("events.log").display().to_string(),
                "platforms": platforms,
            })
            .to_string()
        };
        // The posts come from the watcher's log, so the tool is not called.
        std::fs::write(root.join("config.json"), cfg(json!([]))).unwrap();
        let e = Env {
            _dir: dir,
            root: root.clone(),
            tools: tools.clone(),
        };
        let out = e.cmd().arg("snapshot").output().unwrap();
        assert!(out.status.success(), "{out:?}");
        let platforms = json!([
            {"name": "divoom", "program": tools.join("pixoo.sh").display().to_string(), "prefix": ["community"], "legacy": "pixoo-community"},
            {"name": "youtube", "program": tools.join("no-such-tool").display().to_string()},
        ]);
        std::fs::write(root.join("config.json"), cfg(platforms)).unwrap();
        e
    }

    fn cmd(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_creator-portal"));
        c.env("CREATOR_PORTAL_DATA", self.root.join("data"))
            .env("CREATOR_PORTAL_CONFIG", self.root.join("config.json"))
            .env("PATH", "/usr/bin:/bin");
        c
    }

    fn json(&self, args: &[&str]) -> (i32, Value) {
        let out = self.cmd().arg("--json").args(args).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        let v = serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("{args:?}: not one JSON document ({e}): {text}"));
        (out.status.code().unwrap_or(-1), v)
    }

    fn mode(&self, mode: &str) {
        std::fs::write(self.tools.join("mode"), mode).unwrap();
    }

    fn calls(&self, about: &str) -> usize {
        std::fs::read_to_string(self.tools.join("calls"))
            .unwrap_or_default()
            .lines()
            .filter(|l| l.contains(about))
            .count()
    }

    fn person(&self, name: &str) -> Value {
        let (_, v) = self.json(&["people"]);
        v["platforms"][0]["people"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == name)
            .unwrap_or_else(|| panic!("no {name} in {v}"))
            .clone()
    }
}

#[test]
fn a_thread_is_read_once_per_ask_and_kept() {
    let e = Env::new();
    assert_eq!(e.json(&["comments", "divoom", "900001", "--kept"]).0, 4);
    assert_eq!(e.calls(""), 0, "a kept copy calls no tool");

    let (code, v) = e.json(&["comments", "divoom", "900001"]);
    assert_eq!(code, 0, "{v}");
    let c = &v["thread"]["comments"][0];
    assert_eq!(c["text"], "Lovely colours <b>here</b>", "words as written");
    assert_eq!(
        (&c["likes"], &c["answered"], &c["our_reply"]["text"]),
        (&json!(2), &json!(true), &json!("Thank you!"))
    );
    assert_eq!(c["replies"][0]["yours"], true);
    assert_eq!(c["replies"][0]["likes"], Value::Null, "unreported, not 0");
    assert_eq!(
        c["replies"][1]["answered"], false,
        "a reply after ours waits again"
    );
    assert_eq!(e.calls("comments list"), 1);

    let (_, kept) = e.json(&["comments", "divoom", "900001", "--kept"]);
    assert_eq!(kept["thread"], v["thread"]);
    assert_eq!(e.calls("comments list"), 1);
}

#[test]
fn people_are_joined_across_posts_and_lists() {
    let e = Env::new();
    let (code, v) = e.json(&["people"]);
    assert_eq!(code, 0);
    let d = &v["platforms"][0];
    assert!(d["followers"].is_null() && d["no_lists"].is_null());
    assert_eq!(
        (&d["comments"]["posts"], &d["comments"]["unread"]),
        (&json!(0), &json!(2)),
        "a post with no comments is not waited for"
    );
    assert!(v["platforms"][1]["no_lists"].is_string(), "said, not empty");
    assert_eq!(e.calls(""), 0, "the view runs nothing");

    let (code, r) = e.json(&["people", "refresh", "divoom", "--comments", "--followers"]);
    assert_eq!(code, 0, "{r}");
    assert_eq!(r["done"][0]["posts"], json!([2, 2]));
    assert_eq!(r["done"][1]["followers"], 2);
    assert_eq!(
        (e.calls("comments list"), e.calls("900003")),
        (2, 0),
        "each post with comments, once"
    );

    let a = e.person("Commenter A");
    assert_eq!(
        (&a["comments"], &a["follows_you"], &a["you_follow"]),
        (&json!(2), &json!(true), &json!(true)),
        "one person, by account id, whatever the name at the time"
    );
    assert_eq!(a["last_comment_at"], "2026-12-05T15:00:00Z");
    assert_eq!(a["posts"].as_array().unwrap().len(), 2);

    let b = e.person("Commenter B");
    assert_eq!(b["comments"], 1, "a reply under a comment counts");
    assert_eq!(b["follows_you"], false, "the whole list does not hold them");
    assert_eq!(b["you_follow"], Value::Null, "that list was cut short");

    let c = e.person("Follower C");
    assert_eq!(
        (&c["follows_you"], &c["you_follow"], &c["comments"]),
        (&json!(true), &json!(false), &Value::Null),
        "one thread was cut short, so no comment of theirs is not known to be 0"
    );
    assert_eq!(
        e.person("Example Artist")["follows_you"],
        false,
        "the followers list answers what the other left null"
    );
    let d = e.person("Commenter D");
    assert!(d["follows_you"].is_null(), "no account id: cannot tell");
    assert!(d["last_comment_at"].is_null());

    let (_, v) = e.json(&["people"]);
    let d = &v["platforms"][0];
    assert_eq!(
        d["people"][0]["name"], "Commenter A",
        "newest comment first"
    );
    assert_eq!(
        (
            &d["comments"]["cut"],
            &d["comments"]["comments"],
            &d["comments"]["unread"]
        ),
        (&json!(1), &json!(4), &json!(0)),
        "ours are not counted"
    );
    assert_eq!(d["following"]["truncated"], true);
    assert!(
        !v.to_string().contains("Example Studio"),
        "we are not one of our own commenters"
    );
}

#[test]
fn a_sign_in_that_fails_is_asked_for_once() {
    let e = Env::new();
    e.mode("signin");
    let out = e
        .cmd()
        .args(["people", "refresh", "divoom", "--comments", "--followers"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(5), "{out:?}");
    assert_eq!(
        (e.calls("comments list"), e.calls("followers")),
        (1, 0),
        "each call could raise a dialog: it stops at the first"
    );
    let (code, v) = e.json(&["people", "refresh", "divoom", "--comments"]);
    assert_eq!(code, 5, "and the document that says why is the only one");
    assert!(v["done"][0]["problems"][0]
        .as_str()
        .unwrap()
        .contains("the sign-in was refused"));
}

#[test]
fn a_post_that_cannot_be_read_does_not_cost_the_others() {
    let e = Env::new();
    std::fs::remove_file(e.tools.join("thread-900002.json")).unwrap();
    let out = e
        .cmd()
        .args(["--json", "people", "refresh", "divoom", "--comments"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(5));
    assert_eq!(e.person("Commenter B")["comments"], 1);
    let (_, v) = e.json(&["people"]);
    assert_eq!(v["platforms"][0]["comments"]["unread"], 1);
}

#[test]
fn a_follow_back_in_the_watcher_s_log_names_its_person() {
    let e = Env::new();
    const DAY: &str = "2026-12-09";
    std::fs::write(
        e.root.join("events.log"),
        format!("{DAY} 10:05 FOLLOWED_BACK Follower C (user 900073)\n{DAY} 10:06 RESUMED\n"),
    )
    .unwrap();
    let (_, v) = e.json(&["people"]);
    assert_eq!(v["watcher_platform"], "divoom");
    assert_eq!(v["follow_backs"].as_array().unwrap().len(), 1);
    assert_eq!(v["follow_backs"][0]["user_id"], "900073");
}

#[test]
fn a_kept_file_that_cannot_be_used_is_never_written_over() {
    let e = Env::new();
    e.json(&["comments", "divoom", "900001"]);
    let dir = e.root.join("data/people");
    let newer = "{\"schema\": \"creator-portal-people/v9\"}";
    std::fs::write(dir.join("divoom.json"), newer).unwrap();

    let (code, v) = e.json(&["people"]);
    assert_eq!(code, 0);
    assert!(v["problems"][0].as_str().unwrap().contains("v9"));

    let asked = e.calls("comments list");
    let (code, v) = e.json(&["comments", "divoom", "900002"]);
    assert_ne!(code, 0, "one post's comments are not worth the copy: {v}");
    assert_eq!(e.calls("comments list"), asked, "refused before the tool");
    let kept = std::fs::read_to_string(dir.join("divoom.json")).unwrap();
    assert_eq!(kept, newer);

    e.mode("signin");
    e.json(&["people", "refresh", "divoom", "--comments"]);
    let kept = std::fs::read_to_string(dir.join("divoom.json")).unwrap();
    assert_eq!(kept, newer, "nothing was read, so nothing takes its place");
    e.mode("ok");

    let (code, r) = e.json(&["people", "refresh", "divoom", "--comments", "--followers"]);
    assert_eq!(code, 0, "{r}");
    let aside = r["done"][0]["set_aside"].as_str().unwrap();
    assert_eq!(std::fs::read_to_string(aside).unwrap(), newer);
    assert!(r["done"][1]["set_aside"].is_null(), "the new one is usable");
    let (_, v) = e.json(&["people"]);
    assert_eq!(v["problems"].as_array().unwrap().len(), 1, "{v}");
    assert!(v["problems"][0].as_str().unwrap().starts_with(aside));
    assert_eq!(v["platforms"][0]["comments"]["posts"], 2);
}

#[test]
fn a_kept_file_that_cannot_be_read_now_stays() {
    let e = Env::new();
    // A folder in its place: there, and not readable as a file.
    let there = e.root.join("data/people/divoom.json");
    std::fs::create_dir_all(&there).unwrap();
    let (code, _) = e.json(&["people", "refresh", "divoom", "--followers"]);
    assert_eq!(code, 5);
    assert_eq!(e.calls("followers"), 0, "no tool is asked");
    assert!(there.is_dir(), "not known to be unusable, so not moved");
}

#[test]
fn a_copy_kept_by_the_first_release_is_still_read() {
    let e = Env::new();
    let dir = e.root.join("data/people");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(fixture("kept/people-v1.json"), dir.join("divoom.json")).unwrap();
    let (_, v) = e.json(&["people"]);
    assert!(v["problems"].is_null(), "{v}");
    assert_eq!(v["platforms"][0]["comments"]["comments"], 2);
    assert_eq!(v["platforms"][0]["followers"]["count"], 1);
    let (code, v) = e.json(&["comments", "divoom", "900001", "--kept"]);
    assert_eq!(code, 0, "{v}");
    let c = &v["thread"]["comments"][0];
    assert_eq!(c["our_reply"]["text"], "Thank you!");
    assert_eq!(c["later_field"], "kept", "a tool's own extra field stays");
}

#[test]
fn a_thread_whose_post_is_gone_is_not_counted_and_is_dropped() {
    let e = Env::new();
    e.json(&["people", "refresh", "divoom", "--comments", "--followers"]);
    let file = e.root.join("data/people/divoom.json");
    let read = || -> Value { serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap() };
    let mut kept = read();
    let mut gone = kept["threads"]["900001"].clone();
    gone["comments"][0]["author_id"] = json!("900099");
    gone["comments"][0]["author"] = json!("Commenter Gone");
    kept["threads"]["900098"] = gone;
    std::fs::write(&file, kept.to_string()).unwrap();

    let (_, v) = e.json(&["people"]);
    assert_eq!(v["platforms"][0]["comments"]["posts"], 2);
    assert!(!v.to_string().contains("Commenter Gone"));

    let (code, _) = e.json(&["people", "refresh", "divoom", "--followers"]);
    assert_eq!(code, 0);
    let threads = read()["threads"].as_object().unwrap().clone();
    assert_eq!(threads.keys().collect::<Vec<_>>(), ["900001", "900002"]);
}

#[test]
fn a_count_of_no_comments_stands_for_a_while() {
    let e = Env::new();
    // Neither thread cut short: the post counted at 0 is the only one unread.
    let whole = std::fs::read(e.tools.join("thread-900001.json")).unwrap();
    std::fs::write(e.tools.join("thread-900002.json"), whole).unwrap();
    e.json(&["people", "refresh", "divoom", "--comments", "--followers"]);
    let (_, v) = e.json(&["people"]);
    let c = &v["platforms"][0]["comments"];
    assert_eq!((&c["none"], &c["unread"]), (&json!(1), &json!(0)), "{v}");
    assert!(c["none_as_of"].is_string(), "with when it was counted");
    assert_eq!(e.person("Follower C")["comments"], 0);

    let old = jiff::Timestamp::now() - jiff::SignedDuration::from_hours(30);
    rusqlite::Connection::open(e.root.join("data/portal.db"))
        .unwrap()
        .execute("UPDATE counts SET at = ?1", [old.to_string()])
        .unwrap();
    assert!(
        e.person("Follower C")["comments"].is_null(),
        "counted a day before the comments were read: they may have written since"
    );
}

#[test]
fn what_is_kept_is_deleted_only_when_asked_for() {
    let e = Env::new();
    let (code, v) = e.json(&["people", "forget", "divoom"]);
    assert_eq!((code, &v["would_delete"]), (0, &json!([])), "{v}");

    e.json(&["people", "refresh", "divoom", "--followers"]);
    let file = e.root.join("data/people/divoom.json");
    let other = file.with_file_name("youtube.json");
    std::fs::copy(&file, &other).unwrap();
    let aside = file.with_file_name("divoom.set-aside-earlier.json");
    std::fs::copy(&file, &aside).unwrap();

    let (code, _) = e.json(&["people", "forget", "divoom"]);
    assert_eq!(code, 6, "it must be confirmed");
    let (code, v) = e.json(&["people", "forget", "divoom", "--dry-run"]);
    assert_eq!(code, 0);
    assert_eq!(v["would_delete"].as_array().unwrap().len(), 2);
    assert!(file.exists() && aside.exists());

    let calls = e.calls("");
    let (code, v) = e.json(&["people", "forget", "divoom", "--force"]);
    assert_eq!(code, 0);
    assert_eq!(v["deleted"].as_array().unwrap().len(), 2);
    assert!(!file.exists() && !aside.exists() && other.exists());
    assert_eq!(e.calls(""), calls, "no tool is run");
}

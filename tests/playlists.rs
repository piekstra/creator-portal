//! `playlists` from outside: the plan's file joined to stored posts, the
//! flow document, and the account's lists, with stand-in tools that log
//! every call. Nothing here runs a real tool or reads a real file.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

struct Env {
    _dir: tempfile::TempDir,
    root: PathBuf,
    tools: PathBuf,
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

impl Env {
    /// A store holding three invented Divoom posts (imported from a watcher
    /// log), the fixture calendar and ledger, and the playlist fixtures.
    fn new() -> Env {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let tools = root.join("tools");
        std::fs::create_dir_all(&tools).unwrap();
        for f in ["pixoo.sh", "flow.sh", "flow.json"] {
            std::fs::copy(fixtures().join("playlists").join(f), tools.join(f)).unwrap();
        }
        let at = jiff::Timestamp::now() - jiff::SignedDuration::from_hours(1);
        let line = json!({"v": 1, "at": at.to_string(), "followers": 3, "posts": [
            {"id": 900001, "title": "Example Lantern", "posted": "2026-11-19T13:00:00Z", "likes": 3, "comments": 2, "views": 40},
            {"id": 900002, "title": "Snowy Harbour", "posted": "2026-11-20T16:00:00Z", "likes": 12, "comments": 1, "views": 120},
            {"id": 900003, "title": "Snowy Harbour Clock Face", "posted": "2026-11-20T16:05:00Z", "likes": 0, "comments": 0, "views": 0}
        ]});
        std::fs::write(root.join("stats.jsonl"), format!("{line}\n")).unwrap();
        let e = Env {
            _dir: dir,
            root,
            tools,
        };
        e.write_config(json!({}));
        let out = e.cmd().arg("snapshot").output().unwrap();
        assert!(out.status.success(), "{out:?}");
        e
    }

    fn write_config(&self, extra: Value) {
        let mut cfg = json!({
            "plan_dir": fixtures().display().to_string(),
            "ledgers": [{"path": fixtures().join("ledger.json").display().to_string(), "platform": "divoom", "id_key": "gallery_id"}],
            "watcher_stats": self.root.join("stats.jsonl").display().to_string(),
            "platforms": [],
            "playlists": fixtures().join("playlists/plan.json").display().to_string(),
            "playlist_library": fixtures().join("playlists/library.json").display().to_string(),
            "flow_tool": [self.tools.join("flow.sh").display().to_string()],
            "pixoo": self.tools.join("pixoo.sh").display().to_string(),
        });
        for (k, v) in extra.as_object().unwrap() {
            cfg[k] = v.clone();
        }
        std::fs::write(self.root.join("config.json"), cfg.to_string()).unwrap();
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
        let v = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
        (out.status.code().unwrap_or(-1), v)
    }

    fn calls(&self, file: &str) -> Vec<String> {
        std::fs::read_to_string(self.tools.join(file))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }
}

#[test]
fn the_view_joins_items_to_posts_and_runs_no_tool() {
    let e = Env::new();
    let (code, v) = e.json(&["playlists"]);
    assert_eq!(code, 0, "{v}");
    let evenings = &v["playlists"][0];
    assert_eq!(evenings["name"], "Example Evenings");
    let ids: Vec<&str> = evenings["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["post_id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        ["900001", "900002", "900099"],
        "by id, by title, unknown"
    );
    assert_eq!(evenings["items"][0]["design"], "example-lantern");
    assert!(
        evenings["items"][2]["counts"].is_null(),
        "never stored: no counts, not zeros"
    );
    assert_eq!(
        (
            &evenings["totals"]["views"],
            &evenings["totals"]["shares"],
            &evenings["stored"]
        ),
        (&json!(160), &Value::Null, &json!(2)),
        "summed over stored items; a count none reports stays null"
    );
    assert!(evenings["as_of"].is_string());
    assert_eq!(evenings["soundtrack"], "soundtrack-example-evenings");
    assert_eq!(v["playlists"][1]["hidden"], true);
    assert!(v["playlists"][1]["soundtrack"].is_null());
    let page = &v["custom_pages"][0];
    assert_eq!(
        (&page["page"], &page["seconds"], &page["pingpong"]),
        (&json!(1), &json!(30), &json!(true))
    );
    assert!(v["flow"].is_null() && v["live_read_at"].is_null());
    assert!(
        e.calls("calls").is_empty() && e.calls("flow-calls").is_empty(),
        "a view runs nothing"
    );
}

#[test]
fn refresh_measures_cuts_without_signing_in_and_reads_the_account_only_with_live() {
    let e = Env::new();
    let (code, r) = e.json(&["playlists", "refresh"]);
    assert_eq!((code, &r["flow"]), (0, &json!(0)), "{r}");
    assert!(r["live"].is_null());
    assert!(
        e.calls("calls").is_empty(),
        "no --live: the Pixoo tool is not called"
    );
    let flow_call = e.calls("flow-calls").join("\n");
    assert!(
        flow_call.contains("flow --json --suggest --file") && flow_call.contains("--posts"),
        "{flow_call}"
    );
    let posts: Value = serde_json::from_str(
        &std::fs::read_to_string(e.root.join("data/playlists-posts.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(posts["schema"], "pixoo-community-posts/v1");
    assert_eq!(posts["posts"].as_array().unwrap().len(), 3);

    let (_, v) = e.json(&["playlists"]);
    assert_eq!(v["flow"]["thresholds"]["overall"], 35);
    assert_eq!(v["playlists"][0]["flow"]["largest"], 41.5);
    assert_eq!(v["custom_pages"][0]["flow"]["steps"][0]["jarring"], true);

    // Exit 1 (membership differs) still keeps the document.
    std::fs::write(e.tools.join("flow-exit"), "1").unwrap();
    let (code, r) = e.json(&["playlists", "refresh"]);
    assert_eq!((code, &r["flow"]), (0, &json!(1)));
    // Exit 2 is a failure, and the last good document stays.
    std::fs::write(e.tools.join("flow-exit"), "2").unwrap();
    let (code, r) = e.json(&["playlists", "refresh"]);
    assert_eq!(code, 5);
    assert!(
        r["problems"].as_array().is_some_and(|p| !p.is_empty()),
        "one document, saying what failed: {r}"
    );
    assert_eq!(e.json(&["playlists"]).1["flow"]["exit"], 1);

    let (code, r) = e.json(&["playlists", "refresh", "--live"]);
    assert_ne!(code, 0, "the flow still fails: {r}");
    assert_eq!(
        e.calls("calls"),
        [
            "playlist list --json",
            "playlist show 7001 --json",
            "playlist show 7002 --json"
        ]
    );
    let (_, v) = e.json(&["playlists"]);
    assert!(v["live_read_at"].is_string());
    let live = &v["playlists"][0]["live"];
    assert_eq!(live["play_id"], 7001);
    assert_eq!(
        live["missing"],
        json!([{"id": "900002", "title": "Snowy Harbour"}, {"id": "900099"}]),
        "planned, not on the account"
    );
    assert_eq!(
        live["extra"],
        json!([{"id": "900050", "title": "Example Elsewhere"}]),
        "on the account, not planned"
    );
}

/// The account's lists are read as the profile of the platform they are on,
/// and a tool that wants one says the portal's own command.
#[test]
fn the_account_s_lists_are_read_with_the_platform_s_profile() {
    let e = Env::new();
    let tool = e.root.join("profiled");
    std::fs::create_dir_all(&tool).unwrap();
    std::os::unix::fs::symlink(fixtures().join("profiled/cli.sh"), tool.join("pixoo")).unwrap();
    let hand_on = |name: &str, post: u32| {
        let body = format!(
            r#"case "$1 $2" in
  "community accounts") echo '{{"schema":"account-list/v1","items":[]}}' ;;
  "community posts") echo '{{"schema":"post-list/v1","items":[{{"platform":"divoom","id":"{post}","views":1,"likes":0,"comments":0,"shares":null,"saves":null}}]}}' ;;
  *) exec {} "$@" ;;
esac"#,
            e.tools.join("pixoo.sh").display()
        );
        std::fs::write(tool.join(format!("tool-{name}")), body).unwrap();
    };
    hand_on("work", 900001); // a post the watcher's log stored
    hand_on("home", 900090);
    let program = tool.join("pixoo").display().to_string();
    e.write_config(json!({
        "pixoo": program, "flow_tool": [],
        "platforms": [{"name": "divoom", "program": program, "prefix": ["community"]}],
    }));
    let set = |name: &str| assert_eq!(e.json(&["config", "set", "profile.divoom", name]).0, 0);
    let refresh = || e.json(&["playlists", "refresh", "--live"]);

    let (code, v) = refresh();
    assert_eq!(code, 5);
    let said = v["problems"][0].as_str().unwrap();
    assert!(
        said.contains("run `creator-portal config set profile.divoom <NAME>`"),
        "{said}"
    );
    set("home");
    let (code, v) = refresh();
    assert_eq!(code, 5);
    let said = v["problems"][0].as_str().unwrap();
    assert!(
        said.contains("neither the account nor any post stored"),
        "{said}"
    );
    assert!(e.calls("calls").is_empty(), "another account's lists");

    set("work");
    let (code, v) = refresh();
    assert_eq!((code, v["live"].as_i64()), (0, Some(2)), "{v}");
    let calls = std::fs::read_to_string(tool.join("calls")).unwrap();
    for call in [
        "playlist list --json --profile work",
        "playlist show 7001 --json --profile work",
        "playlist show 7002 --json --profile work",
    ] {
        assert!(calls.lines().any(|l| l == call), "{call}: {calls}");
    }

    // `work` signed in to the other account since, with the platform on and
    // then disabled: the lists kept stay as they are.
    let kept = || {
        let mut v = e.json(&["playlists"]).1;
        v.as_object_mut().unwrap().remove("generated_at");
        v
    };
    let before = kept();
    assert!(before["live_read_at"].is_string(), "{before}");
    std::fs::copy(tool.join("tool-home"), tool.join("tool-work")).unwrap();
    let read_before = e.calls("calls").len();
    for (disabled, name) in [(false, "divoom"), (true, "divoom"), (false, "youtube")] {
        e.write_config(json!({
            "pixoo": program, "flow_tool": [], "profiles": {"divoom": "work"},
            "platforms": [{"name": name, "program": program, "prefix": ["community"], "disabled": disabled}],
        }));
        let (code, v) = refresh();
        assert_eq!(code, 5);
        let said = v["problems"][0].as_str().unwrap();
        let why = match name {
            "divoom" => "neither the account nor any post stored",
            _ => "is not in the platform list",
        };
        assert!(said.contains(why), "{said}");
        assert_eq!(kept()["live_read_at"], before["live_read_at"]);
    }
    assert_eq!(e.calls("calls").len(), read_before, "no list was read");
}

#[test]
fn no_playlists_file_is_said_not_failed() {
    let e = Env::new();
    e.write_config(json!({"playlists": null}));
    let (code, v) = e.json(&["playlists"]);
    assert_eq!(code, 0);
    assert!(v["playlists"].as_array().unwrap().is_empty());
    assert!(v["problems"][0]
        .as_str()
        .unwrap()
        .contains("config set playlists"));
    e.write_config(json!({"playlists": fixtures().join("ledger.json").display().to_string()}));
    let (code, v) = e.json(&["playlists"]);
    assert_eq!(code, 0);
    assert!(!v["problems"].as_array().unwrap().is_empty(), "{v}");
}

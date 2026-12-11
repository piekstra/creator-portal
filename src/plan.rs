//! The library's own records, read by path from the config: the plan's
//! calendar (`calendar.yaml`: dated entries, each a design with its series
//! and a planned time per platform) and publish ledgers (which post on a
//! platform is which design). The portal joins posts to designs from these
//! and from links made by hand, never from what a post says about itself.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use jiff::{civil::DateTime, tz::TimeZone, Timestamp};
use pk_cli_core::CliError;
use saphyr::{LoadableYamlNode, ScalarOwned, YamlOwned};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::config::LedgerCfg;
use crate::paths;
use crate::store::stamp;

#[derive(Debug, Clone, Serialize)]
pub struct SeriesInfo {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
}

/// One planned post of an entry, on one platform.
#[derive(Debug, Clone, Serialize)]
pub struct Slot {
    pub platform: String,
    /// As written in the calendar, in its time zone.
    pub planned_local: String,
    /// The same moment in UTC, RFC 3339, when it parses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub planned_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    /// The post that went out, when the calendar records it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub post_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub date: String,
    pub design: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    pub slots: Vec<Slot>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Calendar {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
    /// The day the plan starts posting on each platform (YYYY-MM-DD).
    pub starts: BTreeMap<String, String>,
    pub series: BTreeMap<String, SeriesInfo>,
    pub entries: Vec<Entry>,
    /// What in the file could not be read, said beside the views.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

impl Calendar {
    pub fn series_title(&self, slug: &str) -> String {
        self.series
            .get(slug)
            .map(|s| s.title.clone())
            .unwrap_or_else(|| slug.to_string())
    }

    /// The calendar's time zone, or this machine's.
    pub fn tz(&self) -> TimeZone {
        self.timezone
            .as_deref()
            .and_then(|n| TimeZone::get(n).ok())
            .unwrap_or_else(TimeZone::system)
    }
}

/// `calendar.yaml` in `plan_dir`; an empty calendar when there is none yet.
pub fn load_calendar(plan_dir: &Path, platforms: &[String]) -> Result<Calendar, CliError> {
    let path = plan_dir.join("calendar.yaml");
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Calendar::default()),
        Err(e) => {
            return Err(CliError::Other(format!(
                "cannot read {}: {e}",
                path.display()
            )))
        }
    };
    parse_calendar(&text, platforms)
        .map_err(|e| CliError::Other(format!("{}: {e}", path.display())))
}

pub fn parse_calendar(text: &str, platforms: &[String]) -> Result<Calendar, String> {
    let docs = YamlOwned::load_from_str(text).map_err(|e| format!("not YAML: {e}"))?;
    let doc = docs.into_iter().next().map(to_json).unwrap_or(Value::Null);
    let root = doc.as_object().ok_or("the calendar is not a mapping")?;
    let timezone = root
        .get("timezone")
        .and_then(Value::as_str)
        .map(str::to_string);
    let tz = timezone
        .as_deref()
        .and_then(|n| TimeZone::get(n).ok())
        .unwrap_or_else(TimeZone::system);
    let mut series = BTreeMap::new();
    for (slug, s) in root
        .get("series")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        series.insert(
            slug.clone(),
            SeriesInfo {
                title: s
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or(slug)
                    .to_string(),
                category: s
                    .get("category")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            },
        );
    }
    let mut starts = BTreeMap::new();
    let mut warnings = Vec::new();
    for (name, p) in root
        .get("platforms")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        let Some(start) = p.get("start") else {
            continue;
        };
        match start
            .as_str()
            .and_then(|d| d.parse::<jiff::civil::Date>().ok())
        {
            Some(d) => {
                starts.insert(name.clone(), d.to_string());
            }
            None => warnings.push(format!(
                "calendar: platforms.{name}.start is not a date (YYYY-MM-DD): {start}"
            )),
        }
    }
    let mut entries = Vec::new();
    for e in root
        .get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(e) = e.as_object() else { continue };
        let (Some(date), Some(design)) = (text_of(e, "date"), text_of(e, "design")) else {
            continue;
        };
        let mut slots = Vec::new();
        for (k, v) in e {
            if let (true, Some(at)) = (platforms.iter().any(|p| p == k), v.as_str()) {
                slots.push(slot(k, at, None, None, None, &tz));
            }
        }
        for p in e
            .get("posts")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(p) = p.as_object() else { continue };
            let (Some(platform), Some(at)) = (text_of(p, "platform"), text_of(p, "at")) else {
                continue;
            };
            slots.push(slot(
                &platform,
                &at,
                text_of(p, "caption"),
                text_of(p, "post_id").or_else(|| text_of(p, "id")),
                text_of(p, "url"),
                &tz,
            ));
        }
        entries.push(Entry {
            date,
            design,
            title: text_of(e, "title"),
            series: text_of(e, "series"),
            status: text_of(e, "status"),
            slots,
        });
    }
    Ok(Calendar {
        timezone,
        starts,
        series,
        entries,
        warnings,
    })
}

fn slot(
    platform: &str,
    at: &str,
    caption: Option<String>,
    post_id: Option<String>,
    url: Option<String>,
    tz: &TimeZone,
) -> Slot {
    Slot {
        platform: platform.to_string(),
        planned_local: at.to_string(),
        planned_at: local_to_utc(at, tz).map(stamp),
        caption,
        post_id,
        url,
    }
}

/// `2026-12-21T08:00` (or with seconds) in `tz`, as an instant.
pub fn local_to_utc(s: &str, tz: &TimeZone) -> Option<Timestamp> {
    if let Ok(t) = s.parse::<Timestamp>() {
        return Some(t);
    }
    let dt: DateTime = s.parse().ok()?;
    dt.to_zoned(tz.clone()).ok().map(|z| z.timestamp())
}

fn text_of(m: &Map<String, Value>, k: &str) -> Option<String> {
    match m.get(k)? {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// A YAML document as JSON: mappings with string keys, scalars as
/// themselves. Anything JSON cannot hold (a complex key, an alias) is dropped.
pub fn to_json(y: YamlOwned) -> Value {
    match y {
        YamlOwned::Value(s) => scalar(s),
        YamlOwned::Representation(s, _, _) => Value::String(s),
        YamlOwned::Sequence(items) => Value::Array(items.into_iter().map(to_json).collect()),
        YamlOwned::Mapping(m) => {
            let mut out = Map::new();
            for (k, v) in m {
                let key = match to_json(k) {
                    Value::String(s) => s,
                    Value::Number(n) => n.to_string(),
                    Value::Bool(b) => b.to_string(),
                    _ => continue,
                };
                out.insert(key, to_json(v));
            }
            Value::Object(out)
        }
        YamlOwned::Tagged(_, inner) => to_json(*inner),
        _ => Value::Null,
    }
}

fn scalar(s: ScalarOwned) -> Value {
    match s {
        ScalarOwned::Null => Value::Null,
        ScalarOwned::Boolean(b) => Value::Bool(b),
        ScalarOwned::Integer(i) => Value::from(i),
        ScalarOwned::FloatingPoint(f) => serde_json::Number::from_f64(f.into_inner())
            .map(Value::Number)
            .unwrap_or(Value::Null),
        ScalarOwned::String(s) => Value::String(s),
    }
}

/// A post a ledger names as one of a design's.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LedgerPost {
    pub platform: String,
    pub post_id: String,
    /// The post's address, where the ledger keeps it as `url`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub design: String,
    /// The key the id sat under (`art`, `face`), when that is not the
    /// design's own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

pub fn load_ledger(cfg: &LedgerCfg) -> Result<Vec<LedgerPost>, CliError> {
    let path = paths::expand(&cfg.path);
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => {
            return Err(CliError::Other(format!(
                "cannot read {}: {e}",
                path.display()
            )))
        }
    };
    let v: Value = serde_json::from_str(&text)
        .map_err(|e| CliError::Other(format!("{} is not JSON: {e}", path.display())))?;
    Ok(ledger_posts(&v, cfg))
}

pub fn ledger_posts(v: &Value, cfg: &LedgerCfg) -> Vec<LedgerPost> {
    let mut out = Vec::new();
    for (design, body) in v.as_object().into_iter().flatten() {
        walk(body, design, None, cfg, &mut out);
    }
    out
}

fn walk(v: &Value, design: &str, key: Option<&str>, cfg: &LedgerCfg, out: &mut Vec<LedgerPost>) {
    let Some(m) = v.as_object() else { return };
    if let Some(id) = m.get(&cfg.id_key).and_then(|i| match i {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }) {
        let text = |key: &str| m.get(key).and_then(Value::as_str).map(str::to_string);
        out.push(LedgerPost {
            platform: cfg.platform.clone(),
            post_id: id,
            url: text("url"),
            design: design.to_string(),
            variant: key.map(str::to_string),
            title: text("title"),
        });
    }
    for (k, child) in m {
        walk(child, design, Some(k), cfg, out);
    }
}

/// How a post was joined to its design.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Join {
    pub design: String,
    /// `link` (made by hand), `ledger`, `calendar`.
    pub by: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
}

/// The stored posts' ids by their addresses.
#[derive(Debug, Default)]
pub struct Addresses(HashMap<(String, String), String>);

impl Addresses {
    pub fn add(&mut self, platform: &str, url: &str, post_id: &str) {
        let at = (platform.to_string(), Self::plain(url));
        self.0.insert(at, post_id.to_string());
    }

    fn id(&self, platform: &str, url: &str) -> Option<String> {
        let at = (platform.to_string(), Self::plain(url));
        self.0.get(&at).cloned()
    }

    /// An address without what varies in how the same one is written: the
    /// scheme, `www.` and a last slash.
    fn plain(url: &str) -> String {
        let bare = url.split_once("://").map_or(url, |(_, rest)| rest);
        let bare = bare.strip_prefix("www.").unwrap_or(bare);
        bare.trim_end_matches('/').to_string()
    }
}

/// Every post the records name, by (platform, post id). A link made by hand
/// wins over a ledger, a ledger over the calendar, and the calendar over a
/// confirmed suggestion. A ledger and a calendar slot can name a post by
/// its address too: a platform may give a post one id as it is made and
/// list it under another (Facebook, a Reel).
pub fn joins(
    links: &[(String, String, String)],
    suggested: &[(String, String, String)],
    ledger: &[LedgerPost],
    cal: &Calendar,
    urls: &Addresses,
) -> HashMap<(String, String), Join> {
    let mut j = HashMap::new();
    for (platform, post_id, design) in suggested {
        j.insert(
            (platform.clone(), post_id.clone()),
            Join {
                design: design.clone(),
                by: "suggestion",
                variant: None,
            },
        );
    }
    for e in &cal.entries {
        for s in &e.slots {
            let at = || urls.id(&s.platform, s.url.as_deref()?);
            let id = s.post_id.clone().or_else(at);
            if let Some(id) = id {
                j.insert(
                    (s.platform.clone(), id),
                    Join {
                        design: e.design.clone(),
                        by: "calendar",
                        variant: None,
                    },
                );
            }
        }
    }
    let by_url = ledger.iter().filter_map(|l| {
        let id = urls.id(&l.platform, l.url.as_deref()?)?;
        Some((l, id))
    });
    let by_id = ledger.iter().map(|l| (l, l.post_id.clone()));
    for (l, id) in by_url.chain(by_id) {
        j.insert(
            (l.platform.clone(), id),
            Join {
                design: l.design.clone(),
                by: "ledger",
                variant: l.variant.clone(),
            },
        );
    }
    for (platform, post_id, design) in links {
        j.insert(
            (platform.clone(), post_id.clone()),
            Join {
                design: design.clone(),
                by: "link",
                variant: None,
            },
        );
    }
    j
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!(
            "{}/tests/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    fn platforms() -> Vec<String> {
        ["divoom", "youtube", "tiktok"]
            .iter()
            .map(|s| s.to_string())
            .collect()
    }

    #[test]
    fn a_mistyped_start_is_said_and_never_used() {
        let c = parse_calendar(&fixture("calendar-bad-start.yaml"), &platforms()).unwrap();
        assert_eq!(c.starts.keys().collect::<Vec<_>>(), ["divoom"]);
        assert_eq!(c.warnings.len(), 2, "{:?}", c.warnings);
        assert!(c
            .warnings
            .iter()
            .any(|w| w.contains("platforms.youtube.start")));
        assert!(c
            .warnings
            .iter()
            .any(|w| w.contains("platforms.tiktok.start")));
    }

    #[test]
    fn the_calendar_reads_entries_series_and_slots_in_its_time_zone() {
        let c = parse_calendar(&fixture("calendar.yaml"), &platforms()).unwrap();
        assert_eq!(c.timezone.as_deref(), Some("America/New_York"));
        assert_eq!(c.series_title("example-evenings"), "Example Evenings");
        assert_eq!(c.starts["divoom"], "2026-11-16");
        assert_eq!(c.starts["youtube"], "2027-01-09");
        assert!(c.warnings.is_empty());
        assert_eq!(c.entries.len(), 2);
        let e = &c.entries[0];
        assert_eq!(
            (e.design.as_str(), e.series.as_deref()),
            ("snowy-harbour", Some("example-coasts"))
        );
        let divoom = e.slots.iter().find(|s| s.platform == "divoom").unwrap();
        assert_eq!(
            divoom.planned_at.as_deref(),
            Some("2026-11-20T16:00:00Z"),
            "11:00 in New York is 16:00 UTC"
        );
        let yt = e.slots.iter().find(|s| s.platform == "youtube").unwrap();
        assert_eq!(yt.caption.as_deref(), Some("youtube/snowy-harbour"));
        assert!(c.entries[1].slots.iter().all(|s| s.platform == "divoom"));
    }

    #[test]
    fn a_missing_calendar_is_an_empty_one_and_a_broken_one_is_an_error() {
        let d = tempfile::tempdir().unwrap();
        assert!(load_calendar(d.path(), &platforms())
            .unwrap()
            .entries
            .is_empty());
        assert!(parse_calendar("- just\n- a list\n", &platforms()).is_err());
    }

    #[test]
    fn a_ledger_names_each_variant_of_a_design() {
        let v: Value = serde_json::from_str(&fixture("ledger.json")).unwrap();
        let cfg = LedgerCfg {
            path: String::new(),
            platform: "divoom".into(),
            id_key: "gallery_id".into(),
        };
        let mut posts = ledger_posts(&v, &cfg);
        posts.sort_by(|a, b| a.post_id.cmp(&b.post_id));
        let got: Vec<(&str, &str, &str)> = posts
            .iter()
            .map(|p| {
                let variant = p.variant.as_deref().unwrap();
                (p.post_id.as_str(), p.design.as_str(), variant)
            })
            .collect();
        assert_eq!(
            got,
            [
                ("900001", "example-lantern", "art"),
                ("900002", "snowy-harbour", "art"),
                ("900003", "snowy-harbour", "face")
            ]
        );
    }

    #[test]
    fn a_link_by_hand_wins_over_the_ledger() {
        let cfg = LedgerCfg {
            path: String::new(),
            platform: "divoom".into(),
            id_key: "gallery_id".into(),
        };
        let v: Value = serde_json::from_str(&fixture("ledger.json")).unwrap();
        let ledger = ledger_posts(&v, &cfg);
        let mut cal = parse_calendar(&fixture("calendar.yaml"), &platforms()).unwrap();
        cal.entries[0].slots[1].url = Some("https://example.invalid/v/1".into());
        let mut urls = Addresses::default();
        urls.add("youtube", "https://example.invalid/v/1", "yt1");
        let links = vec![(
            "divoom".to_string(),
            "900003".to_string(),
            "example-lantern".to_string(),
        )];
        let j = joins(&links, &[], &ledger, &cal, &urls);
        assert_eq!(j[&("divoom".into(), "900002".into())].by, "ledger");
        assert_eq!(
            j[&("divoom".into(), "900003".into())].design,
            "example-lantern"
        );
        assert_eq!(j[&("youtube".into(), "yt1".into())].by, "calendar");
    }

    #[test]
    fn a_ledger_names_a_post_listed_under_another_id_by_its_address() {
        let cfg = LedgerCfg {
            path: String::new(),
            platform: "facebook".into(),
            id_key: "post_id".into(),
        };
        let v: Value = serde_json::from_str(&fixture("ledger-social.json")).unwrap();
        let ledger = ledger_posts(&v, &cfg);
        let mut urls = Addresses::default();
        for (platform, url, id) in [
            (
                "facebook",
                "https://www.social.example/reel/900041/",
                "900040_900051",
            ),
            (
                "facebook",
                "http://social.example/reel/900042",
                "900040_900052",
            ),
            (
                "facebook",
                "https://www.social.example/reel/900043/",
                "900040_900053",
            ),
            (
                "instagram",
                "https://www.social.example/reel/900041/",
                "900061",
            ),
        ] {
            urls.add(platform, url, id);
        }
        let none = Calendar::default();
        let j = joins(&[], &[], &ledger, &none, &urls);
        let at = |id: &str| j.get(&("facebook".to_string(), id.to_string()));
        for (id, design) in [
            ("900040_900051", "example-lantern"),
            ("900040_900052", "snowy-harbour"),
            ("900041", "example-lantern"),
        ] {
            let join = at(id).unwrap();
            assert_eq!((join.design.as_str(), join.by), (design, "ledger"), "{id}");
            assert_eq!(join.variant, None, "the design's own key is no variant");
        }
        assert_eq!(at("900040_900053"), None, "an address in no ledger");
        assert_eq!(j.len(), 4, "nor is one of another platform's");

        // A link outranks it, and so does an entry that has the id itself.
        let link = |design: &str| {
            (
                "facebook".into(),
                "900040_900051".into(),
                design.to_string(),
            )
        };
        let j = joins(&[link("by-hand")], &[], &ledger, &none, &urls);
        assert_eq!(j[&("facebook".into(), "900040_900051".into())].by, "link");
        let mut both = ledger.clone();
        both[1].url = ledger[0].url.clone();
        both[0].post_id = "900040_900051".into();
        let j = joins(&[], &[link("suggested")], &both, &none, &urls);
        let join = &j[&("facebook".into(), "900040_900051".into())];
        assert_eq!(
            (join.design.as_str(), join.by),
            ("example-lantern", "ledger")
        );
    }

    #[test]
    fn every_record_outranks_a_confirmed_suggestion() {
        let ledger = ledger_posts(
            &serde_json::from_str(&fixture("ledger.json")).unwrap(),
            &crate::config::LedgerCfg {
                path: String::new(),
                platform: "divoom".into(),
                id_key: "gallery_id".into(),
            },
        );
        let cal = parse_calendar(&fixture("calendar.yaml"), &platforms()).unwrap();
        let suggested = vec![
            (
                "divoom".to_string(),
                "900002".to_string(),
                "elsewhere".to_string(),
            ),
            (
                "divoom".to_string(),
                "900077".to_string(),
                "snowy-harbour".to_string(),
            ),
        ];
        let j = joins(&[], &suggested, &ledger, &cal, &Addresses::default());
        let at = |id: &str| j.get(&("divoom".to_string(), id.to_string())).unwrap();
        assert_eq!(
            (at("900002").design.as_str(), at("900002").by),
            ("snowy-harbour", "ledger")
        );
        assert_eq!(
            (at("900077").design.as_str(), at("900077").by),
            ("snowy-harbour", "suggestion")
        );
    }
}

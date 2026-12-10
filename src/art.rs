//! Design art for the page: each design's drawing (`art`) and its clock-face
//! version (`face`), found through path templates in the config, where
//! `{slug}` stands for the design. The portal only reads these files; which
//! folders hold them is the library's business, not the code's.

use std::path::PathBuf;

use crate::config::Config;

/// Files larger than this are not served: a preview is a few hundred KB.
const MAX_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    Art,
    Face,
}

impl Variant {
    pub fn parse(s: &str) -> Option<Variant> {
        match s {
            "art" => Some(Variant::Art),
            "face" => Some(Variant::Face),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Variant::Art => "art",
            Variant::Face => "face",
        }
    }
}

/// A design slug as plans and ledgers write them: lowercase letters, digits
/// and hyphens. Anything else (a dot, a slash) is refused before it reaches
/// a path.
pub fn valid_slug(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && !s.starts_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn content_type(p: &std::path::Path) -> Option<&'static str> {
    let ext = p.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "gif" => "image/gif",
        "png" => "image/png",
        "webp" => "image/webp",
        "jpg" | "jpeg" => "image/jpeg",
        _ => return None,
    })
}

/// The first template that names an image file for this design, with its
/// content type.
pub fn find(cfg: &Config, slug: &str, v: Variant) -> Option<(PathBuf, &'static str)> {
    if !valid_slug(slug) {
        return None;
    }
    let templates = match v {
        Variant::Art => &cfg.art,
        Variant::Face => &cfg.art_face,
    };
    templates.iter().find_map(|t| {
        let p = crate::paths::expand(&t.replace("{slug}", slug));
        let ct = content_type(&p)?;
        let meta = std::fs::metadata(&p).ok()?;
        (meta.is_file() && meta.len() <= MAX_BYTES).then_some((p, ct))
    })
}

/// Which variants exist for each of these designs: the page asks once and
/// draws a placeholder for the rest, instead of requesting files that are
/// not there.
pub fn available<'a>(
    cfg: &Config,
    slugs: impl IntoIterator<Item = &'a str>,
) -> std::collections::BTreeMap<String, Vec<&'static str>> {
    let mut out = std::collections::BTreeMap::new();
    for slug in slugs {
        let found: Vec<&'static str> = [Variant::Art, Variant::Face]
            .into_iter()
            .filter(|v| find(cfg, slug, *v).is_some())
            .map(Variant::name)
            .collect();
        if !found.is_empty() {
            out.insert(slug.to_string(), found);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg_in(dir: &std::path::Path) -> Config {
        Config {
            art: vec![
                dir.join("missing/{slug}.gif").display().to_string(),
                dir.join("gallery/{slug}-art.gif").display().to_string(),
            ],
            art_face: vec![dir.join("gallery/{slug}.gif").display().to_string()],
            ..Config::default()
        }
    }

    #[test]
    fn slugs_never_reach_outside_their_template() {
        for bad in ["", "../x", "a/b", "a.b", "A", "-x", "x\0", "%2e%2e"] {
            assert!(!valid_slug(bad), "{bad:?} should be refused");
        }
        assert!(valid_slug("rolling-hills"));
        assert!(valid_slug("new-year-2027"));
    }

    #[test]
    fn templates_are_tried_in_order_and_only_images_count() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("gallery")).unwrap();
        std::fs::write(dir.path().join("gallery/lake-art.gif"), b"GIF89a").unwrap();
        std::fs::write(dir.path().join("gallery/lake.gif"), b"GIF89a").unwrap();
        std::fs::write(dir.path().join("gallery/hill-art.gif"), b"GIF89a").unwrap();
        let cfg = cfg_in(dir.path());

        let (p, ct) = find(&cfg, "lake", Variant::Art).unwrap();
        assert!(p.ends_with("gallery/lake-art.gif"));
        assert_eq!(ct, "image/gif");
        assert!(find(&cfg, "lake", Variant::Face).is_some());
        assert!(find(&cfg, "hill", Variant::Face).is_none());
        assert!(find(&cfg, "../gallery/lake", Variant::Art).is_none());

        let a = available(&cfg, ["lake", "hill", "sea"]);
        assert_eq!(a["lake"], ["art", "face"]);
        assert_eq!(a["hill"], ["art"]);
        assert!(!a.contains_key("sea"));

        let notes = Config {
            art: vec![dir.path().join("{slug}.txt").display().to_string()],
            ..Config::default()
        };
        std::fs::write(dir.path().join("lake.txt"), b"x").unwrap();
        assert!(find(&notes, "lake", Variant::Art).is_none());
    }

    #[test]
    fn a_directory_or_an_oversized_file_is_passed_over_for_the_next_template() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("a/lake.gif")).unwrap();
        std::fs::create_dir_all(dir.path().join("b")).unwrap();
        let big = std::fs::File::create(dir.path().join("b/lake.gif")).unwrap();
        big.set_len(MAX_BYTES + 1).unwrap();
        std::fs::create_dir_all(dir.path().join("c")).unwrap();
        std::fs::write(dir.path().join("c/lake.gif"), b"GIF89a").unwrap();
        let cfg = Config {
            art: ["a", "b", "c"]
                .iter()
                .map(|d| dir.path().join(d).join("{slug}.gif").display().to_string())
                .collect(),
            ..Config::default()
        };
        let (p, _) = find(&cfg, "lake", Variant::Art).unwrap();
        assert!(p.starts_with(dir.path().join("c")), "{}", p.display());
    }

    #[test]
    fn no_templates_means_no_art() {
        assert!(find(&Config::default(), "lake", Variant::Art).is_none());
    }
}

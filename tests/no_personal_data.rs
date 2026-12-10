//! The repository carries no personal data; runtime output may.
//!
//! Walks every tracked file (`git ls-files`) for the *shapes* personal data
//! takes (phone numbers, long id numbers, street addresses, email
//! addresses) rather than a list of real values, which would publish what
//! it exists to keep out.

use std::process::Command;

fn root() -> &'static str {
    env!("CARGO_MANIFEST_DIR")
}

fn tracked_files() -> Vec<String> {
    let out = Command::new("git")
        .args(["ls-files"])
        .current_dir(root())
        .output()
        .expect("git ls-files");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

fn digits_run(s: &str, min: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in s.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_digit() {
            cur.push(c);
        } else {
            if cur.len() >= min {
                out.push(cur.clone());
            }
            cur.clear();
        }
    }
    out
}

/// A digit run is a dummy when it is all one digit, zeros then one digit
/// (`00000001`), or a 555 phone number: `555…`, or any area code with the
/// 555-0100 to 555-0199 lines reserved for fiction.
fn is_dummy_number(n: &str) -> bool {
    let first = n.chars().next().unwrap();
    let head = &n[..n.len() - 1];
    let local = n.strip_prefix('1').filter(|r| r.len() == 10).unwrap_or(n);
    let fictional = local.len() == 10 && &local[3..8] == "55501";
    // An invented id or timestamp (`1000000000000000001`, `1800000060000`)
    // is mostly zeros; a real number is not.
    let nonzero = n.chars().filter(|c| *c != '0').count();
    n.chars().all(|c| c == first)
        || head.chars().all(|c| c == '0')
        || nonzero <= 2
        || (n.len() >= 10 && nonzero <= 4)
        || n.starts_with("555")
        || n.starts_with("1555")
        || fictional
}

const PUBLIC_EMAIL_DOMAINS: &[&str] = &["example.com"];

/// Numbers that are not a person's: none yet.
const PUBLIC_IDS: &[&str] = &[];

/// `line` with each hex digest or constant (a run of 32 or more hex digits
/// of one case holding a letter, such as a pinned SHA-256 or RFC 5054's
/// prime) blanked: its digit runs are
/// not numbers.
fn without_digests(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut run = String::new();
    let flush = |run: &mut String, out: &mut String| {
        let digest = run.len() >= 32 && run.bytes().any(|b| b.is_ascii_alphabetic());
        out.push_str(if digest { "<digest>" } else { run.as_str() });
        run.clear();
    };
    for c in line.chars() {
        let same_case = run
            .chars()
            .filter(char::is_ascii_alphabetic)
            .all(|r| r.is_ascii_lowercase() == c.is_ascii_lowercase());
        if c.is_ascii_digit()
            || ((('a'..='f').contains(&c) || ('A'..='F').contains(&c)) && same_case)
        {
            run.push(c);
        } else {
            flush(&mut run, &mut out);
            out.push(c);
        }
    }
    flush(&mut run, &mut out);
    out
}

/// The personal-data shapes on one line, each as `kind value`.
fn scan_line(line: &str) -> Vec<String> {
    let mut findings = Vec::new();
    let mut line = without_digests(line);
    for id in PUBLIC_IDS {
        line = line.replace(id, "<public-id>");
    }
    let line = line.as_str();
    let phoneish = line.replace(['(', ')', '-', '.', ' '], "");
    for n in digits_run(line, 7).into_iter().chain(
        digits_run(&phoneish, 10)
            .into_iter()
            .filter(|n| n.len() <= 11),
    ) {
        if !is_dummy_number(&n) {
            findings.push(format!("number {n}"));
        }
    }
    for word in line.split(|c: char| c.is_whitespace() || "\"'<>(),;`:&".contains(c)) {
        if let Some((local, domain)) = word.split_once('@') {
            // `…/@handle/…` is a profile address, not an email.
            if local.ends_with('/') {
                continue;
            }
            let domain = domain.split(['/', '?']).next().unwrap_or("");
            let domain =
                domain.trim_end_matches(|c: char| !(c.is_ascii_alphanumeric() || c == '-'));
            let ok = local.is_empty()
                || !domain.contains('.')
                || PUBLIC_EMAIL_DOMAINS.contains(&domain)
                || domain.ends_with(".example.com")
                || domain.ends_with(".example")
                || domain.ends_with("users.noreply.github.com");
            if !ok {
                findings.push(format!("email {word}"));
            }
        }
    }
    let lower = line.to_ascii_lowercase();
    for suffix in [" way", " st", " ave", " blvd", " dr", " ln", " ct", " rd"] {
        if let Some(pos) = lower.find(suffix) {
            let has_number = lower[..pos]
                .split_whitespace()
                .rev()
                .take(4)
                .any(|w| w.len() >= 3 && w.chars().all(|c| c.is_ascii_digit()));
            if has_number && !lower.contains("example st") {
                findings.push(format!("address-like `{}`", line.trim()));
            }
        }
    }
    findings
}

/// `<commit>:<path>:<rule>:<line>`: a 40-character hex commit, a path with
/// no space, a lowercase rule id and a line number.
fn is_fingerprint(line: &str) -> bool {
    let parts: Vec<&str> = line.split(':').collect();
    let [commit, path, rule, number] = parts.as_slice() else {
        return false;
    };
    commit.len() == 40
        && commit
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        && !path.is_empty()
        && !path.contains(char::is_whitespace)
        && !rule.is_empty()
        && rule.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
        && !number.is_empty()
        && number.bytes().all(|b| b.is_ascii_digit())
}

#[test]
fn a_fingerprint_is_only_a_fingerprint() {
    assert!(is_fingerprint(
        "865517eb837b9fb4fc7d1983f6cc1de7376015f8:src/site.rs:generic-api-key:120"
    ));
    assert!(!is_fingerprint(
        "865517eb837b9fb4fc7d1983f6cc1de7376015f8:src/site.rs:generic-api-key:120 note"
    ));
    assert!(!is_fingerprint("call 5551234567"));
    assert!(!is_fingerprint("865517e:src/site.rs:generic-api-key:120"));
}

#[test]
fn tracked_files_carry_no_personal_data() {
    let files = tracked_files();
    if files.is_empty() {
        // Not a git checkout (a packaged crate): nothing to scan.
        return;
    }
    let mut findings = Vec::new();
    for file in files {
        if file.ends_with(".lock")
            || file.starts_with("LICENSE")
            || file == "tests/no_personal_data.rs"
        {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(format!("{}/{file}", root())) else {
            continue;
        };
        for (i, line) in text.lines().enumerate() {
            // A gitleaks fingerprint's commit hash can hold a phone-length
            // digit run. Such a line is checked for that shape instead, so
            // nothing else can ride along in the file uncommented.
            if file == ".gitleaksignore" && !line.starts_with('#') {
                if !is_fingerprint(line) {
                    findings.push(format!("{file}:{}: not a gitleaks fingerprint", i + 1));
                }
                continue;
            }
            for f in scan_line(line) {
                findings.push(format!("{file}:{}: {f}", i + 1));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "personal-data shapes in tracked files:\n{}",
        findings.join("\n")
    );
}

#[test]
fn no_tracked_file_is_a_raw_capture_or_a_report() {
    for file in tracked_files() {
        let lower = file.to_ascii_lowercase();
        for ext in [
            ".pdf",
            ".har",
            ".csv",
            ".xlsx",
            ".raw.json",
            ".raw.html",
            ".ndjson",
            ".mp4",
            ".mov",
            ".webm",
        ] {
            assert!(
                !lower.ends_with(ext),
                "{file} is tracked; real reports and captures never are"
            );
        }
    }
}

/// Every identity a fixture holds is an invented one, said positively:
/// people are `Commenter A`-style names or `Example Studio`, ids are the
/// `9000NN` / `1000000NN` / `dummy…` series, and addresses are at an
/// `.invalid` or `.example` host. The fixtures carry the README that says
/// how they were made.
#[test]
fn fixtures_are_invented() {
    fn walk(path: &str, key: &str, v: &serde_json::Value, findings: &mut Vec<String>) {
        match v {
            serde_json::Value::Object(m) => {
                for (k, x) in m {
                    walk(path, k, x, findings);
                }
            }
            serde_json::Value::Array(a) => {
                for x in a {
                    walk(path, key, x, findings);
                }
            }
            serde_json::Value::String(s) => {
                let ok = match key {
                    "author" | "name" => {
                        s.starts_with("Commenter ")
                            || s.starts_with("Example ")
                            || s.starts_with("Follower ")
                    }
                    "url" | "post_url" | "profile_url" => {
                        s.contains(".invalid/") || s.contains(".example/")
                    }
                    "post_id" | "comment_id" | "reply_id" | "author_id" | "id" => {
                        s.starts_with("9000") || s.starts_with("1000000") || s.contains("ummy")
                    }
                    "file_id" => s.contains("dummy"),
                    _ => true,
                };
                if !ok {
                    findings.push(format!("{path}: {key} = {s}"));
                }
            }
            serde_json::Value::Number(n) => {
                let s = n.to_string();
                let ok = match key {
                    "gallery_id" | "comment_id" | "user_id" | "id" => {
                        s.starts_with("9000") || s.starts_with("1000000")
                    }
                    _ => true,
                };
                if !ok {
                    findings.push(format!("{path}: {key} = {s}"));
                }
            }
            _ => {}
        }
    }
    let dir = format!("{}/tests/fixtures", root());
    assert!(
        std::path::Path::new(&format!("{dir}/README.md")).is_file(),
        "the fixtures need their README"
    );
    let mut findings = Vec::new();
    let mut stack = vec![std::path::PathBuf::from(&dir)];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "json") {
                let v: serde_json::Value =
                    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
                walk(&p.display().to_string(), "", &v, &mut findings);
            }
        }
    }
    assert!(
        findings.is_empty(),
        "fixture values that are not invented:\n{}",
        findings.join("\n")
    );
}

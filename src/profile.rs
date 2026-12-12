//! The account each platform's tool acts on: the profile the portal names
//! with `--profile`, set per platform with `config set profile.<platform>`.
//! With none set the tools are called without the flag.
//!
//! Two things are told apart here. A tool that refuses the call because the
//! profile is missing or unknown (exit 2) asked the platform nothing, so it
//! is the state `profile`, with the portal's own command that mends it. And
//! the store keeps one account per platform, so with a profile set nothing
//! is stored, kept or sent until that profile is known to be the account
//! already stored: otherwise one account's numbers would follow another's,
//! and an empty one would read as everything gone. That is the state
//! `account`. Which account a name signs in to is the tool's to say, and it
//! can change under the same name, so the tool is asked each time and no
//! answer is kept.

use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, Instant};

use pk_cli_config::profile::ProfileName;
use pk_cli_core::CliError;
use pk_cli_social::{Account, Post};

use crate::config::PlatformCfg;
use crate::platforms::{Cli, Problem};
use crate::runner::Outcome;
use crate::store::Store;

/// A tool's refusal of the profile it was given, or not given: what to run,
/// then what it said (an alert cuts the end off a long message).
pub fn refused(
    platform: &str,
    program: &str,
    profile: Option<&ProfileName>,
    what: &str,
    o: &Outcome,
) -> Problem {
    let set = format!("creator-portal config set profile.{platform}");
    let old =
        matches!(o, Outcome::Failed { message, .. } if message.contains("unexpected argument"));
    let fix = match profile {
        None => format!(
            "{program} needs a profile for {platform}: run `{set} <NAME>` (`{program} profiles list` names them)"
        ),
        Some(p) if old => format!(
            "this {program} takes no --profile, and {platform} is set to `{p}`: update {program}, or run `{set} \"\"`"
        ),
        Some(p) => format!(
            "{program} refused the profile `{p}` set for {platform}: run `{set} <NAME>` (`{program} profiles list` names them)"
        ),
    };
    Problem::new("profile", format!("{fix}. {what}: {}", o.describe()))
}

fn local(e: CliError) -> Problem {
    Problem::new("failed", e.to_string())
}

/// In a snapshot, before anything read is stored: whether the profile's
/// account is the one stored, by its id or by one of its posts. A platform
/// with nothing stored takes any account. Always so with no profile set.
pub fn same_account(
    cfg: &PlatformCfg,
    store: &Store,
    accounts: &[Account],
    posts: &[Post],
) -> Result<(), Problem> {
    let Some(profile) = &cfg.profile else {
        return Ok(());
    };
    let known = store.account_ids(&cfg.name).map_err(local)?;
    let stored = store.post_ids(&cfg.name).map_err(local)?;
    let nothing_stored = known.is_empty() && stored.is_empty();
    if nothing_stored || names_one(accounts, &known) || posts.iter().any(|p| stored.contains(&p.id))
    {
        return Ok(());
    }
    let platform = &cfg.name;
    Err(Problem::new(
        "account",
        format!(
            "the profile `{profile}` gave neither the account nor any post stored for {platform}, so nothing was stored or sent. \
             Name the stored account's with `creator-portal config set profile.{platform} <NAME>`; \
             another account needs a portal of its own (README, \"Profiles\")"
        ),
    ))
}

/// How many of its newest posts [`check`] reads when the account's id does
/// not settle it: one list, for every tool.
const POSTS: u32 = 100;

/// Before any other signed-in call that is kept, shown or sent, with the
/// platform's lock held: whether the profile is the account stored, asked of
/// the tool now: its accounts and, when they name none stored, its posts.
/// With no account or post stored there is nothing to compare with, so the
/// answer is no until a snapshot has stored some.
pub fn check(cli: &Cli, data: &Path) -> Result<(), Problem> {
    let cfg = &cli.cfg;
    let Some(profile) = &cfg.profile else {
        return Ok(());
    };
    let store = Store::open(data).map_err(local)?;
    let known = store.account_ids(&cfg.name).map_err(local)?;
    if known.is_empty() && store.post_ids(&cfg.name).map_err(local)?.is_empty() {
        let platform = &cfg.name;
        // A snapshot leaves a disabled platform out.
        let first = match cfg.disabled {
            true => format!("{platform} is disabled: take `disabled` out of its entry under `platforms` in the settings file (`creator-portal config path`), then "),
            false => String::new(),
        };
        return Err(Problem::new(
            "never",
            format!(
                "nothing is stored for {platform} yet to tell whose account the profile `{profile}` is. \
                 {first}run `creator-portal snapshot --platform {platform} --again`"
            ),
        ));
    }
    let accounts = cli.accounts()?;
    let posts = match names_one(&accounts, &known) {
        true => Vec::new(),
        false => cli.posts(POSTS)?.0,
    };
    same_account(cfg, &store, &accounts, &posts)
}

/// How long one check stands within a single run of many calls.
const STANDS: Duration = Duration::from_secs(60);

/// A run of many calls whose account was checked as it began: it is checked
/// again before a call made a minute or more after the last check.
pub struct Watch {
    cli: Cli,
    at: Instant,
    stands: Duration,
}

impl Watch {
    /// The caller has just checked `cli`'s account.
    pub fn new(cli: &Cli) -> Watch {
        Watch {
            cli: cli.clone(),
            at: Instant::now(),
            stands: STANDS,
        }
    }

    #[cfg(test)]
    pub fn every_call(cli: &Cli) -> Watch {
        Watch {
            stands: Duration::ZERO,
            ..Watch::new(cli)
        }
    }

    /// With the platform's lock held. Answers whether the tool was asked.
    pub fn check(&mut self, data: &Path) -> Result<bool, Problem> {
        if self.cli.cfg.profile.is_none() || self.at.elapsed() < self.stands {
            return Ok(false);
        }
        check(&self.cli, data)?;
        self.at = Instant::now();
        Ok(true)
    }
}

fn names_one(accounts: &[Account], known: &HashSet<String>) -> bool {
    accounts.iter().any(|a| known.contains(&a.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(profile: Option<&str>) -> PlatformCfg {
        let mut p = crate::config::Config::default()
            .platform("youtube")
            .unwrap();
        p.profile = profile.map(|n| ProfileName::parse(n).unwrap());
        p
    }

    fn account(id: &str) -> Account {
        Account::new("youtube", id, "Example Studio")
    }

    fn post(id: &str) -> Post {
        Post::new("youtube", id)
    }

    #[test]
    fn a_profile_is_taken_only_for_the_account_or_posts_stored() {
        let d = tempfile::tempdir().unwrap();
        let mut store = Store::open(d.path()).unwrap();
        let on = cfg(Some("work"));

        // Nothing stored: any account starts the history, even an empty one.
        assert_eq!(same_account(&on, &store, &[], &[]), Ok(()));
        let hour = "2026-12-12T10:00:00Z";
        store
            .store_accounts(&[account("dummyA")], hour, hour)
            .unwrap();
        store.store_posts(&[post("dummy1")], hour, hour).unwrap();

        assert_eq!(same_account(&on, &store, &[account("dummyA")], &[]), Ok(()));
        // The id is another, its post is ours: the same account, renamed.
        let renamed = same_account(&on, &store, &[account("dummyB")], &[post("dummy1")]);
        assert_eq!(renamed, Ok(()));

        for (accounts, posts) in [
            (vec![account("dummyB")], vec![post("dummy2")]),
            (vec![account("dummyB")], vec![]),
            (vec![], vec![]),
        ] {
            let p = same_account(&on, &store, &accounts, &posts).unwrap_err();
            assert_eq!(p.state, "account");
            assert!(!p.refusal);
            assert!(
                p.detail
                    .contains("`creator-portal config set profile.youtube <NAME>`"),
                "{}",
                p.detail
            );
        }

        // With no profile set nothing is compared, as before profiles.
        assert_eq!(
            same_account(&cfg(None), &store, &[account("dummyB")], &[]),
            Ok(())
        );
    }

    #[test]
    fn with_nothing_stored_it_says_the_snapshot_to_run_first() {
        let d = tempfile::tempdir().unwrap();
        let said = |disabled: bool| {
            let cli = Cli {
                cfg: PlatformCfg {
                    disabled,
                    ..cfg(Some("work"))
                },
                path: "not-run".into(),
                version: None,
                mode: crate::platforms::Mode::Social,
            };
            let p = check(&cli, d.path()).unwrap_err();
            assert_eq!(p.state, "never");
            let run = "run `creator-portal snapshot --platform youtube --again`";
            assert!(p.detail.ends_with(run), "{}", p.detail);
            p.detail
        };
        assert!(!said(false).contains("disabled"));
        assert!(said(true).contains("take `disabled` out of its entry"));
    }

    #[test]
    fn a_refusal_says_the_portal_s_own_command_first() {
        let o = |message: &str| Outcome::Failed {
            code: 2,
            message: message.into(),
            remedy: None,
        };
        let work = ProfileName::parse("work").unwrap();
        let missing = o("this command acts on an account and needs `--profile <NAME>`; there is no default profile; profiles: work");
        let unknown = o("no profile `work`; configured: home");
        let old = o("error: unexpected argument '--profile' found");
        for (profile, o, starts) in [
            (None, &missing, "pixoo needs a profile for divoom: run `creator-portal config set profile.divoom <NAME>`"),
            (Some(&work), &unknown, "pixoo refused the profile `work` set for divoom: run `creator-portal config set profile.divoom <NAME>`"),
            (Some(&work), &old, "this pixoo takes no --profile, and divoom is set to `work`: update pixoo, or run `creator-portal config set profile.divoom \"\"`"),
        ] {
            assert!(o.refused_profile());
            let p = refused("divoom", "pixoo", profile, "pixoo community posts", o);
            assert_eq!((p.state, p.refusal), ("profile", false));
            assert!(p.detail.starts_with(starts), "{}", p.detail);
        }
        assert!(!o("the reply is too long").refused_profile());
        assert!(!Outcome::Failed {
            code: 5,
            message: "no profile `work`".into(),
            remedy: None
        }
        .refused_profile());
    }
}

//! The portal's hourly launchd jobs, in the user's own session: at minute 7
//! `creator-portal snapshot --scheduled`, and at minute 12, once that hour
//! is stored, `creator-portal publish --scheduled` (the phone copy; a job of
//! its own, installed apart). launchd runs a missed hour once when the Mac
//! wakes; a snapshot is idempotent per hour, so a late or doubled run stores
//! nothing twice.

use std::path::{Path, PathBuf};
use std::process::Command;

use pk_cli_core::CliError;
use serde::Serialize;

use crate::paths;

/// One hourly job.
pub struct Job {
    pub label: &'static str,
    pub minute: u8,
    /// The portal's command, run with `--scheduled --json`.
    command: &'static str,
}

pub const SNAPSHOT: Job = Job {
    label: "com.piekstra.creator-portal.snapshot",
    minute: 7,
    command: "snapshot",
};

pub const PUBLISH: Job = Job {
    label: "com.piekstra.creator-portal.publish",
    minute: 12,
    command: "publish",
};

#[derive(Debug, Clone, Serialize)]
pub struct ScheduleStatus {
    pub label: String,
    pub plist: String,
    pub installed: bool,
    pub loaded: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    pub minute: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_exit: Option<String>,
}

fn plist_path(job: &Job) -> Result<PathBuf, CliError> {
    Ok(paths::home()?
        .join("Library/LaunchAgents")
        .join(format!("{}.plist", job.label)))
}

fn domain() -> String {
    let uid = Command::new("id")
        .arg("-u")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok());
    format!(
        "gui/{}",
        uid.map(|s| s.trim().to_string())
            .unwrap_or_else(|| "501".into())
    )
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The job's plist: the binary, a `PATH` that finds the family's CLIs, and
/// a log in the data directory.
pub fn plist(
    job: &Job,
    program: &Path,
    path_env: &str,
    log: &Path,
    config: Option<&str>,
) -> String {
    let mut args = vec![
        program.display().to_string(),
        job.command.into(),
        "--scheduled".into(),
        "--json".into(),
    ];
    if let Some(c) = config {
        args.push("--config".into());
        args.push(c.to_string());
    }
    let args: String = args
        .iter()
        .map(|a| format!("\n    <string>{}</string>", xml(a)))
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{label}</string>
  <key>ProgramArguments</key>
  <array>{args}
  </array>
  <key>StartCalendarInterval</key>
  <dict>
    <key>Minute</key>
    <integer>{minute}</integer>
  </dict>
  <key>EnvironmentVariables</key>
  <dict>
    <key>PATH</key>
    <string>{path}</string>
    <key>NO_COLOR</key>
    <string>1</string>
  </dict>
  <key>StandardOutPath</key>
  <string>{log}</string>
  <key>StandardErrorPath</key>
  <string>{log}</string>
  <key>ProcessType</key>
  <string>Background</string>
  <key>LowPriorityIO</key>
  <true/>
</dict>
</plist>
"#,
        label = job.label,
        minute = job.minute,
        path = xml(path_env),
        log = xml(&log.display().to_string()),
    )
}

/// The installed binary when there is one, else this one.
fn program() -> Result<PathBuf, CliError> {
    let installed = paths::home()?.join(".cargo/bin").join(paths::APP);
    if installed.is_file() {
        return Ok(installed);
    }
    std::env::current_exe().map_err(|e| CliError::Other(format!("cannot find this program: {e}")))
}

fn path_env() -> Result<String, CliError> {
    let home = paths::home()?;
    Ok(format!(
        "{}:{}:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin",
        home.join(".cargo/bin").display(),
        home.join(".local/bin").display()
    ))
}

pub fn install(job: &Job, config: Option<&str>) -> Result<ScheduleStatus, CliError> {
    if !cfg!(target_os = "macos") {
        return Err(CliError::Usage(format!("the schedule is a launchd job: macOS only. Use cron to run `creator-portal {} --scheduled` hourly", job.command)));
    }
    let data = paths::ensure_data_dir()?;
    let logs = paths::logs(&data);
    paths::ensure_private_dir(&logs)?;
    let plist_file = plist_path(job)?;
    if let Some(dir) = plist_file.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| CliError::Other(format!("cannot create {}: {e}", dir.display())))?;
    }
    let body = plist(
        job,
        &program()?,
        &path_env()?,
        &logs.join(format!("{}.log", job.command)),
        config,
    );
    std::fs::write(&plist_file, body)
        .map_err(|e| CliError::Other(format!("cannot write {}: {e}", plist_file.display())))?;
    let target = format!("{}/{}", domain(), job.label);
    let _ = Command::new("launchctl")
        .args(["bootout", &target])
        .output();
    let out = Command::new("launchctl")
        .args(["bootstrap", &domain(), &plist_file.display().to_string()])
        .output()
        .map_err(|e| CliError::Other(format!("cannot run launchctl: {e}")))?;
    if !out.status.success() {
        return Err(CliError::Other(format!(
            "launchctl bootstrap failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    status(job)
}

pub fn remove(job: &Job) -> Result<ScheduleStatus, CliError> {
    let target = format!("{}/{}", domain(), job.label);
    let _ = Command::new("launchctl")
        .args(["bootout", &target])
        .output();
    let plist_file = plist_path(job)?;
    match std::fs::remove_file(&plist_file) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            return Err(CliError::Other(format!(
                "cannot remove {}: {e}",
                plist_file.display()
            )))
        }
    }
    status(job)
}

pub fn status(job: &Job) -> Result<ScheduleStatus, CliError> {
    let plist_file = plist_path(job)?;
    let installed = plist_file.is_file();
    let program = std::fs::read_to_string(&plist_file).ok().and_then(|t| {
        let i = t.find("<array>")?;
        let rest = &t[i..];
        let s = rest.find("<string>")? + "<string>".len();
        let e = rest[s..].find("</string>")?;
        Some(rest[s..s + e].replace("&amp;", "&"))
    });
    let printed = Command::new("launchctl")
        .args(["print", &format!("{}/{}", domain(), job.label)])
        .output()
        .ok();
    let loaded = printed.as_ref().is_some_and(|o| o.status.success());
    let last_exit = printed.filter(|o| o.status.success()).and_then(|o| {
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .find(|l| l.trim_start().starts_with("last exit code"))
            .and_then(|l| l.split_once('=').map(|(_, v)| v.trim().to_string()))
    });
    Ok(ScheduleStatus {
        label: job.label.into(),
        plist: plist_file.display().to_string(),
        installed,
        loaded,
        program,
        minute: job.minute,
        last_exit,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plist_runs_a_scheduled_snapshot_hourly_with_a_path_to_the_clis() {
        let p = plist(
            &SNAPSHOT,
            Path::new("/u/.cargo/bin/creator-portal"),
            "/u/.cargo/bin:/usr/bin",
            Path::new("/d/logs/snapshot.log"),
            Some("/c/a&b.json"),
        );
        assert!(p.contains("<string>snapshot</string>\n    <string>--scheduled</string>"));
        assert!(p.contains("<key>Minute</key>\n    <integer>7</integer>"));
        assert!(p.contains("<string>/u/.cargo/bin:/usr/bin</string>"));
        assert!(
            p.contains("<string>/c/a&amp;b.json</string>"),
            "values are escaped"
        );
        assert!(!p.contains("<key>Hour</key>"));
    }

    #[test]
    fn the_phone_copy_is_a_job_of_its_own_after_the_snapshot() {
        let p = plist(
            &PUBLISH,
            Path::new("/u/.cargo/bin/creator-portal"),
            "/usr/bin",
            Path::new("/d/logs/publish.log"),
            None,
        );
        assert!(p.contains("<string>publish</string>\n    <string>--scheduled</string>"));
        assert!(p.contains("<string>com.piekstra.creator-portal.publish</string>"));
        assert!(!p.contains("snapshot"));
        const { assert!(PUBLISH.minute > SNAPSHOT.minute) };
    }
}

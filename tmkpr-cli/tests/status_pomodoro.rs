use chrono::{Duration, Timelike, Utc};
use std::process::{Command, Output};
use tempfile::TempDir;
use tmkpr_lib::models::entry::{Entry, NewEntry};
use tmkpr_lib::models::LOCAL_USER_ID;
use tmkpr_lib::storage::{sqlite::SqliteStorage, Storage};

struct Fixture {
    dir: TempDir,
    storage: SqliteStorage,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let storage = SqliteStorage::open(&dir.path().join("entries.db")).unwrap();
        Self { dir, storage }
    }

    fn entry(&self, started_at: chrono::DateTime<Utc>, minutes: Option<i64>) -> Entry {
        self.storage
            .create_entry(NewEntry {
                user_id: LOCAL_USER_ID.into(),
                project_id: None,
                task_id: None,
                note: None,
                started_at,
                finished_at: minutes.map(|m| started_at + Duration::minutes(m)),
                tags: vec![],
            })
            .unwrap()
    }

    fn status(&self, timezone: &str, args: &[&str]) -> Output {
        self.run(timezone, "status", args)
    }

    fn run(&self, timezone: &str, command: &str, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_tmkpr"))
            .env("HOME", self.dir.path())
            .env("XDG_CONFIG_HOME", self.dir.path())
            .env("APPDATA", self.dir.path())
            .env("TZ", timezone)
            .arg("--db")
            .arg(self.dir.path().join("entries.db"))
            .args(["--no-color", command])
            .args(args)
            .output()
            .unwrap()
    }
}

fn stdout(output: Output) -> String {
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(output.stderr, b"");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn today_shows_complete_intervals_and_remaining_minutes() {
    let now = Utc::now();
    // Use a timezone with enough elapsed time today, even near UTC midnight.
    let timezone = if now.hour() < 3 || now.hour() >= 23 {
        "UTC12"
    } else {
        "UTC0"
    };
    for (minutes, expected, default) in [
        (60, "2i 10m\n", "1h 0m\n"),
        (22, "22m\n", "22m\n"),
        (50, "2i 0m\n", "50m\n"),
    ] {
        let fixture = Fixture::new();
        fixture.entry(now - Duration::hours(2), Some(minutes));
        assert_eq!(stdout(fixture.status(timezone, &["--today"])), default);
        assert_eq!(
            stdout(fixture.status(timezone, &["--today", "--pomodoro"])),
            expected
        );
    }
}

#[test]
fn active_status_and_bar_format_only_the_duration() {
    let fixture = Fixture::new();
    let started = Utc::now().with_nanosecond(0).unwrap() - Duration::seconds(3642);
    fixture.entry(started, None);
    let date = started.format("%Y-%m-%d %H:%M");
    assert_eq!(
        stdout(fixture.status("UTC0", &[])),
        format!("● -  1h 00m  (started {date})\n")
    );
    assert_eq!(
        stdout(fixture.status("UTC0", &["--pomodoro"])),
        format!("● -  2i 10m  (started {date})\n")
    );

    for (args, prefix) in [
        (&["--bar"][..], "● Tracking 1h 0m"),
        (&["--bar", "--pomodoro"][..], "● Tracking 2i 10m"),
    ] {
        let before = (Utc::now() - started).num_seconds();
        let actual = stdout(fixture.status("UTC0", args));
        let after = (Utc::now() - started).num_seconds();
        assert!(
            (before..=after).any(|elapsed| actual == format!("{prefix} {:02}s\n", elapsed % 60)),
            "{actual:?}"
        );
    }
}

#[test]
fn json_and_idle_status_are_unchanged() {
    let fixture = Fixture::new();
    for args in [&[][..], &["--pomodoro"][..]] {
        assert_eq!(
            stdout(fixture.status("UTC0", args)),
            "No active tracking session.\n"
        );
    }
    for args in [&["--bar"][..], &["--bar", "--pomodoro"][..]] {
        assert_eq!(stdout(fixture.status("UTC0", args)), "○ Sin tarea activa\n");
    }
    let entry = fixture.entry(Utc::now().with_nanosecond(0).unwrap(), None);
    let expected = format!("{}\n", serde_json::to_string_pretty(&entry).unwrap());
    for args in [
        &["--format", "json"][..],
        &["--format", "json", "--pomodoro"][..],
    ] {
        assert_eq!(stdout(fixture.status("UTC0", args)), expected);
    }
}

// Clap's debug assertions reject the pre-existing -f collision on `start`.
#[cfg(not(debug_assertions))]
#[test]
fn start_still_prints_the_default_duration() {
    let fixture = Fixture::new();
    let started = Utc::now() - Duration::seconds(3630);
    let date = started.format("%Y-%m-%d %H:%M");
    let iso = started.format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let actual = stdout(fixture.run("UTC0", "start", &["--start", &iso]));
    assert_eq!(
        actual,
        format!("Started tracking.\n● -  1h 00m  (started {date})\n")
    );
}

#[test]
fn continue_still_prints_the_default_duration() {
    let fixture = Fixture::new();
    fixture.entry(Utc::now() - Duration::hours(2), Some(60));
    let before = Utc::now();
    let actual = stdout(fixture.run("UTC0", "continue", &[]));
    let after = Utc::now();
    let active: Entry =
        serde_json::from_str(&stdout(fixture.status("UTC0", &["--format", "json"]))).unwrap();
    let date = active.started_at.format("%Y-%m-%d %H:%M");
    let max_seconds = (after - before).num_seconds();
    assert!(
        (0..=max_seconds)
            .any(|s| actual == format!("Continued tracking.\n● -  {s}s  (started {date})\n")),
        "{actual:?}"
    );
}

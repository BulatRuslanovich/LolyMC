use lolymc_core::diagnostics::{Issue, Journal};
use lolymc_runtime::{
    diagnostics::{Snapshot, Source, save},
    storage::Entry,
};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, UNIX_EPOCH},
};

fn fixture() -> (tempfile::TempDir, PathBuf, Entry) {
    let dir = tempfile::tempdir().unwrap();
    let entry = Entry::new("one".into(), "Тест".into(), "1.21".into());
    let instance = dir.path().join("instances/one");
    fs::create_dir_all(instance.join("logs")).unwrap();
    fs::create_dir_all(instance.join("crash-reports")).unwrap();
    (dir, instance, entry)
}

#[test]
fn log_snapshot_reads_only_the_selected_instance_and_newest_real_report() {
    let (dir, instance, entry) = fixture();
    let root = dir.path();
    assert!(Snapshot::load(root, &entry, &[]).documents.is_empty());
    let log = instance.join("logs/latest.log");
    let crash = instance.join("crash-reports/crash-2026-01-01-client.txt");
    let native = instance.join("hs_err_pid1234.log");
    fs::write(&log, b"[INFO] ready\r\n\xff\n[main/ERROR] error: example\n").unwrap();
    fs::write(&crash, "Description: unknown issue").unwrap();
    fs::write(instance.join("crash-reports/personal.txt"), "not a report").unwrap();
    fs::write(instance.join("hs_err_pidother.log"), "private").unwrap();
    fs::write(&native, "Native memory allocation failed").unwrap();
    let set_time = |path, n| {
        fs::OpenOptions::new()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(n))
            .unwrap()
    };
    set_time(&native, 1_700_000_000);
    set_time(&crash, 1_700_000_100);
    let snapshot = Snapshot::load(root, &entry, &["expected Java 21, found 17".into()]);
    assert!(snapshot.warnings.is_empty());
    let [console, latest, report] = snapshot.documents.as_slice() else {
        panic!("missing logs")
    };
    assert_eq!(console.source, Source::Console);
    assert_eq!(
        console.journal.diagnostic().unwrap().1.issue,
        Some(Issue::Java)
    );
    assert_eq!(latest.path.as_ref(), Some(&log));
    assert_eq!(latest.journal.lines.len(), 3);
    assert_eq!(report.path.as_ref(), Some(&crash));
    assert_eq!(
        report.journal.diagnostic().unwrap().1.text,
        "Description: unknown issue"
    );
    fs::remove_file(crash).unwrap();
    let snapshot = Snapshot::load(root, &entry, &[]);
    assert_eq!(snapshot.documents[1].path.as_ref(), Some(&native));
    assert_eq!(
        snapshot.documents[1].journal.diagnostic().unwrap().1.issue,
        Some(Issue::NativeMemory)
    );
    let other = Entry::new("other".into(), "Example".into(), "1.21".into());
    assert!(Snapshot::load(root, &other, &[]).documents.is_empty());
    assert!(!root.join("instances/other").exists());
}

#[test]
fn large_logs_keep_recent_events_and_crash_reports_keep_the_cause() {
    let (dir, instance, entry) = fixture();
    let log = instance.join("logs/latest.log");
    fs::write(
        &log,
        format!(
            "{}\n{}[ERROR] recent",
            "x".repeat(3_000_000),
            "a\n".repeat(5000)
        ),
    )
    .unwrap();
    let crash = instance.join("crash-reports/crash-big.txt");
    fs::write(crash, format!("OutOfMemoryError\n{}", "b\n".repeat(5000))).unwrap();
    let snapshot = Snapshot::load(dir.path(), &entry, &[]);
    let [latest, report] = snapshot.documents.as_slice() else {
        panic!("missing logs")
    };
    assert!(latest.truncated && report.truncated);
    assert_eq!(latest.journal.lines.len(), 4096);
    assert_eq!(latest.journal.lines.last().unwrap().text, "[ERROR] recent");
    assert_eq!(report.journal.lines.len(), 4096);
    assert_eq!(report.journal.lines[0].issue, Some(Issue::Heap));
}

#[test]
fn exports_only_the_reviewed_text_without_overwriting_existing_data() {
    let dir = tempfile::tempdir().unwrap();
    let doc = Journal::parse([
        "[ERROR] Exception: /home/alex/chat",
        "OutOfMemoryError: secret",
    ]);
    let report = doc.export(&[1]);
    let path = dir.path().join("Отчёт запуска.txt");
    save(&path, &report).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), report.text());
    assert!(!report.text().contains("secret"));
    fs::write(&path, "other file").unwrap();
    assert!(save(&path, &report).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), "other file");
    assert!(save(&dir.path().join("run.exe"), &report).is_err());
    assert!(save(&dir.path().join("empty.txt"), &doc.export(&[])).is_err());
}

#[cfg(unix)]
#[test]
fn linked_files_and_directories_never_replace_local_console_output() {
    use std::os::unix::fs::symlink;
    let (dir, instance, entry) = fixture();
    let private = dir.path().join("private.txt");
    fs::write(&private, "secret").unwrap();
    symlink(private, instance.join("logs/latest.log")).unwrap();
    fs::remove_dir(instance.join("crash-reports")).unwrap();
    symlink(dir.path(), instance.join("crash-reports")).unwrap();
    let snapshot = Snapshot::load(dir.path(), &entry, &["Java 21 x64 not found".into()]);
    assert_eq!(snapshot.documents.len(), 1);
    assert_eq!(snapshot.documents[0].source, Source::Console);
    assert_eq!(snapshot.warnings.len(), 2);
}

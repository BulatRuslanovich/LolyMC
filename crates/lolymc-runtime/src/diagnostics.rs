//! Bounded snapshots of one instance's logs. Never follow filenames printed
//! by the game and never open links, device files or arbitrary reports.
use crate::{
    Result,
    downloads::{is_link, local_path},
    storage::{Entry, instance_dir},
};
use lolymc_core::{
    diagnostics::{Export, Journal},
    launch::safe_relative,
};
use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

const MAX_BYTES: u64 = 2 * 1024 * 1024;
const MAX_LINES: usize = 4096;
const MAX_ENTRIES: usize = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Source {
    Console,
    Latest,
    Crash,
}

#[derive(Debug)]
pub struct Document {
    pub source: Source,
    pub journal: Journal,
    pub path: Option<PathBuf>,
    pub modified: Option<SystemTime>,
    pub truncated: bool,
}

#[derive(Default, Debug)]
pub struct Snapshot {
    pub documents: Vec<Document>,
    pub warnings: Vec<String>,
}

impl Snapshot {
    /// An unreadable disk log must not hide a launch failure or another log.
    pub fn load(root: &Path, entry: &Entry, console: &[String]) -> Self {
        let mut snapshot = Self::default();
        if !console.is_empty() {
            snapshot.documents.push(Document {
                source: Source::Console,
                journal: Journal::parse(console.iter().map(String::as_str)),
                path: None,
                modified: None,
                truncated: false,
            });
        }
        let dir = match instance_dir(root, entry) {
            Ok(dir) => dir,
            Err(e) => {
                snapshot.warnings.push(e.to_string());
                return snapshot;
            }
        };
        let latest = local_path(&dir, "logs/latest.log");
        match latest.and_then(|path| read(&path, Source::Latest)) {
            Ok(Some(document)) => snapshot.documents.push(document),
            Ok(None) => {}
            Err(e) => snapshot.warnings.push(format!("logs/latest.log — {e}")),
        }
        let mut newest = None;
        for folder in ["crash-reports", ""] {
            if let Err(e) = find_report(&dir, folder, &mut newest) {
                snapshot.warnings.push(format!("crash-reports / JVM — {e}"));
            }
        }
        if let Some((_, name)) = newest {
            match local_path(&dir, &name).and_then(|path| read(&path, Source::Crash)) {
                Ok(Some(document)) => snapshot.documents.push(document),
                Ok(None) => {}
                Err(e) => snapshot.warnings.push(format!("{name} — {e}")),
            }
        }
        snapshot
    }
}

fn find_report(dir: &Path, folder: &str, newest: &mut Option<(SystemTime, String)>) -> Result<()> {
    let path = if folder.is_empty() {
        dir.into()
    } else {
        local_path(dir, folder)?
    };
    if !path.try_exists()? {
        return Ok(());
    }
    for (i, file) in fs::read_dir(&path)?.enumerate() {
        if i >= MAX_ENTRIES {
            return Err("too many files to identify the newest report".into());
        }
        let file = file?;
        let Ok(name) = file.file_name().into_string() else {
            continue;
        };
        let valid = if folder.is_empty() {
            name.strip_prefix("hs_err_pid")
                .and_then(|s| s.strip_suffix(".log"))
                .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        } else {
            name.starts_with("crash-") && name.ends_with(".txt")
        };
        if !valid || !safe_relative(&name) {
            continue;
        }
        let meta = file.path().symlink_metadata()?;
        if is_link(&meta) || !meta.is_file() {
            continue;
        }
        let relative = if folder.is_empty() {
            name
        } else {
            format!("{folder}/{name}")
        };
        let candidate = (meta.modified()?, relative);
        if newest.as_ref().is_none_or(|last| last < &candidate) {
            *newest = Some(candidate);
        }
    }
    Ok(())
}

fn read(path: &Path, source: Source) -> Result<Option<Document>> {
    let meta = match path.symlink_metadata() {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if is_link(&meta) || !meta.is_file() {
        return Err("expected a regular log file".into());
    }
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    // Latest events are at the end of latest.log. A crash report, including
    // hs_err_pid, starts with the failure followed by a large environment dump.
    let tail = source == Source::Latest;
    let offset = if tail {
        len.saturating_sub(MAX_BYTES)
    } else {
        0
    };
    if offset > 0 {
        file.seek(SeekFrom::Start(offset - 1))?;
    }
    let mut bytes = vec![];
    file.take(len.min(MAX_BYTES) + u64::from(offset > 0))
        .read_to_end(&mut bytes)?;
    let start = if offset > 0 {
        bytes.iter().position(|b| *b == b'\n').map_or(0, |i| i + 1)
    } else {
        0
    };
    let text = String::from_utf8_lossy(&bytes[start..]);
    let mut lines: Vec<_> = if tail {
        text.lines().rev().take(MAX_LINES + 1).collect()
    } else {
        text.lines().take(MAX_LINES + 1).collect()
    };
    let truncated = len > MAX_BYTES || lines.len() > MAX_LINES;
    lines.truncate(MAX_LINES);
    if tail {
        lines.reverse();
    }
    Ok(Some(Document {
        source,
        journal: Journal::parse(lines),
        path: Some(path.to_owned()),
        modified: meta.modified().ok(),
        truncated,
    }))
}

/// Save exactly the reviewed, sanitized text. Existing files are never replaced,
/// including a log or a world file accidentally chosen in the system dialog.
pub fn save(path: &Path, report: &Export) -> Result<()> {
    if !path.is_absolute()
        || !path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(safe_relative)
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
        || report.text().is_empty()
    {
        return Err("choose a new .txt file for a non-empty report".into());
    }
    let mut temporary = tempfile::NamedTempFile::new_in(path.parent().ok_or("missing directory")?)?;
    temporary.write_all(report.text().as_bytes())?;
    temporary.as_file().sync_all()?;
    temporary.persist_noclobber(path)?;
    Ok(())
}

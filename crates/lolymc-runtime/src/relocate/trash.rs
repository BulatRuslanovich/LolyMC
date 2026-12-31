//! The local index is deliberately separate from data directories. It holds
//! Java/JVM preferences that a portable instance record must never supply.
use super::{Preview, paths::check_root};
use crate::{
    Result,
    downloads::{is_link, local_path},
    launch::Cancel,
    storage::{self, Entry},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const LIMIT: u64 = 1024 * 1024;
fn invalid_message() -> &'static str {
    tr!(trash_corrupt_instance_move_record)
}
const INDEX: &str = ".lolymc-trash-index";

pub(super) fn read<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || is_link(&meta) || meta.len() > LIMIT {
        return Err(invalid_message().into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(invalid_message().into());
    }
    Ok(serde_json::from_slice(&bytes)?)
}

pub(super) fn write<T: Serialize>(path: &Path, record: &T) -> Result<()> {
    if path.try_exists()? {
        return Err(tr!(trash_unfinished_operation_detected_restart_lolymc).into());
    }
    let bytes = serde_json::to_vec(record)?;
    if bytes.len() as u64 > LIMIT {
        return Err(tr!(trash_instance_move_record_too_large).into());
    }
    storage::atomic_write(path, &bytes)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ticket {
    schema: u32,
    pub(super) token: String,
    pub(super) time: u64,
    pub(super) entry: Entry,
    pub(super) root: PathBuf,
    pub(super) backups: bool,
    bytes: u64,
    saves: usize,
}

impl Ticket {
    pub fn entry(&self) -> &Entry {
        &self.entry
    }
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
    pub fn save_count(&self) -> usize {
        self.saves
    }
    pub fn timestamp(&self) -> u64 {
        self.time
    }

    pub fn directory(&self) -> PathBuf {
        self.root
            .join(".lolymc-trash")
            .join(&self.token)
            .join("instance")
    }

    pub(super) fn new(preview: &Preview) -> Self {
        Self {
            schema: 1,
            token: storage::new_id(),
            time: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            entry: preview.entry.clone(),
            root: preview.root.clone(),
            backups: preview.snapshot.copies.is_some(),
            bytes: preview.bytes(),
            saves: preview.saves.len(),
        }
    }

    pub(super) fn stored(&self, default_root: &Path) -> Self {
        let mut copy = self.clone();
        if self.root == default_root && self.entry.root.trim().is_empty() {
            copy.root.clear();
        }
        copy
    }

    pub(super) fn resolve(&mut self, default_root: &Path) -> Result<()> {
        self.entry.validate()?;
        if self.root.as_os_str().is_empty() {
            self.root = default_root.to_owned();
        }
        if self.schema != 1
            || self.token.len() != 32
            || !self.token.bytes().all(|c| c.is_ascii_hexdigit())
            || !self.root.is_absolute()
            || (!self.entry.root.trim().is_empty() && Path::new(&self.entry.root) != self.root)
        {
            return Err(invalid_message().into());
        }
        Ok(())
    }

    pub(super) fn bin(&self) -> Result<PathBuf> {
        check_root(&self.root)?;
        local_path(&self.root, &format!(".lolymc-trash/{}", self.token))
    }

    pub(super) fn stage_name(&self) -> String {
        format!(".lolymc-stage-{}", self.token)
    }

    pub(super) fn old_copy(&self) -> Result<PathBuf> {
        check_root(&self.root)?;
        local_path(&self.root, &format!(".lolymc-move-{}", self.token))
    }

    pub(super) fn index(&self, config: &Path) -> Result<PathBuf> {
        local_path(config, &format!("{INDEX}/{}.json", self.token))
    }

    pub(super) fn check(&self, config: &Path, default_root: &Path) -> Result<()> {
        let mut recorded: Self = read(&self.index(config)?)?;
        recorded.resolve(default_root)?;
        if *self != recorded {
            return Err(invalid_message().into());
        }
        Ok(())
    }
}

#[derive(Debug, Default)]
pub struct Catalog {
    pub items: Vec<Ticket>,
    pub warnings: Vec<String>,
}

impl Catalog {
    /// Reading the index does not require the original disk to be mounted.
    pub fn read(config: &Path, default_root: &Path, cancel: &Cancel) -> Result<Self> {
        let mut catalog = Self::default();
        let dir = local_path(config, INDEX)?;
        if !dir.try_exists()? {
            return Ok(catalog);
        }
        for item in fs::read_dir(dir)? {
            cancel.check()?;
            let path = item?.path();
            if path.extension().is_none_or(|v| v != "json") {
                continue;
            }
            let parse = || -> Result<Ticket> {
                let mut ticket: Ticket = read(&path)?;
                ticket.resolve(default_root)?;
                if ticket.index(config)? != path {
                    return Err(invalid_message().into());
                }
                Ok(ticket)
            };
            match parse() {
                Ok(ticket) => catalog.items.push(ticket),
                Err(err) => catalog.warnings.push(format!("{} — {err}", path.display())),
            }
        }
        catalog
            .items
            .sort_by_key(|item| std::cmp::Reverse(item.time));
        Ok(catalog)
    }
}

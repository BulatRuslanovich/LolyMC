use super::Ticket;
use crate::{
    Result,
    downloads::{is_link, local_path},
    storage::{exclusive, path_string},
    worlds::rename_new,
};
use lolymc_core::instances::valid_id;
use std::{
    fs::{self, File},
    io::ErrorKind,
    path::{Component, Path, PathBuf},
};

pub(super) fn check_root(root: &Path) -> Result<()> {
    if !root.is_absolute() || root.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(tr!(paths_enter_a_full_data_path).into());
    }
    for dir in root.ancestors() {
        match dir.symlink_metadata() {
            Ok(meta) if is_link(&meta) || !meta.is_dir() => {
                return Err(tr!(paths_choose_a_regular_folder_without, dir.display()).into());
            }
            Err(err) if err.kind() != ErrorKind::NotFound => return Err(err.into()),
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn check_destination(source: &Path, target: &Path) -> Result<()> {
    check_root(target)?;
    if path_string(target)?.contains(if cfg!(windows) { ';' } else { ':' }) {
        return Err(tr!(paths_the_folder_path_contains_a).into());
    }
    // Never stage under a live instance, a backup or a previous transaction.
    for dir in target.ancestors() {
        if let Some(name) = dir.file_name() {
            let name = name.to_string_lossy().to_lowercase();
            if matches!(name.as_str(), "instances" | "backups" | ".lolymc-trash")
                || name.starts_with(".lolymc-move-")
                || name.starts_with(".lolymc-stage-")
            {
                return Err(tr!(paths_select_a_separate_data_folder).into());
            }
        }
    }
    if target.try_exists()? && source.canonicalize()? == target.canonicalize()? {
        return Err(tr!(paths_this_instance_already_uses_that).into());
    }
    Ok(())
}

#[derive(Debug)]
pub(super) struct Folders {
    pub game: PathBuf,
    pub copies: PathBuf,
}

impl Folders {
    pub fn source(root: &Path, id: &str, ticket: Option<&Ticket>) -> Result<Self> {
        if let Some(ticket) = ticket {
            Self::private(&ticket.bin()?)
        } else {
            Self::active(root, id)
        }
    }

    pub fn active(root: &Path, id: &str) -> Result<Self> {
        check_root(root)?;
        if !valid_id(id) {
            return Err(tr!(paths_invalid_instance_id).into());
        }
        Ok(Self {
            game: local_path(root, &format!("instances/{id}"))?,
            copies: local_path(root, &format!("backups/{id}"))?,
        })
    }

    pub fn private(dir: &Path) -> Result<Self> {
        Ok(Self {
            game: local_path(dir, "instance")?,
            copies: local_path(dir, "backups")?,
        })
    }

    pub fn lock(&self) -> Result<File> {
        if !self.game.is_dir() {
            return Err(tr!(paths_instance_folder_missing, self.game.display()).into());
        }
        let lock = exclusive(&local_path(&self.game, ".lolymc.lock")?)
            .map_err(|_| tr!(paths_instance_folder_busy_close_the))?;
        if lock.metadata()?.len() != 0 {
            return Err(tr!(paths_unexpected_lolymc_lock_file_transfer).into());
        }
        Ok(lock)
    }

    /// Reject even differently capitalized IDs on a case-sensitive filesystem.
    pub fn require_free(&self) -> Result<()> {
        for dir in [&self.game, &self.copies] {
            let parent = dir.parent().ok_or(tr!(import_missing_destination_folder))?;
            if !parent.try_exists()? {
                continue;
            }
            let name = dir.file_name().unwrap().to_string_lossy().to_lowercase();
            for entry in fs::read_dir(parent)? {
                if entry?.file_name().to_string_lossy().to_lowercase() == name {
                    return Err(tr!(paths_folder_occupied_existing_data_kept, dir.display()).into());
                }
            }
        }
        Ok(())
    }

    pub fn paths(&self, backups: bool) -> impl Iterator<Item = &Path> {
        std::iter::once(self.game.as_path()).chain(backups.then_some(self.copies.as_path()))
    }

    pub fn transfer(&self, to: &Self, backups: bool) -> Result<()> {
        for (src, dst) in self.paths(backups).zip(to.paths(backups)) {
            if !src.is_dir() {
                return Err(tr!(paths_no_data_to_move, src.display()).into());
            }
            fs::create_dir_all(dst.parent().ok_or(tr!(import_missing_destination_folder))?)?;
            rename_new(src, dst)?;
        }
        Ok(())
    }
}

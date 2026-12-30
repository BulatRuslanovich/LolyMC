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
        return Err("Укажите полный путь к папке данных без перехода к родительской папке.".into());
    }
    for dir in root.ancestors() {
        match dir.symlink_metadata() {
            Ok(meta) if is_link(&meta) || !meta.is_dir() => {
                return Err(
                    format!("Выберите обычную папку без ссылок — {}", dir.display()).into(),
                );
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
        return Err("Путь к папке содержит разделитель списка путей Java.".into());
    }
    // Never stage under a live instance, a backup or a previous transaction.
    for dir in target.ancestors() {
        if let Some(name) = dir.file_name() {
            let name = name.to_string_lossy().to_lowercase();
            if matches!(name.as_str(), "instances" | "backups" | ".lolymc-trash")
                || name.starts_with(".lolymc-move-")
                || name.starts_with(".lolymc-stage-")
            {
                return Err("Выберите отдельную папку данных вне сборок, копий и корзины.".into());
            }
        }
    }
    if target.try_exists()? && source.canonicalize()? == target.canonicalize()? {
        return Err("Сборка уже хранится в этой папке данных.".into());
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
            return Err("Некорректный идентификатор сборки.".into());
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
            return Err(format!("Не найдена папка сборки — {}", self.game.display()).into());
        }
        let lock = exclusive(&local_path(&self.game, ".lolymc.lock")?)
            .map_err(|_| "Папка сборки занята. Закройте игру и повторите попытку.")?;
        if lock.metadata()?.len() != 0 {
            return Err("Обнаружен нестандартный файл .lolymc.lock, перенос остановлен.".into());
        }
        Ok(lock)
    }

    /// Reject even differently capitalized IDs on a case-sensitive filesystem.
    pub fn require_free(&self) -> Result<()> {
        for dir in [&self.game, &self.copies] {
            let parent = dir.parent().ok_or("Нет папки назначения.")?;
            if !parent.try_exists()? {
                continue;
            }
            let name = dir.file_name().unwrap().to_string_lossy().to_lowercase();
            for entry in fs::read_dir(parent)? {
                if entry?.file_name().to_string_lossy().to_lowercase() == name {
                    return Err(format!(
                        "Папка уже занята. Данные не перезаписаны — {}",
                        dir.display()
                    )
                    .into());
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
                return Err(format!("Нет данных для переноса — {}", src.display()).into());
            }
            fs::create_dir_all(dst.parent().ok_or("Нет папки назначения.")?)?;
            rename_new(src, dst)?;
        }
        Ok(())
    }
}

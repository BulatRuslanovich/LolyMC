//! Browsing is read-only. Enumerate files first and decode only the visible page.
use super::{Backup, BackupKind, Location, Picture, Vault, filename, id_ok, tree::Inventory};
use crate::{
    Result,
    downloads::{is_link, local_path},
    external,
    launch::Cancel,
};
use image::{ImageFormat, ImageReader, Limits};
use std::{
    cmp::Reverse,
    fs::{self, File},
    io::{Cursor, ErrorKind, Read},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Default)]
pub struct Catalog {
    pub worlds: Vec<World>,
    pub screenshots: Vec<Screenshot>,
    pub backups: Vec<Backup>,
    pub warnings: Vec<String>,
}

#[derive(Debug)]
pub struct World {
    pub folder: String,
    pub modified: u64,
    pub bytes: u64,
    pub files: u64,
    pub icon: bool,
}

#[derive(Debug)]
pub struct Screenshot {
    pub name: String,
    pub modified: u64,
    pub bytes: u64,
}

pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

fn timestamp(modified: Option<SystemTime>) -> u64 {
    modified
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |time| time.as_secs())
}

fn is_image(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| matches!(ext.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg"))
}

fn visit(
    dir: Result<PathBuf>,
    cancel: &Cancel,
    warnings: &mut Vec<String>,
    mut inspect: impl FnMut(&Path, &str, &fs::Metadata) -> Result<()>,
) -> Result<()> {
    // A broken entry on one tab must not prevent recovery from another tab.
    let mut warn = |message: String| match warnings.len() {
        0..16 => warnings.push(message),
        16 => warnings.push("Есть и другие пропущенные элементы.".into()),
        _ => {}
    };
    let dir = match dir {
        Ok(dir) => dir,
        Err(e) => {
            warn(e.to_string());
            return Ok(());
        }
    };
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => {
            warn(format!("{} — {e}", dir.display()));
            return Ok(());
        }
    };
    for (index, item) in entries.enumerate() {
        cancel.check()?;
        if index >= 50_000 {
            warn(format!(
                "Показаны только первые 50 000 элементов в {}.",
                dir.display()
            ));
            break;
        }
        let item = match item {
            Ok(item) => item,
            Err(e) => {
                warn(e.to_string());
                continue;
            }
        };
        let Ok(name) = item.file_name().into_string() else {
            warn("Пропущено имя файла не в UTF-8.".into());
            continue;
        };
        if !filename(&name) {
            warn("Пропущено некорректное имя файла.".into());
            continue;
        }
        let path = item.path();
        match path.symlink_metadata() {
            Ok(meta) if is_link(&meta) => warn(format!("Пропущена ссылка «{name}».")),
            Ok(meta) => {
                if let Err(e) = inspect(&path, &name, &meta) {
                    cancel.check()?;
                    warn(format!("«{name}» — {e}"));
                }
            }
            Err(e) => warn(format!("«{name}» — {e}")),
        }
    }
    cancel.check()
}

impl Vault {
    pub fn list(&self, cancel: &Cancel) -> Result<Catalog> {
        cancel.check()?;
        let instance = self.instance()?;
        let mut catalog = Catalog::default();
        visit(
            local_path(&instance, "saves"),
            cancel,
            &mut catalog.warnings,
            |dir, name, meta| {
                if !meta.is_dir()
                    || (!dir.join("level.dat").try_exists()?
                        && !dir.join("level.dat_old").try_exists()?)
                {
                    return Ok(());
                }
                let tree = Inventory::scan(dir, true, cancel)?;
                catalog.worlds.push(World {
                    folder: name.into(),
                    modified: timestamp(tree.latest_write().or_else(|| meta.modified().ok())),
                    bytes: tree.bytes,
                    files: tree.files,
                    icon: dir.join("icon.png").is_file(),
                });
                Ok(())
            },
        )?;
        visit(
            local_path(&instance, "screenshots"),
            cancel,
            &mut catalog.warnings,
            |_, name, meta| {
                if meta.is_file() && is_image(name) {
                    catalog.screenshots.push(Screenshot {
                        name: name.into(),
                        modified: timestamp(meta.modified().ok()),
                        bytes: meta.len(),
                    });
                }
                Ok(())
            },
        )?;
        for kind in [BackupKind::World, BackupKind::Mods] {
            visit(
                self.backup_dir(kind),
                cancel,
                &mut catalog.warnings,
                |_, name, meta| {
                    if meta.is_dir() && id_ok(name) {
                        catalog.backups.push(self.metadata(kind, name)?);
                    }
                    Ok(())
                },
            )?;
        }
        catalog.worlds.sort_by(|a, b| {
            (Reverse(a.modified), &a.folder).cmp(&(Reverse(b.modified), &b.folder))
        });
        catalog
            .screenshots
            .sort_by(|a, b| (Reverse(a.modified), &a.name).cmp(&(Reverse(b.modified), &b.name)));
        catalog
            .backups
            .sort_by(|a, b| (Reverse(a.created), &a.id).cmp(&(Reverse(b.created), &b.id)));
        Ok(catalog)
    }

    fn picture(&self, picture: &Picture) -> Result<PathBuf> {
        let path = match picture {
            Picture::WorldIcon(name) => local_path(&self.world(name)?, "icon.png")?,
            Picture::Screenshot(name) if filename(name) && is_image(name) => {
                local_path(&self.instance()?, &format!("screenshots/{name}"))?
            }
            _ => return Err("Некорректное имя скриншота.".into()),
        };
        if !path.is_file() {
            return Err("Изображение не найдено.".into());
        }
        Ok(path)
    }

    pub fn open(&self, target: &Location) -> Result<()> {
        let path = match target {
            Location::Picture(image) => self.picture(image)?,
            Location::World(name) => self.world(name)?,
            Location::Backups(kind) => {
                self.instance()?;
                let dir = self.backup_dir(*kind)?;
                if !dir.is_dir() {
                    return Err("Папка копий не найдена.".into());
                }
                dir
            }
        };
        external::open_path(&path)
    }

    pub fn thumbnail(&self, picture: &Picture) -> Result<Thumbnail> {
        let path = self.picture(picture)?;
        let (max_size, max_edge, width, height) = match picture {
            Picture::Screenshot(_) => (64 * 1024 * 1024, 8192, 480, 270),
            Picture::WorldIcon(_) => (4 * 1024 * 1024, 1024, 96, 96),
        };
        let file = File::open(path)?;
        if file.metadata()?.len() > max_size {
            return Err("Слишком большой файл изображения.".into());
        }
        let mut data = Vec::new();
        file.take(max_size + 1).read_to_end(&mut data)?;
        if data.len() as u64 > max_size {
            return Err("Слишком большой файл изображения.".into());
        }
        let mut reader = ImageReader::new(Cursor::new(data)).with_guessed_format()?;
        if !matches!(reader.format(), Some(ImageFormat::Png | ImageFormat::Jpeg)) {
            return Err("Не удалось распознать изображение.".into());
        }
        let mut limits = Limits::default();
        limits.max_image_width = Some(max_edge);
        limits.max_image_height = Some(max_edge);
        limits.max_alloc = Some(128 * 1024 * 1024);
        reader.limits(limits);
        let image = reader.decode()?;
        let rgba = image
            .thumbnail(width.min(image.width()), height.min(image.height()))
            .into_rgba8();
        Ok(Thumbnail {
            width: rgba.width(),
            height: rgba.height(),
            rgba: rgba.into_raw(),
        })
    }
}

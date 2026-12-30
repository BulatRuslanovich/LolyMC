//! Read a single PolyMC / Prism instance. Do not follow a path supplied in its
//! configuration. All metadata and all content remain read-only.
use crate::{
    Result,
    downloads::{is_link, local_path},
    launch::Cancel,
    storage::{Entry, new_id},
    worlds::tree::Inventory,
};
use lolymc_core::{
    install::Checksum,
    packs::{clean_name, multimc},
    transfer::{check_components, is_settings, safe_settings},
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

const LIMIT: u64 = 2 * 1024 * 1024;

#[derive(Debug, PartialEq)]
pub(super) struct Metadata {
    pub chosen: PathBuf,
    pub parent: PathBuf,
    pub directory: PathBuf,
    cfg: [u8; 32],
    pack: Option<[u8; 32]>,
}

pub(super) struct Description {
    pub name: String,
    pub entry: Option<Entry>,
    pub notes: Vec<String>,
    pub icon: Option<String>,
}

fn read(path: &Path) -> Result<Vec<u8>> {
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || is_link(&meta) || meta.len() > LIMIT {
        return Err(format!("Ожидается обычный файл до 2 МиБ — {}", path.display()).into());
    }
    let mut bytes = vec![];
    File::open(path)?.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err("Слишком большой файл параметров.".into());
    }
    Ok(bytes)
}

pub(super) fn check_dir(path: &Path) -> Result<()> {
    let info = path.symlink_metadata()?;
    if !path.is_absolute()
        || path
            .components()
            .any(|c| c == std::path::Component::ParentDir)
        || is_link(&info)
        || !info.is_dir()
    {
        return Err("Укажите полный путь к обычной папке сборки.".into());
    }
    Ok(())
}

impl Metadata {
    pub(super) fn read(chosen: &Path) -> Result<(Self, Description)> {
        check_dir(chosen)?;
        let parent = if chosen.join("instance.cfg").try_exists()? {
            chosen
        } else if chosen
            .file_name()
            .and_then(|v| v.to_str())
            .is_some_and(|s| matches!(s, ".minecraft" | "minecraft"))
        {
            chosen.parent().ok_or("Не найдена папка сборки.")?
        } else {
            return Err(
                "Выберите отдельную сборку с instance.cfg и папкой .minecraft или minecraft."
                    .into(),
            );
        };
        check_dir(parent)?;
        let directory = if chosen != parent {
            chosen.to_owned()
        } else {
            let hidden = local_path(parent, ".minecraft")?;
            let plain = local_path(parent, "minecraft")?;
            match (hidden.is_dir(), plain.is_dir()) {
                (true, true) => {
                    return Err(
                        "Найдены обе папки игры. Выберите .minecraft или minecraft отдельно."
                            .into(),
                    );
                }
                (true, false) => hidden,
                (false, true) => plain,
                _ => return Err("Нет игровой папки .minecraft или minecraft.".into()),
            }
        };
        check_dir(&directory)?;
        let cfg = read(&local_path(parent, "instance.cfg")?)?;
        let index = local_path(parent, "mmc-pack.json")?;
        let pack = index.try_exists()?.then(|| read(&index)).transpose()?;
        // Keep only fingerprints in the preview. instance.cfg can contain
        // arbitrary JVM parameters and secrets from the source launcher.
        let description = Self::describe(parent, &cfg, pack.as_deref());
        Ok((
            Self {
                chosen: chosen.into(),
                parent: parent.into(),
                directory,
                cfg: Sha256::digest(&cfg).into(),
                pack: pack.as_deref().map(|bytes| Sha256::digest(bytes).into()),
            },
            description,
        ))
    }

    fn describe(parent: &Path, cfg: &[u8], pack: Option<&[u8]>) -> Description {
        let fallback = parent
            .file_name()
            .and_then(|v| v.to_str())
            .unwrap_or("Сборка");
        let doc = std::str::from_utf8(cfg)
            .map_err(|_| "Не удалось прочитать имя и параметры сборки.".to_string())
            .and_then(|cfg| multimc(cfg, pack, fallback));
        match doc {
            Ok(doc) => {
                let mut notes = Vec::new();
                let entry = if !doc.unsupported_components.is_empty() {
                    notes.push(
                        "Для нестандартных компонентов доступно только сохранение личных данных."
                            .into(),
                    );
                    notes.extend(
                        doc.unsupported_components
                            .iter()
                            .map(|name| format!("Пропущен компонент {}", clean_name(name))),
                    );
                    None
                } else {
                    check_components(&doc.game, doc.loader.as_ref())
                        .and_then(|_| doc.entry(new_id(), &doc.name))
                        .map_err(|err| notes.push(err))
                        .ok()
                };
                if entry.is_some() {
                    notes = doc.notes;
                }
                Description {
                    name: doc.name,
                    entry,
                    notes,
                    icon: doc.cover_key,
                }
            }
            Err(err) => Description {
                name: clean_name(fallback),
                entry: None,
                notes: vec![err, "Можно скопировать миры и скриншоты отдельно.".into()],
                icon: None,
            },
        }
    }
}

pub(super) fn filter_settings(
    dir: &Path,
    inventory: &mut Inventory,
    cancel: &Cancel,
    notes: &mut Vec<String>,
) -> Result<BTreeMap<String, Checksum>> {
    let mut skipped = BTreeSet::new();
    let mut accepted = BTreeMap::new();
    for (path, size) in inventory.files() {
        cancel.check()?;
        if !is_settings(path) {
            continue;
        }
        if size <= LIMIT {
            let bytes = read(&local_path(dir, path)?)?;
            if safe_settings(&bytes) {
                accepted.insert(
                    path.to_owned(),
                    Checksum::Sha256(format!("{:x}", Sha256::digest(&bytes))),
                );
                continue;
            }
        }
        skipped.insert(path.to_owned());
    }
    if !skipped.is_empty() {
        notes.push(format!("Пропущено файлов настроек — {}. Возможны данные входа, команды, двоичные данные или размер больше 2 МиБ.",skipped.len()));
        inventory.exclude(skipped);
    }
    Ok(accepted)
}

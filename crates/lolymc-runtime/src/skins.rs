//! Profile skins are local until the user explicitly requests publication.
use crate::{
    Result,
    downloads::{is_link, local_path},
    storage::atomic_write,
    visuals::Pixels,
};
use image::{ImageFormat, ImageReader, Limits};
use lolymc_core::launch::offline_id;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{Cursor, Read},
    path::{Path, PathBuf},
};

mod network;
pub use network::{Link, publish};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Model {
    Classic,
    Slim,
}

impl Model {
    pub fn name(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Slim => "slim",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Skin {
    texture: Pixels,
    model: Model,
    published: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Record {
    png: Vec<u8>,
    model: Model,
    published: Option<String>,
}

fn read_file(path: &Path) -> Result<Vec<u8>> {
    const LIMIT: u64 = 1024 * 1024;
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || is_link(&meta) || meta.len() > LIMIT {
        return Err("Нужен обычный файл скина размером до 1 МиБ.".into());
    }
    let mut bytes = Vec::new();
    File::open(path)?.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err("Слишком большой файл скина.".into());
    }
    Ok(bytes)
}

fn decode(bytes: &[u8]) -> Result<Pixels> {
    let reader = || ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
    if !matches!(reader().into_dimensions(), Ok((64, 32 | 64))) {
        return Err("Нужен PNG-скин 64×64 или 64×32 пикселя.".into());
    }
    let mut input = reader();
    let mut limits = Limits::default();
    limits.max_image_width = Some(64);
    limits.max_image_height = Some(64);
    limits.max_alloc = Some(4 * 1024 * 1024);
    input.limits(limits);
    let image = input
        .decode()
        .map_err(|_| "Не удалось прочитать PNG-скин.")?
        .into_rgba8();
    if image.pixels().all(|p| p[3] == 0) {
        return Err("Скин полностью прозрачный.".into());
    }
    Ok(image)
}

fn file(config: &Path, nick: &str) -> Result<PathBuf> {
    if !config.is_absolute() {
        return Err("Некорректная папка профилей.".into());
    }
    let id = offline_id(nick)?;
    local_path(config, &format!("skins/{id}.json"))
}

impl Skin {
    pub fn import(path: &Path) -> Result<Self> {
        let texture = decode(&read_file(path)?)?;
        let slim = texture.height() == 64
            && [(54, 20), (55, 31), (46, 52), (47, 63)]
                .iter()
                .all(|&(x, y)| texture[(x, y)][3] == 0);
        Ok(Self {
            texture,
            model: if slim { Model::Slim } else { Model::Classic },
            published: None,
        })
    }
    pub fn texture(&self) -> &Pixels {
        &self.texture
    }
    pub fn model(&self) -> Model {
        self.model
    }
    pub fn set_model(&mut self, model: Model) {
        if self.model != model && self.texture.height() == 64 {
            self.model = model;
            self.published = None;
        }
    }
    pub fn head(&self) -> Pixels {
        let mut face = image::imageops::crop_imm(&self.texture, 8, 8, 8, 8).to_image();
        let hat = image::imageops::crop_imm(&self.texture, 40, 8, 8, 8).to_image();
        image::imageops::overlay(&mut face, &hat, 0, 0);
        image::imageops::resize(&face, 128, 128, image::imageops::FilterType::Nearest)
    }
    pub fn command(&self) -> Option<String> {
        self.published
            .as_ref()
            .map(|id| format!("/skin url \"https://minesk.in/{id}\" {}", self.model.name()))
    }
    fn png(&self) -> Result<Vec<u8>> {
        let mut bytes = Cursor::new(Vec::new());
        self.texture.write_to(&mut bytes, ImageFormat::Png)?;
        Ok(bytes.into_inner())
    }
    pub fn load(config: &Path, nick: &str) -> Result<Option<Self>> {
        let path = file(config, nick)?;
        if !path.try_exists()? {
            return Ok(None);
        }
        let stored: Record =
            serde_json::from_slice(&read_file(&path)?).map_err(|_| "Повреждён файл скина.")?;
        let texture = decode(&stored.png)?;
        if (texture.height() == 32 && stored.model != Model::Classic)
            || stored
                .published
                .as_deref()
                .is_some_and(|id| !network::valid_id(id))
        {
            return Err("Некорректные данные скина.".into());
        }
        Ok(Some(Self {
            texture,
            model: stored.model,
            published: stored.published,
        }))
    }
    pub fn save(&self, config: &Path, nick: &str) -> Result<()> {
        let data = Record {
            png: self.png()?,
            model: self.model,
            published: self.published.clone(),
        };
        let path = file(config, nick)?;
        fs::create_dir_all(path.parent().ok_or("Нет папки профиля")?)?;
        atomic_write(&file(config, nick)?, &serde_json::to_vec(&data)?)
    }
    pub fn remove(config: &Path, nick: &str) -> Result<()> {
        fs::remove_file(file(config, nick)?)?;
        Ok(())
    }
}

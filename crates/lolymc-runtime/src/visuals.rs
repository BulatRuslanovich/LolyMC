//! Local profile and instance pictures. The original file is only read at
//! preview time. Persisting a preview writes a fresh PNG without source metadata.
use crate::{
    Result,
    downloads::{is_link, local_path},
    storage::{atomic_write, exclusive},
};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use lolymc_core::{
    instances::valid_id,
    launch::{offline_id, safe_relative},
};
use std::{
    fs::{self, File},
    io::{Cursor, ErrorKind, Read},
    path::{Component, Path, PathBuf},
};

pub use image::RgbaImage as Pixels;

const MAX_BYTES: u64 = 16 * 1024 * 1024;
const MAX_EDGE: u32 = 8192;
const MAX_PIXELS: u64 = 16_777_216;
const COVER: &str = ".lolymc-cover.png";

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Slot {
    Avatar { config: PathBuf, nick: String },
    Cover { root: PathBuf, id: String },
}

#[derive(Debug)]
pub struct Prepared {
    slot: Slot,
    pixels: Pixels,
    png: Vec<u8>,
}

impl Prepared {
    pub fn preview(&self) -> &Pixels {
        &self.pixels
    }
}

fn read_image(path: &Path) -> Result<Option<DynamicImage>> {
    let meta = match path.symlink_metadata() {
        Ok(meta) => meta,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if is_link(&meta) || !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(tr!(visuals_choose_a_regular_png_or).into());
    }
    let mut bytes = vec![];
    File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(tr!(visuals_image_file_too_large).into());
    }
    let mut reader = ImageReader::new(Cursor::new(&bytes)).with_guessed_format()?;
    if !matches!(reader.format(), Some(ImageFormat::Png | ImageFormat::Jpeg)) {
        return Err(tr!(visuals_only_png_and_jpeg_are).into());
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_EDGE);
    limits.max_image_height = Some(MAX_EDGE);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let (width, height) = decoder.dimensions();
    if width == 0
        || height == 0
        || u64::from(width) * u64::from(height) > MAX_PIXELS
        || decoder.total_bytes() > 64 * 1024 * 1024
    {
        return Err(tr!(visuals_image_resolution_too_high).into());
    }
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(Some(image))
}

fn normalize(mut image: DynamicImage, avatar: bool, small: bool) -> Pixels {
    let (w, h) = if avatar {
        let side = image.width().min(image.height());
        let x = (image.width() - side) / 2;
        let y = (image.height() - side) / 2;
        if image.width() != image.height() {
            image = image.crop_imm(x, y, side, side);
        }
        (160, 160)
    } else if small {
        (208, 112)
    } else {
        (1280, 720)
    };
    if image.width() > w || image.height() > h {
        image = image.thumbnail(w, h);
    }
    image.into_rgba8()
}

fn encode(pixels: &Pixels) -> Result<Vec<u8>> {
    let mut png = Cursor::new(vec![]);
    pixels.write_to(&mut png, ImageFormat::Png)?;
    Ok(png.into_inner())
}

impl Slot {
    fn path(&self) -> Result<PathBuf> {
        match self {
            Self::Avatar { config, nick } if config.is_absolute() => {
                let uuid = offline_id(nick)?;
                local_path(config, &format!("avatars/{uuid}.png"))
            }
            Self::Cover { root, id } if root.is_absolute() && valid_id(id) => {
                local_path(root, &format!("instances/{id}/{COVER}"))
            }
            _ => Err(tr!(visuals_invalid_profile_or_instance_folder).into()),
        }
    }

    pub fn load(&self, small: bool) -> Result<Option<Pixels>> {
        Ok(read_image(&self.path()?)?
            .map(|image| normalize(image, matches!(self, Self::Avatar { .. }), small)))
    }

    pub fn prepare(&self, path: &Path) -> Result<Prepared> {
        let input = read_image(path)?.ok_or(tr!(visuals_image_missing))?;
        let pixels = normalize(input, matches!(self, Self::Avatar { .. }), false);
        let png = encode(&pixels)?;
        Ok(Prepared {
            slot: self.clone(),
            pixels,
            png,
        })
    }

    /// The caller previews and confirms replacement or removal for this slot.
    pub fn apply(&self, selected: Option<&Prepared>) -> Result<()> {
        if selected.is_some_and(|image| &image.slot != self) {
            return Err(tr!(visuals_profile_or_instance_changed_select).into());
        }
        let path = self.path()?;
        let parent = path.parent().ok_or(tr!(visuals_image_folder_missing))?;
        let _lock = match self {
            Self::Cover { .. } => {
                // A portable library can be opened without its data drive.
                // Keep the preview for retry without creating an empty instance.
                if !parent.try_exists()? {
                    return Err(tr!(visuals_instance_missing).into());
                }
                Some(exclusive(&local_path(parent, ".lolymc.lock")?)?)
            }
            Self::Avatar { .. } => {
                if selected.is_some() {
                    fs::create_dir_all(parent)?;
                }
                None
            }
        };
        let path = self.path()?;
        match selected {
            Some(image) => atomic_write(&path, &image.png),
            None => Ok(fs::remove_file(path)?),
        }
    }
}

/// Read only the icon inside an imported instance or an adjacent launcher
/// icon collection. The icon key denotes a single filename stem, never a path.
pub fn foreign_cover(parent: &Path, key: Option<&str>) -> Result<Option<Vec<u8>>> {
    if !parent.is_absolute() || parent.components().any(|c| c == Component::ParentDir) {
        return Err(tr!(visuals_enter_the_full_instance_folder).into());
    }
    #[cfg(windows)]
    if let Some(Component::Prefix(prefix)) = parent.components().next()
        && !matches!(
            prefix.kind(),
            std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)
        )
    {
        return Err(tr!(visuals_select_a_local_instance_folder).into());
    }
    for dir in parent.ancestors() {
        let meta = dir.symlink_metadata()?;
        if !meta.is_dir() || is_link(&meta) {
            return Err(tr!(visuals_cannot_import_a_linked_cover).into());
        }
    }
    let mut icon = read_image(&local_path(parent, "icon.png")?)?;
    if icon.is_none()
        && let Some(key) = key.filter(|value| !value.is_empty())
        && let Some(instances) = parent.parent()
        && instances
            .file_name()
            .is_some_and(|name| name == "instances")
        && let Some(base) = instances.parent()
    {
        if key.len() > 200 || key.contains('/') || !safe_relative(key) {
            return Err(tr!(visuals_invalid_instance_icon_name).into());
        }
        icon = read_image(&local_path(base, &format!("icons/{key}.png"))?)?;
    }
    icon.map(|input| encode(&normalize(input, false, false)))
        .transpose()
}

/// Ask the desktop again on focus, including after returning from Settings.
/// Portals that don't expose desktop animation settings fall back to the
/// saved launcher preference and environment overrides.
pub async fn system_reduced_motion() -> bool {
    #[cfg(target_os = "linux")]
    if let Ok(settings) = ashpd::desktop::settings::Settings::new().await {
        return matches!(
            settings
                .read::<bool>("org.gnome.desktop.interface", "enable-animations")
                .await,
            Ok(false)
        );
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
        };
        let mut enabled = 1_i32;
        // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL into pvParam.
        // The aligned i32 lives through this synchronous call.
        let ok = unsafe {
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0)
        };
        ok != 0 && enabled == 0
    }
    #[cfg(not(windows))]
    false
}

/// Explicit override also works in portable and headless environments.
pub fn reduced_motion() -> bool {
    std::env::var_os("LOLYMC_REDUCED_MOTION").is_some_and(|v| v == "1")
        || std::env::var_os("GTK_ANIMATION_DURATION_SCALE").is_some_and(|v| v == "0")
}

pub(crate) const ICON_BYTES: u64 = 1024 * 1024;
pub(crate) fn thumbnail(bytes: &[u8]) -> Result<Pixels> {
    if bytes.len() as u64 > ICON_BYTES {
        return Err("icon too large".into());
    }
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    if !matches!(
        reader.format(),
        Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP)
    ) {
        return Err("unsupported icon".into());
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(1024);
    limits.max_image_height = Some(1024);
    limits.max_alloc = Some(16 * 1024 * 1024);
    reader.limits(limits);
    let decoder = reader.into_decoder()?;
    if decoder.total_bytes() > 8 * 1024 * 1024 {
        return Err("icon dimensions too large".into());
    }
    let image = DynamicImage::from_decoder(decoder)?;
    Ok(image.thumbnail(96, 96).into_rgba8())
}

#[cfg(test)]
mod thumbnail_tests {
    use super::*;
    #[test]
    fn catalog_webp_icons_use_the_same_dimension_limits_as_local_icons() {
        for width in [192, 1025] {
            let rgba = Pixels::from_pixel(width, 96, image::Rgba([32, 96, 128, 255]));
            let mut encoded = Cursor::new(Vec::new());
            rgba.write_to(&mut encoded, ImageFormat::WebP).unwrap();
            let result = thumbnail(encoded.get_ref());
            if width > 1024 {
                assert!(result.is_err());
            } else {
                assert_eq!(result.unwrap().dimensions(), (96, 48));
            }
        }
    }
}

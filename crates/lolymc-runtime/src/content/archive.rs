//! Inspect only known descriptors and explicitly declared nested JARs.
//! No archive member is extracted to the filesystem.
use super::{Cancel, Kind, Metadata, Result};
use lolymc_core::{
    content::{Mod, read_mod, read_pack},
    launch::safe_relative,
    loader::Kind as Loader,
};
use std::{
    fs::File,
    io::{Cursor, Read, Seek},
    path::Path,
};
use zip::{ZipArchive, result::ZipError};

const MAX_DESCRIPTOR: u64 = 1024 * 1024;
const MAX_NESTED: u64 = 32 * 1024 * 1024;

pub(super) fn member<R: Read + Seek>(
    jar: &mut ZipArchive<R>,
    name: &str,
    limit: u64,
) -> Result<Option<Vec<u8>>> {
    let options = zip::read::ZipReadOptions::default().enforce_header_consistency(true);
    let file = match jar.by_name_with_options(name, options) {
        Ok(file) => file,
        Err(ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if !file.is_file() || file.is_symlink() || file.size() > limit {
        return Err(tr!(archive_invalid_size_or_file_type, [name]).into());
    }
    let mut data = Vec::new();
    file.take(limit + 1).read_to_end(&mut data)?;
    if data.len() as u64 > limit {
        return Err(tr!(archive_file_too_large, [name]).into());
    }
    Ok(Some(data))
}

pub(crate) fn has_shaders<R: Read + Seek>(zip: &ZipArchive<R>) -> Result<bool> {
    let mut found = false;
    for name in zip.file_names() {
        let name = name?;
        found |= name.starts_with("shaders/") && !name.ends_with('/');
    }
    Ok(found)
}

pub(super) enum Detection {
    Content(Option<Kind>),
    Modpack,
}

pub(super) fn detect(path: &Path, name: &str) -> Result<Detection> {
    if Kind::Mod.accepts(name) {
        return Ok(Detection::Content(Some(Kind::Mod)));
    }
    if !Kind::ResourcePack.accepts(name) {
        return Err(tr!(archive_expected_a_jar_or_zip, [name]).into());
    }
    let zip = ZipArchive::new(File::open(path)?)?;
    if zip.len() > 100_000 || zip.is_empty() {
        return Err(tr!(archive_invalid_archive_file_count).into());
    }
    let pack = zip.index_for_name("pack.mcmeta").is_some();
    let shaders = has_shaders(&zip)?;
    // The full index and every path will be validated by the pack importer.
    // A generic manifest.json alongside pack.mcmeta need not be a modpack.
    if zip.index_for_name(crate::packs::MR).is_some()
        || (!pack && !shaders && zip.index_for_name(crate::packs::CF).is_some())
    {
        return Ok(Detection::Modpack);
    }
    Ok(Detection::Content(match (pack, shaders) {
        (true, false) => Some(Kind::ResourcePack),
        (false, true) => Some(Kind::ShaderPack),
        _ => None,
    }))
}

struct Reader<'a> {
    loader: Option<Loader>,
    cancel: &'a Cancel,
    remaining: u64,
    count: usize,
    mods: Vec<Mod>,
    warnings: Vec<String>,
}

impl Reader<'_> {
    fn visit<R: Read + Seek>(&mut self, jar: &mut ZipArchive<R>, depth: usize) -> Result<()> {
        self.cancel.check()?;
        self.count += 1;
        if depth > 4 || self.count > 128 || jar.len() > 100_000 {
            return Err(tr!(archive_too_many_embedded_mod_files).into());
        }
        let mut formats = [
            (Loader::Quilt, "quilt.mod.json"),
            (Loader::Fabric, "fabric.mod.json"),
            (Loader::NeoForge, "META-INF/neoforge.mods.toml"),
            (Loader::Forge, "META-INF/mods.toml"),
        ];
        formats.sort_by_key(|(kind, _)| Some(*kind) != self.loader);
        for (kind, file) in formats {
            let Some(bytes) = member(jar, file, MAX_DESCRIPTOR)? else {
                continue;
            };
            let manifest = member(jar, "META-INF/MANIFEST.MF", MAX_DESCRIPTOR)?.unwrap_or_default();
            let text = String::from_utf8_lossy(&manifest);
            let version = text
                .lines()
                .find_map(|s| s.strip_prefix("Implementation-Version: "));
            let doc = read_mod(kind, &bytes, version)?;
            self.mods.extend(doc.mods.into_iter().map(|mut info| {
                info.embedded = depth > 0;
                info
            }));
            let mut nested = doc.nested;
            if matches!(kind, Loader::Forge | Loader::NeoForge)
                && let Some(data) = member(jar, "META-INF/jarjar/metadata.json", MAX_DESCRIPTOR)?
            {
                let v: serde_json::Value = serde_json::from_slice(&data)?;
                nested.extend(
                    v["jars"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|j| j["path"].as_str().map(str::to_owned)),
                );
            }
            if self.mods.len() > 1024 || nested.len() > 128 {
                return Err(tr!(archive_too_many_mods_in_one).into());
            }
            for path in nested {
                self.cancel.check()?;
                if !safe_relative(&path) || !path.ends_with(".jar") {
                    return Err(tr!(archive_invalid_embedded_jar_path).into());
                }
                let Some(data) = member(jar, &path, self.remaining.min(MAX_NESTED))? else {
                    self.warnings
                        .push(tr!(archive_missing_embedded_file, [path]));
                    continue;
                };
                self.remaining -= data.len() as u64;
                self.visit(&mut ZipArchive::new(Cursor::new(data))?, depth + 1)?;
            }
            return Ok(());
        }
        if depth == 0 {
            self.warnings
                .push(tr!(archive_unknown_mod_metadata_compatibility_unchecked).into())
        }
        Ok(())
    }
}

pub(super) fn inspect(
    path: &Path,
    name: &str,
    kind: Kind,
    loader: Option<Loader>,
    cancel: &Cancel,
) -> Result<Metadata> {
    let mut zip = ZipArchive::new(File::open(path)?)?;
    if zip.len() > 100_000 || zip.is_empty() {
        return Err(tr!(archive_invalid_archive_file_count).into());
    }
    let mut info = Metadata::named(name);
    match kind {
        Kind::Mod => {
            let mut reader = Reader {
                loader,
                cancel,
                remaining: 64 * 1024 * 1024,
                count: 0,
                mods: Vec::new(),
                warnings: Vec::new(),
            };
            reader.visit(&mut zip, 0)?;
            info.set_mods(reader.mods);
            info.warnings = reader.warnings;
        }
        Kind::ResourcePack => {
            if let Some(data) = member(&mut zip, "pack.mcmeta", MAX_DESCRIPTOR)? {
                info = read_pack(name, &data)?;
            } else {
                info.warnings
                    .push(tr!(archive_missing_pack_mcmeta_at_zip).into())
            }
        }
        Kind::ShaderPack => {
            if !has_shaders(&zip)? {
                info.warnings
                    .push(tr!(archive_missing_shader_files_at_zip).into());
            }
        }
    }
    Ok(info)
}

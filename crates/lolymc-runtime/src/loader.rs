//! Fabric and Quilt use Mojang-style version profiles and verified Maven artifacts.
use crate::{
    Result,
    downloads::{client, get_bytes, local_path},
    launch::{Cancel, Progress},
    storage::atomic_write,
};
use lolymc_core::loader::{self, Dependency, Kind, Loader, Maven, Profile, Release};
use reqwest::blocking::Client;
use std::{fs, path::Path};

const MAX_JSON: u64 = 4 * 1024 * 1024;

pub fn list(kind: Kind, game: &str) -> Result<Vec<Release>> {
    let data = get_bytes(&client()?, &kind.list_url(game)?, MAX_JSON)?;
    if kind.has_processors() {
        return Ok(lolymc_core::forge::releases(
            kind,
            game,
            std::str::from_utf8(&data)?,
        )?);
    }
    Ok(loader::releases(kind, &serde_json::from_slice(&data)?)?)
}

pub fn installed(root: &Path, game: &str, loader: &Loader) -> bool {
    loader
        .pin(game)
        .and_then(|pin| local_path(root, &pin).map_err(|e| e.to_string()))
        .is_ok_and(|p| p.is_file())
}
pub fn read(root: &Path, game: &str, loader: &Loader) -> Result<Profile> {
    let path = local_path(root, &loader.pin(game)?)?;
    let meta = fs::metadata(&path)
        .map_err(|_| format!("{loader} is not installed for Minecraft {game}"))?;
    if meta.len() > MAX_JSON || !meta.is_file() {
        return Err("invalid loader profile".into());
    }
    let profile: Profile = serde_json::from_slice(&fs::read(path)?)?;
    profile.artifacts(game, loader)?;
    Ok(profile)
}
pub fn write(root: &Path, game: &str, loader: &Loader, profile: &Profile) -> Result<()> {
    profile.artifacts(game, loader)?;
    let path = local_path(root, &loader.pin(game)?)?;
    fs::create_dir_all(path.parent().ok_or("missing loader directory")?)?;
    atomic_write(&path, &serde_json::to_vec_pretty(profile)?)
}

fn complete(client: &Client, lib: &mut Dependency, cancel: &Cancel) -> Result<()> {
    let coordinate: Maven = lib.name.parse()?;
    let url = format!("{}{}", lib.url, coordinate.path());
    cancel.check()?;
    if lib.checksum().is_none() {
        let text = String::from_utf8(get_bytes(client, &format!("{url}.sha1"), 512)?)?;
        let checksum = text
            .split_whitespace()
            .next()
            .ok_or("empty Maven checksum")?;
        lib.sha1 = Some(checksum.to_owned());
    }
    cancel.check()?;
    if lib.size.is_none() {
        let res = client.head(&url).send().map_err(|e| e.without_url())?;
        if res.status() != reqwest::StatusCode::OK {
            return Err(format!("HTTP {}", res.status()).into());
        }
        let length = res
            .headers()
            .get(reqwest::header::CONTENT_LENGTH)
            .ok_or("missing Maven content length")?;
        lib.size = Some(length.to_str()?.parse()?);
    }
    Ok(())
}
pub fn prepare(
    root: &Path,
    client: &Client,
    game: &str,
    loader: &Loader,
    cancel: &Cancel,
    mut progress: impl FnMut(Progress),
) -> Result<Profile> {
    cancel.check()?;
    if installed(root, game, loader) {
        return read(root, game, loader);
    }
    progress(Progress::Stage(format!("{loader}  ·  Minecraft {game}")));
    let bytes = get_bytes(client, &loader.profile_url(game)?, MAX_JSON)
        .map_err(|e| format!("{loader} + Minecraft {game}: {e}"))?;
    let mut profile: Profile = serde_json::from_slice(&bytes)?;
    // Validate the entire profile before using any repository address.
    profile.validate(game, loader)?;
    let count = profile.libraries.len();
    for (i, lib) in profile.libraries.iter_mut().enumerate() {
        progress(Progress::Stage(format!(
            "{loader}    ·    {} / {count}    ·    {}",
            i + 1,
            lib.name
        )));
        complete(client, lib, cancel).map_err(|e| format!("{}: {e}", lib.name))?;
    }
    profile.artifacts(game, loader)?;
    Ok(profile)
}

#[macro_use]
extern crate lolymc_core;
use reqwest::blocking::Client;
use sha1::{Digest, Sha1};
use std::{error::Error, fs, path::Path, time::Duration};
pub type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;
pub fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha1::digest(data))
}
pub fn client() -> Result<Client> {
    Ok(Client::builder()
        .user_agent(concat!("LolyMC/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()?)
}
pub fn read(
    client: Option<&Client>,
    url: &str,
    path: &Path,
    expected: Option<&str>,
) -> Result<Vec<u8>> {
    if let Some(h) = expected {
        if h.len() != 40 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("invalid SHA1".into());
        }
        if let Ok(data) = fs::read(path)
            && hash(&data) == h
        {
            return Ok(data);
        }
    }
    let Some(c) = client else {
        if expected.is_some() {
            return Err("missing or corrupt cached file".into());
        }
        return Ok(fs::read(path)?);
    };
    if !url.starts_with("https://piston-meta.mojang.com/") {
        return Err("unknown metadata source".into());
    }
    let mut response = c.get(url).send()?.error_for_status()?;
    if !response.status().is_success() {
        return Err("unexpected redirect".into());
    }
    let mut data = Vec::new();
    use std::io::Read;
    (&mut response).take(4_000_001).read_to_end(&mut data)?;
    if data.len() > 4_000_000 || expected.is_some_and(|h| hash(&data) != h) {
        return Err("invalid size or checksum".into());
    }
    serde_json::from_slice::<serde_json::Value>(&data)?;
    let tmp = path.with_extension("part");
    fs::write(&tmp, &data)?;
    fs::rename(tmp, path)?;
    Ok(data)
}
pub mod content;
pub mod diagnostics;
pub mod downloads;
pub mod external;
pub mod forge;
pub mod install;
pub mod java;
pub mod launch;
pub mod loader;
pub mod modrinth;
pub mod packs;
pub mod relocate;
pub mod skins;
pub mod storage;
pub mod temurin;
pub mod transfer;
pub mod updates;
pub mod vanilla;
pub mod visuals;
pub mod worlds;

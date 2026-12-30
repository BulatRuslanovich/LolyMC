//! Selection rules for a private clone and a read-only import. No path is
//! derived from a launcher command or an account in the source installation.
use crate::{
    content::{Code, Inventory, Kind},
    forge,
    instances::Entry,
    launch::safe_relative,
    loader::Loader,
    packs::{self, Group},
};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Clone,
    Import,
    Personal,
}

impl Mode {
    /// Called once per component, before descending into a directory.
    /// A world named e.g. "Accounts" or "Logs" is still a world.
    pub fn include(self, path: &str, directory: bool) -> bool {
        if !safe_relative(path) {
            return false;
        }
        let (top, rest) = path.split_once('/').unwrap_or((path, ""));
        if top == "saves" || top == "screenshots" {
            if rest.is_empty() {
                return directory;
            }
            if self == Self::Clone {
                return true;
            }
            if top == "screenshots" {
                return directory
                    || rest.rsplit_once('.').is_some_and(|(_, ext)| {
                        matches!(ext.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg")
                    });
            }
            // Ignore the world's name when checking individual files. It is
            // optional user text and can contain words like "secret".
            return match rest.split_once('/') {
                None => directory,
                Some((_, file)) => {
                    let rel = format!("saves/world/{file}");
                    packs::classify(&rel) == Group::Data
                }
            };
        }
        match self {
            Self::Personal => false,
            Self::Clone => {
                let name = top.to_ascii_lowercase();
                (!name.starts_with(".lolymc") || name == ".lolymc-cover.png" && !directory)
                    && !name.starts_with("lolymc.")
                    && !name.starts_with(".pending-")
                    && !name.starts_with("hs_err_pid")
                    && !matches!(
                        name.as_str(),
                        ".cache"
                            | ".fabric"
                            | ".quilt"
                            | "cache"
                            | "downloads"
                            | "server-resource-packs"
                            | "crash-reports"
                            | "logs"
                            | "backups"
                            | "session.lock"
                            | "usercache.json"
                            | "launcher_profiles.json"
                            | "launcher_accounts.json"
                            | "accounts.json"
                    )
            }
            Self::Import => {
                // In particular, never import an executable launcher profile,
                // plugins, script directories, caches or command files.
                if directory && rest.is_empty() {
                    return matches!(
                        top,
                        "mods"
                            | "resourcepacks"
                            | "shaderpacks"
                            | "config"
                            | "configs"
                            | "defaultconfigs"
                            | "schematics"
                            | "structures"
                    );
                }
                if !rest.is_empty()
                    && !matches!(
                        top,
                        "mods"
                            | "resourcepacks"
                            | "shaderpacks"
                            | "config"
                            | "configs"
                            | "defaultconfigs"
                            | "schematics"
                            | "structures"
                    )
                {
                    return false;
                }
                if top == "mods" && (directory || rest.contains('/') || Kind::parse(path).is_none())
                {
                    return false;
                }
                if matches!(top, "config" | "configs" | "defaultconfigs") && !directory {
                    let extension = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
                    if !matches!(
                        extension.as_deref(),
                        Some(
                            "cfg"
                                | "json"
                                | "json5"
                                | "toml"
                                | "txt"
                                | "properties"
                                | "yaml"
                                | "yml"
                                | "ini"
                                | "xml"
                        )
                    ) {
                        return false;
                    }
                }
                matches!(packs::classify(path), Group::Content | Group::Settings)
            }
        }
    }
}

pub fn check_components(game: &str, loader: Option<&Loader>) -> Result<(), String> {
    if packs::legacy(game) {
        return Err(format!(
            "Для Minecraft {game} доступен только перенос миров и скриншотов."
        ));
    }
    if let Some(loader) = loader {
        loader.validate(game)?;
        if loader.kind.has_processors() {
            forge::installer_url(game, loader)
                .map_err(|_| format!("Проверьте совместимость {loader} с Minecraft {game}."))?;
        }
    }
    Ok(())
}

/// Only change filenames in the *new* copy and only for an explicitly
/// requested loader change. Keep warnings about unknown formats visible.
pub fn incompatible_mods(from: &Entry, to: &Entry, inventory: &Inventory) -> BTreeSet<String> {
    if from.loader == to.loader {
        return BTreeSet::new();
    }
    let incompatible: BTreeSet<_> = inventory
        .issues
        .iter()
        .filter(|i| i.code == Code::Loader)
        .map(|i| i.path.as_str())
        .collect();
    inventory
        .files
        .iter()
        .filter(|file| {
            file.enabled
                && file.kind == Kind::Mod
                && (to.loader.is_none() || incompatible.contains(file.path.as_str()))
        })
        .map(|file| file.path.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn external_selection_does_not_follow_launcher_settings_or_commands() {
        for file in [
            "options.txt",
            "mods/Мод.jar.disabled",
            "config/plugin.toml",
            "saves/My Secret World/level.dat",
            "screenshots/Игра.PNG",
        ] {
            assert!(Mode::Import.include(file, false), "{file}");
        }
        for file in [
            ".lolymc-content/state.json",
            "logs/latest.log",
            "options.txt.bak",
            "config/credentials.json",
            "config/run.js",
            "mods/sub/x.jar",
            "scripts/run.cfg",
            "instance.cfg",
            "saves/m/run.exe",
            "screenshots/img.cmd",
            "config/../outside",
            "kubejs/startup_scripts/a.js",
            "servers.dat",
        ] {
            assert!(!Mode::Import.include(file, false), "{file}");
        }
        assert!(Mode::Clone.include("config/private.cfg", false));
        assert!(!Mode::Clone.include("lolymc.instance.toml", false));
        assert!(!Mode::Personal.include("mods/x.jar", false));
        assert!(Mode::Personal.include("saves/Logs/region/r.0.0.mca", false));
    }
    #[test]
    fn compatibility_rejects_legacy_and_foreign_components_before_copy() {
        assert!(check_components("1.12.2", None).is_err());
        let neo = "neoforge:21.1.269".parse().unwrap();
        assert!(check_components("1.20.1", Some(&neo)).is_err());
        assert!(check_components("1.21.1", Some(&neo)).is_ok());
    }
}

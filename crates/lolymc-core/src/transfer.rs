//! Selection rules for a private clone and a read-only import. No path is
//! derived from a launcher command or an account in the source installation.
use crate::{
    content::{Code, Inventory, Kind, Severity, analyze},
    forge,
    instances::{Entry, valid_id},
    launch::safe_relative,
    loader::Loader,
    packs::{self, Group},
};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// A move retains the complete instance, including private launcher state.
    Relocate,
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
        if matches!(self, Self::Import | Self::Personal)
            && !directory
            && top != "mods"
            && path.rsplit_once('.').is_some_and(|(_, ext)| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "jar"
                        | "js"
                        | "mjs"
                        | "cjs"
                        | "py"
                        | "pyw"
                        | "psm1"
                        | "psd1"
                        | "lua"
                        | "wsf"
                        | "wsh"
                        | "hta"
                        | "bash"
                        | "zsh"
                        | "fish"
                )
            })
        {
            return false;
        }
        if self != Self::Relocate && matches!(top, "saves" | "screenshots") {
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
            Self::Relocate => path != ".lolymc.lock",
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
                let allowed_folder = matches!(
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
                if directory && rest.is_empty() {
                    return allowed_folder;
                }
                if !rest.is_empty() && !allowed_folder {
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

/// World-specific serverconfig files are mod settings too, even for an
/// export of personal data. Do not treat arbitrary region data as text.
pub fn is_settings(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let top = lower.split('/').next().unwrap_or_default();
    matches!(
        top,
        "config"
            | "configs"
            | "defaultconfigs"
            | "config.json"
            | "options.txt"
            | "optionsof.txt"
            | "optionsshaders.txt"
    ) || (top == "saves" && lower.split('/').nth(2) == Some("serverconfig"))
}

/// Foreign configuration is untrusted. A file with a common credential or
/// process setting is omitted as a whole; never echo its values in a warning.
pub fn safe_settings(bytes: &[u8]) -> bool {
    let Ok(body) = std::str::from_utf8(bytes) else {
        return false;
    };
    if body.contains('\0') {
        return false;
    }
    // JSON can escape letters even in key names. Scan both the original and
    // decoded spelling so a duplicate key cannot conceal an earlier value.
    if body.contains("\\u")
        && let Ok(json) = serde_json::from_slice::<serde_json::Value>(bytes)
        && !settings_text(&json.to_string())
    {
        return false;
    }
    settings_text(body)
}

fn settings_text(body: &str) -> bool {
    !body
        .split(|ch: char| !ch.is_ascii_alphanumeric() && !matches!(ch, '_' | '-' | '.'))
        .filter(|field| field.len() >= 3)
        .any(|field| {
            let key: String = field
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .map(|ch| ch.to_ascii_lowercase())
                .collect();
            matches!(
                key.as_str(),
                "auth"
                    | "bearer"
                    | "oauth"
                    | "credentials"
                    | "authorization"
                    | "prelaunchcommand"
                    | "postexitcommand"
                    | "wrappercommand"
                    | "javapath"
                    | "jvmargs"
                    | "jvmarguments"
                    | "launchcommand"
            ) || [
                "token",
                "password",
                "passwd",
                "secret",
                "privatekey",
                "apikey",
                "accesskey",
                "sessionid",
                "authkey",
                "webhookurl",
            ]
            .iter()
            .any(|suffix| key.ends_with(suffix))
        })
}

/// Preflight includes a normalized external cover, which is not an ordinary
/// file in the source game directory. The actual writes can still fail later.
pub fn check_capacity(available: u64, files: u64, cover: u64) -> Result<(), &'static str> {
    if files
        .checked_add(cover)
        .is_none_or(|needed| needed > available)
    {
        return Err("Недостаточно места для копии. Освободите место и повторите попытку.");
    }
    Ok(())
}

pub fn check_components(game: &str, loader: Option<&Loader>) -> Result<(), String> {
    if !valid_id(game) {
        return Err("Укажите корректную версию Minecraft.".into());
    }
    if packs::legacy(game) {
        return Err(format!(
            "Для Minecraft {game} доступен только перенос миров и скриншотов."
        ));
    }
    if let Some(loader) = loader {
        loader
            .validate(game)
            .map_err(|_| "Проверьте версии Minecraft и загрузчика.")?;
        if loader.kind.has_processors() {
            forge::installer_url(game, loader)
                .map_err(|_| format!("Проверьте совместимость {loader} с Minecraft {game}."))?;
        }
    }
    Ok(())
}

/// Only change filenames in the *new* copy and only for an explicitly
/// requested game / loader change. Compare equivalent sets of files so a
/// pre-existing dependency conflict or an optional recommendation cannot
/// cause an unrelated mod to be switched off.
pub fn incompatible_mods(from: &Entry, to: &Entry, inventory: &Inventory) -> BTreeSet<String> {
    if from.loader == to.loader && from.version == to.version {
        return BTreeSet::new();
    }
    let previous: BTreeSet<_> = analyze(from, &inventory.files).into_iter().collect();
    let incompatible: BTreeSet<_> = inventory
        .issues
        .iter()
        .filter(|issue| {
            issue.severity == Severity::Error
                && (issue.code == Code::Loader
                    || (matches!(issue.code, Code::Version | Code::Conflict | Code::Missing)
                        && !previous.contains(*issue)))
        })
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
            "saves/m/run.JS",
            "saves/m/plugin.jar",
            "resourcepacks/data/run.py",
            "shaderpacks/macro.lua",
            "screenshots/img.cmd",
            "config/../outside",
            "kubejs/startup_scripts/a.js",
            "servers.dat",
        ] {
            assert!(!Mode::Import.include(file, false), "{file}");
        }
        assert!(Mode::Relocate.include("logs/latest.log", false));
        assert!(Mode::Relocate.include("saves/Проверка/.lolymc.lock", false));
        assert!(Mode::Relocate.include(".lolymc-content/state.json", false));
        assert!(!Mode::Relocate.include(".lolymc.lock", false));
        assert!(Mode::Clone.include("config/private.cfg", false));
        assert!(!Mode::Clone.include("lolymc.instance.toml", false));
        assert!(!Mode::Personal.include("mods/x.jar", false));
        assert!(Mode::Personal.include("saves/Logs/region/r.0.0.mca", false));
    }
    #[test]
    fn foreign_configuration_omits_authentication_and_launcher_fields() {
        for unsafe_value in [
            r#"{"accessToken":"hidden"}"#,
            r#"{"api\u004bey":"hidden"}"#,
            "refresh_token=hidden",
            "oauth.password = hidden",
            "API-key=hidden",
            "botToken: hidden",
            "session_id = hidden",
            "Authorization: Bearer hidden",
            "PreLaunchCommand=/tmp/ignored",
            "JvmArgs=ignored",
            "wrapperCommand=ignored",
        ] {
            assert!(!safe_settings(unsafe_value.as_bytes()));
        }
        assert!(!safe_settings(&[0, 0xff]));
        assert!(safe_settings(
            "language=русский\nkey.inventory=E\nfps=120".as_bytes()
        ));
        assert!(is_settings("saves/Лес/serverconfig/test.toml"));
        assert!(!is_settings("saves/Лес/region/r.0.0.mca"));
    }
    #[test]
    fn preflight_counts_cover_and_rejects_overflow_or_insufficient_space() {
        assert!(check_capacity(42, 40, 2).is_ok());
        assert!(check_capacity(42, 40, 3).is_err());
        assert!(check_capacity(0, 1, 0).is_err());
        assert!(check_capacity(u64::MAX, u64::MAX, 1).is_err());
    }
    #[test]
    fn compatibility_rejects_legacy_and_foreign_components_before_copy() {
        assert!(check_components("1.12.2", None).is_err());
        let neo = "neoforge:21.1.269".parse().unwrap();
        assert!(check_components("1.20.1", Some(&neo)).is_err());
        assert!(check_components("1.21.1", Some(&neo)).is_ok());
    }
}

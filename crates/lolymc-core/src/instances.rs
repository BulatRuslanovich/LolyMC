//! Version-independent identities for game directories and local launch preferences.
use crate::launch::{offline_id, safe_relative};
use serde::{Deserialize, Serialize};

pub const DEFAULT_MEMORY: u32 = 3072;

pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 100 && !id.contains('/') && safe_relative(id)
}

pub fn validate_memory(mib: u32) -> Result<(), &'static str> {
    if (512..=65536).contains(&mib) {
        Ok(())
    } else {
        Err("memory must be 512–65536 MiB")
    }
}

/// Paths to programs and JVM options are local settings. Never take them from an imported pack.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Overrides {
    pub java: String,
    pub memory_mib: Option<u32>,
    pub profile: String,
    pub jvm: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub loader: Option<crate::loader::Loader>,
    #[serde(default)]
    pub root: String,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub overrides: Overrides,
}

impl Entry {
    pub fn new(id: String, name: String, version: String) -> Self {
        Self {
            id,
            name,
            version,
            loader: None,
            root: String::new(),
            favorite: false,
            group: String::new(),
            overrides: Overrides::default(),
        }
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if !valid_id(&self.id) || !valid_id(&self.version) {
            return Err("invalid instance ID or version");
        }
        if let Some(loader) = &self.loader {
            loader.validate(&self.version)?;
        }
        if self.name.trim().is_empty()
            || self.name.chars().count() > 80
            || self.name.chars().any(char::is_control)
        {
            return Err("invalid instance name");
        }
        if let Some(mib) = self.overrides.memory_mib {
            validate_memory(mib)?;
        }
        if !self.overrides.profile.is_empty() && offline_id(&self.overrides.profile).is_err() {
            return Err("invalid profile");
        }
        Ok(())
    }

    pub fn settings(&self, defaults: &LaunchSettings) -> LaunchSettings {
        fn resolve(value: &str, fallback: &str) -> String {
            if value.trim().is_empty() {
                fallback
            } else {
                value
            }
            .to_owned()
        }
        LaunchSettings {
            root: resolve(&self.root, &defaults.root),
            java: resolve(&self.overrides.java, &defaults.java),
            nick: resolve(&self.overrides.profile, &defaults.nick),
            memory_mib: self.overrides.memory_mib.unwrap_or(defaults.memory_mib),
            jvm: if self.overrides.jvm.is_empty() {
                defaults.jvm.clone()
            } else {
                self.overrides.jvm.clone()
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchSettings {
    pub root: String,
    pub java: String,
    pub nick: String,
    pub memory_mib: u32,
    pub jvm: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn individual_options_revert_to_inherited_values() {
        let defaults = LaunchSettings {
            root: "/home/games".into(),
            java: "auto".into(),
            nick: "Alex".into(),
            memory_mib: 2048,
            jvm: vec!["-XX:+UseG1GC".into()],
        };
        let mut item = Entry::new("one".into(), "Example".into(), "26.3".into());
        item.overrides = Overrides {
            java: "/opt/java".into(),
            profile: "Steve".into(),
            memory_mib: Some(4096),
            jvm: vec!["-Dexample=yes".into()],
        };
        let custom = item.settings(&defaults);
        assert_eq!(custom.memory_mib, 4096);
        assert_eq!(custom.java, "/opt/java");
        assert_eq!(custom.nick, "Steve");
        assert_eq!(custom.jvm, ["-Dexample=yes"]);
        item.overrides = Overrides::default();
        assert_eq!(item.settings(&defaults), defaults);
    }
}

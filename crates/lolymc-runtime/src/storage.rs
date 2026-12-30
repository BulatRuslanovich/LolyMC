use crate::Result;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub name: String,
    pub version: String,
}
#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct Library {
    pub schema: u32,
    pub root: String,
    pub java: String,
    pub nick: String,
    pub compact: bool,
    pub selected: Option<String>,
    pub instances: Vec<Entry>,
}

pub struct Store {
    path: PathBuf,
    _lock: File,
}
impl Store {
    pub fn local() -> Result<(Self, Option<Library>)> {
        let paths = directories::ProjectDirs::from("", "", "LolyMC")
            .ok_or("cannot locate user config directory")?;
        Self::open(paths.config_dir())
    }
    pub fn open(dir: &Path) -> Result<(Self, Option<Library>)> {
        fs::create_dir_all(dir)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join("library.lock"))?;
        lock.try_lock()
            .map_err(|e| format!("library is locked: {e}"))?;
        let path = dir.join("lolymc.toml");
        let state = match fs::read_to_string(&path) {
            Ok(doc) => {
                let library: Library = toml::from_str(&doc)?;
                if library.schema != 1 {
                    return Err(
                        format!("unsupported configuration schema {}", library.schema).into(),
                    );
                }
                Some(library)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        Ok((Self { path, _lock: lock }, state))
    }
    pub fn save(&self, state: &Library) -> Result<()> {
        let mut temp =
            tempfile::NamedTempFile::new_in(self.path.parent().ok_or("missing config directory")?)?;
        temp.write_all(toml::to_string_pretty(state)?.as_bytes())?;
        temp.as_file().sync_all()?;
        temp.persist(&self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saves_and_reopens_library() {
        let dir = tempfile::tempdir().unwrap();
        let (store, existing) = Store::open(dir.path()).unwrap();
        assert!(existing.is_none());
        assert!(Store::open(dir.path()).is_err());
        let mut data = Library {
            schema: 1,
            root: "/home/Игры".into(),
            java: "java".into(),
            nick: "Alex".into(),
            compact: false,
            selected: None,
            instances: vec![],
        };
        store.save(&data).unwrap();
        data.instances.push(Entry {
            name: "Мой мир".into(),
            version: "26.3".into(),
        });
        data.selected = Some("26.3".into());
        store.save(&data).unwrap();
        drop(store);
        assert_eq!(Store::open(dir.path()).unwrap().1.unwrap(), data);
    }
    #[test]
    fn invalid_config_is_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lolymc.toml");
        fs::write(&path, "invalid").unwrap();
        assert!(Store::open(dir.path()).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "invalid");
    }
}

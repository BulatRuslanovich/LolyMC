//! The library is the commit point. If an edit is interrupted, only undo
//! our own record. A changed record may belong to a second portable library.
use super::*;
use sha2::{Digest, Sha256};
use std::sync::MutexGuard;

const PENDING: &str = ".lolymc-edit.json";

pub(super) fn digest(raw: &str) -> String {
    format!("{:x}", Sha256::digest(raw.as_bytes()))
}

pub(super) fn fingerprint(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(raw) => Ok(Some(digest(&raw))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    root: PathBuf,
    id: String,
    old_config: Option<String>,
    new_config: String,
    previous: Option<String>,
    written: String,
}

impl Edit {
    fn rollback(&self, path: &Path) -> Result<()> {
        let current = fingerprint(path)?;
        if current == self.previous.as_deref().map(digest) {
            return Ok(());
        }
        if current.as_ref() != Some(&self.written) {
            return Err(tr!(library_locked, path.display()).into());
        }
        if let Some(raw) = &self.previous {
            let record: Record = toml::from_str(raw)?;
            record.entry.validate()?;
            if record.schema != 1 || record.entry.id != self.id {
                return Err(tr!(library_previous).into());
            }
            atomic_write(path, raw.as_bytes())
        } else {
            Ok(fs::remove_file(path)?)
        }
    }
}

impl Store {
    pub(super) fn recover_edit(&self) -> Result<()> {
        let pending = local_path(self.config_dir(), PENDING)?;
        if !pending.try_exists()? {
            return Ok(());
        }
        let edit: Edit = serde_json::from_slice(&fs::read(&pending)?)?;
        let current = fingerprint(&self.path)?;
        if current.as_ref() == Some(&edit.new_config) {
            // The record was published before the configuration. Never
            // overwrite a subsequent edit by a different launcher.
            return Ok(fs::remove_file(pending)?);
        }
        if current != edit.old_config {
            return Err(tr!(library_recovery).into());
        }
        let root = if edit.root.as_os_str().is_empty() {
            &self.default_root
        } else {
            &edit.root
        };
        if !root.is_absolute() || !lolymc_core::instances::valid_id(&edit.id) {
            return Err(tr!(library_invalid).into());
        }
        let dir = local_path(root, &format!("instances/{}", edit.id))?;
        let _guard = exclusive(&local_path(&dir, ".lolymc.lock")?)?;
        edit.rollback(&local_path(&dir, RECORD)?)?;
        Ok(fs::remove_file(pending)?)
    }

    fn begin_save(&self) -> Result<MutexGuard<'_, Option<String>>> {
        let expected = self.snapshot.lock().map_err(|_| tr!(library_incomplete))?;
        if self.config_dir().join(PENDING).try_exists()? {
            return Err(tr!(library_restart).into());
        }
        if *expected != fingerprint(&self.path)? {
            return Err(tr!(library_change).into());
        }
        Ok(expected)
    }

    fn commit(&self, raw: &str, expected: &mut Option<String>) -> Result<()> {
        let next = digest(raw);
        if expected.as_ref() != Some(&next) {
            if expected.is_some() {
                let previous = fs::read_to_string(&self.path)?;
                if Some(digest(&previous)) != *expected {
                    return Err(tr!(library_write).into());
                }
                atomic_write(
                    &self.config_dir().join("lolymc.previous.toml"),
                    previous.as_bytes(),
                )?;
            }
            atomic_write(&self.path, raw.as_bytes())?;
            *expected = Some(next);
        }
        Ok(())
    }

    pub fn save(&self, state: &Library) -> Result<()> {
        let mut expected = self.begin_save()?;
        self.commit(&self.encode(state)?, &mut expected)
    }

    pub fn save_item(&self, state: &Library, id: &str) -> Result<()> {
        let mut expected = self.begin_save()?;
        let raw = self.encode(state)?;
        let item = state
            .instances
            .iter()
            .find(|e| e.id == id)
            .ok_or("Missing instance")?;
        let mut root = PathBuf::from(item.settings(&state.defaults()).root);
        if !root.is_absolute() {
            return Err("Installation root must be absolute".into());
        }
        let dir = instance_dir(&root, item)?;
        fs::create_dir_all(&dir)?;
        let _guard = exclusive(&local_path(&dir, ".lolymc.lock")?)?;
        let path = local_path(&dir, RECORD)?;
        let previous = if path.try_exists()? {
            let existing = read_record(&dir)?;
            // Another launcher can have a different config directory yet
            // share this instance. Never save a stale edit over its changes.
            let previous: Library = toml::from_str(&fs::read_to_string(&self.path)?)?;
            let saved = previous
                .instances
                .iter()
                .find(|e| e.id == id)
                .map(portable_entry);
            if saved.as_ref() != Some(&existing) && portable_entry(item) != existing {
                return Err(tr!(library_conflict).into());
            }
            Some(fs::read_to_string(&path)?)
        } else {
            None
        };
        let record = encode_record(item)?;
        if previous.as_deref() == Some(&record) {
            return self.commit(&raw, &mut expected);
        }
        if root == self.default_root {
            root.clear();
        }
        let edit = Edit {
            root,
            id: id.into(),
            old_config: expected.clone(),
            new_config: digest(&raw),
            previous,
            written: digest(&record),
        };
        let pending = local_path(self.config_dir(), PENDING)?;
        atomic_write(&pending, &serde_json::to_vec(&edit)?)?;
        let result =
            atomic_write(&path, record.as_bytes()).and_then(|_| self.commit(&raw, &mut expected));
        if result.is_err() {
            edit.rollback(&path)?;
        }
        // Once committed, a cleanup error must not leave the UI on old data.
        // A remaining journal is handled on restart, before the next write.
        let _ = fs::remove_file(pending);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn library(dir: &Path) -> (Store, Library, PathBuf) {
        let (store, _) = Store::open(dir).unwrap();
        let mut data = store.initial().unwrap();
        data.instances
            .push(Entry::new("one".into(), "Old".into(), "1.21".into()));
        store.save_item(&data, "one").unwrap();
        let path = dir.join("data/instances/one");
        (store, data, path)
    }

    #[test]
    fn rejects_external_edits_and_locked_instances() {
        let temp = tempfile::tempdir().unwrap();
        let (store, mut data, path) = library(temp.path());
        data.instances[0].name = "New".into();
        let lock = exclusive(&path.join(".lolymc.lock")).unwrap();
        assert!(store.save_item(&data, "one").is_err());
        drop(lock);
        fs::write(&store.path, "edited").unwrap();
        assert!(store.save_item(&data, "one").is_err());
        assert_eq!(read_record(&path).unwrap().name, "Old");
        assert_eq!(fs::read_to_string(&store.path).unwrap(), "edited");
    }

    #[test]
    fn two_config_directories_cannot_overwrite_each_others_instance_edits() {
        let temp = tempfile::tempdir().unwrap();
        let (first, mut data, path) = library(temp.path());
        let other = tempfile::tempdir().unwrap();
        let (second, _) = Store::open(other.path()).unwrap();
        second.save(&data).unwrap();
        data.instances[0].name = "New".into();
        first.save_item(&data, "one").unwrap();
        data.instances[0].name = "Stale".into();
        assert!(second.save_item(&data, "one").is_err());
        assert_eq!(read_record(&path).unwrap().name, "New");
    }

    #[test]
    fn failed_commit_restores_record_and_keeps_config() {
        let temp = tempfile::tempdir().unwrap();
        let (store, mut data, path) = library(temp.path());
        data.instances[0].name = "New".into();
        fs::create_dir(temp.path().join("lolymc.previous.toml")).unwrap();
        assert!(store.save_item(&data, "one").is_err());
        assert_eq!(read_record(&path).unwrap().name, "Old");
        assert!(!temp.path().join(PENDING).exists());
        drop(store);
        assert_eq!(
            Store::open(temp.path()).unwrap().1.unwrap().instances[0].name,
            "Old"
        );
    }

    #[test]
    fn restart_recovers_either_side_of_commit_without_clobbering_foreign_edits() {
        for (committed, changed) in [(true, false), (false, false), (false, true)] {
            let temp = tempfile::tempdir().unwrap();
            let (store, mut data, path) = library(temp.path());
            let previous = fs::read_to_string(path.join(RECORD)).unwrap();
            data.instances[0].name = "New".into();
            let edit = Edit {
                root: PathBuf::new(),
                id: "one".into(),
                old_config: fingerprint(&store.path).unwrap(),
                new_config: digest(&store.encode(&data).unwrap()),
                previous: Some(previous.clone()),
                written: digest(&encode_record(&data.instances[0]).unwrap()),
            };
            store.save_item(&data, "one").unwrap();
            if !committed {
                fs::copy(temp.path().join("lolymc.previous.toml"), &store.path).unwrap();
            }
            if changed {
                fs::write(path.join(RECORD), "foreign").unwrap();
            }
            fs::write(
                temp.path().join(PENDING),
                serde_json::to_vec(&edit).unwrap(),
            )
            .unwrap();
            drop(store);
            let result = Store::open(temp.path());
            if changed {
                assert!(result.is_err());
                assert_eq!(fs::read_to_string(path.join(RECORD)).unwrap(), "foreign");
                continue;
            }
            let expected = if committed { "New" } else { "Old" };
            assert_eq!(result.unwrap().1.unwrap().instances[0].name, expected);
            assert_eq!(read_record(&path).unwrap().name, expected);
            assert!(!temp.path().join(PENDING).exists());
        }
    }
}

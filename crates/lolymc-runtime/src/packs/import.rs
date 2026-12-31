use super::{Kind, Origin, Plan, Source, archive, changed_message, origin, verify_remote};
use crate::{
    Result, content,
    downloads::{self, local_path, matches_file},
    launch::{Cancel, Progress},
    storage::{self, Entry, exclusive, instance_dir, new_id},
    worlds::rename_new,
};
use lolymc_core::install::{Artifact, Checksum};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};

/// Copy at most the previewed size, then check for trailing bytes and link/device races.
/// Reading the extra byte also forces the ZIP reader through the CRC check.
fn copy(
    mut source: impl Read,
    target: &Path,
    size: u64,
    checksum: Option<&Checksum>,
    cancel: &Cancel,
) -> Result<()> {
    cancel.check()?;
    fs::create_dir_all(
        target
            .parent()
            .ok_or(tr!(import_missing_destination_folder))?,
    )?;
    let mut file = File::create_new(target)?;
    let mut digest = Sha256::new();
    let mut buffer = vec![0; 128 * 1024];
    let mut left = size;
    while left > 0 {
        cancel.check()?;
        let n = left.min(buffer.len() as u64) as usize;
        source.read_exact(&mut buffer[..n])?;
        digest.update(&buffer[..n]);
        file.write_all(&buffer[..n])?;
        left -= n as u64;
    }
    if source.read(&mut buffer[..1])? != 0 {
        return Err(changed_message().into());
    }
    file.sync_all()?;
    drop(file);
    let sum = Checksum::Sha256(format!("{:x}", digest.finalize()));
    if checksum.is_some_and(|expected| *expected != sum)
        || !matches_file(target, &sum, Some(size), cancel)?
    {
        return Err(changed_message().into());
    }
    Ok(())
}

fn cache_path(sum: &Checksum) -> String {
    format!(".lolymc-packs/cache/{}", sum.hex())
}

impl Plan {
    fn check_source(&self, cancel: &Cancel) -> Result<()> {
        if !matches_file(&self.path, &self.checksum, Some(self.source_size), cancel)? {
            return Err(changed_message().into());
        }
        Ok(())
    }

    pub fn apply(
        &self,
        root: &Path,
        name: &str,
        limit_kib: u32,
        cancel: &Cancel,
        mut report: impl FnMut(Progress),
    ) -> Result<Entry> {
        cancel.check()?;
        let entry = self.description.entry(new_id(), name)?;
        self.validate_layout()?;
        storage::ensure_root(root)?;
        let _lock = exclusive(&local_path(root, ".lolymc-pack.lock")?)?;
        let mut waiting: BTreeSet<usize> = self
            .files()
            .enumerate()
            .filter_map(|(i, r)| (r.selected && r.manual.is_none()).then_some(i))
            .collect();
        let log = self.save_pending(root, &waiting)?;
        self.check_source(cancel)?;
        if let Some(item) = self.files().find(|r| r.missing()) {
            return Err(tr!(
                import_select_file_manually_list_saved,
                item.remote.label(),
                log.display()
            )
            .into());
        }

        let mut queue = BTreeMap::new();
        for r in self.files().filter(|r| r.selected) {
            if let Some(url) = r.download {
                let checksum = r
                    .remote
                    .expected()
                    .into_iter()
                    .next()
                    .ok_or(tr!(import_missing_download_checksum))?;
                let path = cache_path(&checksum);
                let file = Artifact {
                    path: path.clone(),
                    url: url.into(),
                    size: r.size.ok_or(tr!(import_missing_file_size))?,
                    checksum,
                };
                queue.entry(path).or_insert(file);
            }
        }
        let missing = downloads::missing(root, queue.into_values().collect(), cancel, |_, _| {})?;
        // Record only downloads that still need to complete. A cancelled
        // transfer must not mistake an old, same-size corrupt file for a hit.
        let hashes: BTreeSet<_> = missing.iter().map(|f| f.checksum.hex()).collect();
        let initial_count = waiting.len();
        waiting.retain(|&i| {
            matches!(
                &self.description.files[i].source,
                Source::Modrinth(file) if hashes.contains(file.hashes.sha512.as_str())
            )
        });
        if waiting.len() != initial_count {
            self.save_pending(root, &waiting)?;
        }
        let required = self.bytes() + missing.iter().map(|f| f.size).sum::<u64>();
        if fs2::available_space(root)? < required {
            return Err(tr!(import_insufficient_space_for_the_pack).into());
        }
        if !missing.is_empty() {
            report(Progress::Stage(
                tr!(import_downloading_modpack_files).into(),
            ));
            cancel.check()?;
            let outcome = downloads::download(
                &downloads::client()?,
                root,
                &missing,
                limit_kib,
                cancel,
                |info| report(Progress::Download(info)),
            );
            if let Err(error) = outcome {
                // Recheck completed transfers. On cancellation retain anything
                // unverified for a cheap local check at the start of the retry.
                waiting.retain(|&i| {
                    if cancel.check().is_err() {
                        return true;
                    }
                    let remote = &self.description.files[i];
                    let sum = &remote.expected()[0];
                    let Ok(cached) = local_path(root, &cache_path(sum)) else {
                        return true;
                    };
                    !matches_file(&cached, sum, remote.size(), cancel).unwrap_or(false)
                });
                self.save_pending(root, &waiting)?;
                return Err(error);
            }
            waiting.clear();
            self.save_pending(root, &waiting)?;
        }

        // Put both the temporary record and all payloads on the destination volume.
        // discover() cannot see this tree until the final no-replace rename.
        let parent = local_path(root, "instances")?;
        fs::create_dir_all(&parent)?;
        let stage = tempfile::Builder::new()
            .prefix(".import-")
            .tempdir_in(&parent)?;
        let dir = instance_dir(stage.path(), &entry)?;
        fs::create_dir_all(&dir)?;
        let mut origins = BTreeMap::new();
        let mut zip = if self.zipped {
            Some(archive::open(&self.path, cancel)?)
        } else {
            None
        };
        let base = self.path.parent().ok_or(tr!(import_missing_pack_folder))?;
        let total = self.overrides.len() + self.selected.iter().filter(|v| **v).count();
        let mut done = 0;
        for (target, item) in self.overrides.iter() {
            cancel.check()?;
            if done % 32 == 0 {
                report(Progress::Stage(tr!(
                    import_copying_instance_files,
                    [done, total]
                )));
            }
            let destination = local_path(&dir, target)?;
            if let Some(zip) = &mut zip {
                let member = zip.by_name(&item.source)?;
                copy(member, &destination, item.size, None, cancel)?;
            } else {
                let path = local_path(base, &item.source)?;
                if !path.is_file() {
                    return Err(changed_message().into());
                }
                copy(
                    File::open(path)?,
                    &destination,
                    item.size,
                    item.checksum.as_ref(),
                    cancel,
                )?;
            }
            if Kind::parse(target).is_some() {
                origins.insert(target.clone(), Origin::Local);
            }
            done += 1;
        }
        if let Some(zip) = zip
            && archive::digest(zip, cancel)? != self.checksum
        {
            return Err(changed_message().into());
        }

        let copy_files = (|| -> Result<()> {
            for (i, r) in self.files().enumerate().filter(|(_, r)| r.selected) {
                cancel.check()?;
                if done % 16 == 0 {
                    report(Progress::Stage(tr!(
                        import_checking_contents,
                        [done, total]
                    )));
                }
                cancel.check()?;
                // A manual source can disappear or change between review and
                // copy. Put the failing item back on the checklist.
                waiting.insert(i);
                let target = r.target().ok_or(tr!(import_no_modpack_file_selected))?;
                let destination = local_path(&dir, target)?;
                let (path, checksum) = if let Some(local) = self.manual.get(&i) {
                    (local.path.clone(), Some(&local.checksum))
                } else {
                    (
                        local_path(root, &cache_path(&r.remote.expected()[0]))?,
                        None,
                    )
                };
                let meta = path.symlink_metadata()?;
                if !meta.is_file() || downloads::is_link(&meta) {
                    return Err(changed_message().into());
                }
                copy(
                    File::open(path)?,
                    &destination,
                    r.size.ok_or(tr!(import_missing_size))?,
                    checksum,
                    cancel,
                )?;
                verify_remote(&destination, r.remote, cancel)?;
                if Kind::parse(target).is_some() {
                    origins.insert(target.to_owned(), origin(r.remote, self.download(i)));
                }
                waiting.remove(&i);
                done += 1;
            }
            Ok(())
        })();
        if let Err(error) = copy_files {
            self.save_pending(root, &waiting)?;
            return Err(error);
        }
        if !self.zipped {
            self.check_source(cancel)?;
        }
        report(Progress::Stage(tr!(
            import_registering_files,
            [done, total]
        )));
        content::record_import(&dir, origins, cancel)?;
        storage::write_record(stage.path(), &entry)?;
        cancel.check()?;
        let dest = instance_dir(root, &entry)?;
        rename_new(&dir, &dest)?;
        let _ = fs::remove_file(log);
        Ok(entry)
    }
}

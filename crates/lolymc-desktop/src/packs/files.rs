//! Filter visible rows without renumbering the entries in the manifest.
//! Every message carries the original index, even on a filtered later page.
use super::State;
use lolymc_core::packs::Source;
use lolymc_runtime::packs::{FileInfo, Plan};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    Missing,
    Unverified,
    Optional,
}

impl fmt::Display for Filter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::All => tr!(content_all_files),
            Self::Missing => tr!(packs_not_selected),
            Self::Unverified => tr!(packs_no_hash_in_pack),
            Self::Optional => tr!(packs_optional),
        })
    }
}

pub(super) fn unverified(file: &FileInfo<'_>) -> bool {
    matches!(&file.remote.source, Source::CurseForge(cf) if cf.sha1.is_none() && cf.md5.is_none())
}

pub(super) enum Row<'a> {
    File(usize),
    Override(&'a str, u64),
}

#[derive(Default)]
pub(super) struct Files<'a> {
    pub rows: Vec<Row<'a>>,
    pub missing: usize,
    pub unverified: usize,
    pub local: usize,
    pub online: usize,
    pub unknown_size: bool,
}

impl<'a> Files<'a> {
    pub fn new(plan: &'a Plan, state: &State) -> Self {
        let mut files = Self::default();
        let query = state.query.trim().to_lowercase();
        for (index, file) in plan.files().enumerate() {
            if file.selected {
                files.missing += usize::from(file.missing());
                files.local += usize::from(file.manual.is_some());
                files.online += usize::from(file.download.is_some());
                files.unverified += usize::from(unverified(&file));
                files.unknown_size |= file.size.is_none();
            }
            let matches = match state.filter {
                Filter::All => true,
                Filter::Missing => file.missing(),
                Filter::Unverified => unverified(&file),
                Filter::Optional => !file.remote.required,
            };
            if matches
                && (query.is_empty()
                    || file.remote.label().to_lowercase().contains(&query)
                    || file
                        .manual
                        .is_some_and(|path| path.to_lowercase().contains(&query)))
            {
                files.rows.push(Row::File(index));
            }
        }
        if state.filter == Filter::All {
            for (path, size) in plan.overrides() {
                if query.is_empty() || path.to_lowercase().contains(&query) {
                    files.rows.push(Row::Override(path, size));
                }
            }
        }
        files
    }

    pub fn start(&self, requested: usize, page: usize) -> usize {
        let last = self.rows.len().saturating_sub(1) / page * page;
        requested.min(last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Msg, Page,
        content::tests::with_preview,
        packs::{Action, Outcome, Review},
    };
    use lolymc_runtime::launch::Cancel;
    use std::{fs, path::Path, sync::Arc};

    fn package(root: &Path) -> Plan {
        let path = root.join("manifest.json");
        let files = (0..35)
            .map(|i| {
                let hash = if i % 2 == 0 {
                    r#","sha1":"0000000000000000000000000000000000000000""#
                } else {
                    ""
                };
                format!(
                    r#"{{"projectID":{},"fileID":{},"required":{}{} }}"#,
                    100 + i,
                    200 + i,
                    i != 5,
                    hash
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let manifest = format!(
            r#"{{
            "manifestType":"minecraftModpack","manifestVersion":1,"name":"Example",
            "minecraft":{{"version":"1.21.1"}},"files":[{files}]
        }}"#
        );
        fs::write(path, manifest).unwrap();
        fs::create_dir_all(root.join("overrides/config")).unwrap();
        fs::write(root.join("overrides/config/test.txt"), b"local").unwrap();
        Plan::inspect(root, &Cancel::default()).unwrap()
    }

    #[test]
    fn search_and_pagination_preserve_manifest_indices_and_all_missing_counts() {
        with_preview(|app, preview| {
            let plan = Arc::new(package(preview.target().0));
            app.packs.review = Some(Review::Import(plan.clone()));
            app.go(Page::Packs);
            let _ = app.update(Msg::Packs(Action::Filter(Filter::Unverified)));
            let files = Files::new(&plan, &app.packs);
            assert_eq!(files.missing, 34);
            assert_eq!(files.unverified, 16);
            assert_eq!(files.rows.len(), 17);
            assert!(matches!(files.rows[16], Row::File(33)));
            assert_eq!(files.start(32, 16), 16);
            let _ = app.update(Msg::Packs(Action::Offset(16)));
            let _ = app.packs_view();
            let _ = app.update(Msg::Packs(Action::Query("233".into())));
            assert_eq!(app.packs.offset, 0);
            let filtered = Files::new(&plan, &app.packs);
            assert!(matches!(filtered.rows.as_slice(), [Row::File(33)]));
            let _ = app.update(Msg::Packs(Action::Missing));
            assert!(app.packs.query.is_empty());
            assert_eq!(Files::new(&plan, &app.packs).rows.len(), 34);
            let _ = app.update(Msg::Packs(Action::Filter(Filter::Optional)));
            let optional = Files::new(&plan, &app.packs);
            assert!(matches!(optional.rows.as_slice(), [Row::File(5)]));
            let _ = app.update(Msg::Packs(Action::ClearSearch));
            let _ = app.update(Msg::Packs(Action::Query("TEST.txt".into())));
            let config = Files::new(&plan, &app.packs);
            assert!(matches!(
                config.rows.as_slice(),
                [Row::Override("config/test.txt", 5)]
            ));
            let _ = app.packs_view();
        });
    }

    #[test]
    fn late_or_cancelled_selection_does_not_replace_the_current_pack() {
        with_preview(|app, preview| {
            let plan = Arc::new(package(preview.target().0));
            app.packs.review = Some(Review::Import(plan.clone()));
            app.packs.sequence = 4;
            app.packs.busy = true;
            app.job = Some(Cancel::default());
            let mut selected = plan.clone();
            Arc::make_mut(&mut selected).select(5, true).unwrap();
            let _ = app.update(Msg::Packs(Action::Done(
                3,
                Ok(Outcome::Selected(selected.clone(), 1)),
            )));
            assert!(app.packs.busy && app.job.is_some());
            let _ = app.update(Msg::Cancel);
            let _ = app.update(Msg::Packs(Action::Done(
                4,
                Ok(Outcome::Selected(selected, 1)),
            )));
            assert_eq!(app.status, "Операция отменена");
            assert!(app.job.is_none());
            let Some(Review::Import(current)) = &app.packs.review else {
                panic!()
            };
            assert!(Arc::ptr_eq(&plan, current));
            assert!(!current.files().nth(5).unwrap().selected);
        });
    }
}

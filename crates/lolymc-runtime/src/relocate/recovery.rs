//! Interrupt real transactions at each boundary, reopen the store and run
//! startup recovery twice. No simulated removals of the user's only copy.
use super::*;
use crate::{
    relocate::Catalog,
    storage::{self, Entry},
};

#[derive(Clone, Copy, PartialEq)]
enum Stop {
    BeforeRename,
    AfterFirstRename,
    BeforeSave,
    AfterSave,
}

fn interrupted(op: Operation, config: &Path, stop: Stop) -> Result<()> {
    let (store, _) = Store::open(config)?;
    let mut data = store.initial()?;
    let root = PathBuf::from(&data.root);
    let entry = Entry::new("one".into(), "Example".into(), "1.21".into());
    storage::write_record(&root, &entry)?;
    data.instances.push(entry.clone());
    store.save(&data)?;
    let primary = Folders::active(&root, &entry.id)?;
    fs::create_dir_all(&primary.copies)?;
    fs::write(primary.copies.join("world"), b"backup")?;
    fs::write(primary.game.join("options.txt"), b"original")?;
    let cancel = Cancel::default();
    let preview = Arc::new(Preview::active(&data, &entry, &cancel)?);
    let preview = if op == Operation::Restore {
        preview
            .prepare(Operation::Trash, &cancel, |_| {})?
            .commit(&store, &mut data)?
            .finish()?;
        let bin = Catalog::read(config, &root, &cancel)?;
        Arc::new(Preview::discarded(&bin.items[0], &cancel)?)
    } else {
        preview
    };
    let mut job = preview.prepare(op.clone(), &cancel, |_| {})?;
    let next = job.next_library(&data)?;
    let tx = Transaction {
        ticket: job.ticket.clone(),
        op: op.clone(),
    };
    let layout = tx.layout()?;
    tx.start(&layout, config, &root)?;
    if let Some(stage) = job.stage.take() {
        let _ = stage.keep();
    }
    drop(job);
    match stop {
        Stop::BeforeRename => {}
        Stop::AfterFirstRename => {
            if op == Operation::Trash {
                trash::write(&tx.ticket.index(config)?, &tx.ticket.stored(&root))?;
            }
            if let Some((old, stage)) = &layout.copies {
                layout.source.transfer(old, true)?;
                stage.transfer(&layout.target, false)?;
            } else {
                layout.source.transfer(&layout.target, false)?;
            }
        }
        Stop::BeforeSave | Stop::AfterSave => {
            tx.apply(&layout, config, &root)?;
            if stop == Stop::AfterSave {
                store.save(&next)?;
            }
        }
    }
    drop(store);
    let (store, saved) = Store::open(config)?;
    let saved = saved.unwrap();
    recover(&store, &saved)?;
    recover(&store, &saved)?;
    let expected = if stop == Stop::AfterSave {
        &layout.target
    } else {
        &layout.source
    };
    let absent = if stop == Stop::AfterSave {
        &layout.source
    } else {
        &layout.target
    };
    assert_eq!(fs::read(expected.game.join("options.txt"))?, b"original");
    assert_eq!(fs::read(expected.copies.join("world"))?, b"backup");
    assert!(!absent.game.exists());
    assert!(!absent.copies.exists());
    assert!(!config.join(JOURNAL).exists());
    assert_eq!(saved, if stop == Stop::AfterSave { next } else { data });
    let catalog = Catalog::read(config, &root, &cancel)?;
    assert_eq!(catalog.items.len(), usize::from(saved.instances.is_empty()));
    if !saved.instances.is_empty() {
        let active = PathBuf::from(saved.instances[0].settings(&saved.defaults()).root);
        assert_eq!(storage::discover(&active)?.0.len(), 1);
    }
    Ok(())
}

#[test]
fn recover_move_trash_and_restore_before_and_after_the_library_commit() -> Result<()> {
    for stop in [
        Stop::BeforeRename,
        Stop::AfterFirstRename,
        Stop::BeforeSave,
        Stop::AfterSave,
    ] {
        let temp = tempfile::tempdir()?;
        for (index, op) in [
            Operation::Trash,
            Operation::Restore,
            Operation::Move(temp.path().join("disk")),
        ]
        .into_iter()
        .enumerate()
        {
            interrupted(op, &temp.path().join(index.to_string()), stop)?;
        }
    }
    Ok(())
}

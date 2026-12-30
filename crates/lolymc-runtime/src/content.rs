//! Read local JAR and ZIP metadata without loading code. All writes are made under the instance lock.
use crate::{Result,launch::Cancel,storage::Entry};
use lolymc_core::install::Checksum;
pub use lolymc_core::content::{Code,Inventory,Issue,Item,Kind,Metadata,Origin,Severity};
use std::{path::{Path,PathBuf}, collections::BTreeMap};

/// A local or provider-managed file. The source path is never persisted in the instance.
#[derive(Debug,Clone)]
pub struct Input{
    pub path:PathBuf,
    pub name:Option<String>,
    pub kind:Option<Kind>,
    pub origin:Origin,
    pub checksum:Option<Checksum>,
    pub replace:Option<String>,
}
impl Input{
    pub fn local(path:PathBuf)->Self{
        Self{path,name:None,kind:None,origin:Origin::Local,checksum:None,replace:None}
    }
    pub fn remote(path:PathBuf,name:String,kind:Kind,origin:Origin,checksum:Checksum)->Self{
        Self{path,name:Some(name),kind:Some(kind),origin,checksum:Some(checksum),replace:None}
    }
    pub fn replacing(mut self,relative:String)->Self{self.replace=Some(relative);self}
}

#[derive(Debug,Clone)]
pub struct Change {
    pub path:String,
    pub replaces:Option<String>,
    pub size:u64,
    pub sha256:String,
    pub origin:Origin,
}
pub fn recover_locked(dir:&Path)->Result<()> {
    if crate::downloads::local_path(dir,".lolymc-content/journal.json")?.try_exists()? {
        return Err("Обнаружена прерванная запись файлов".into())
    }
    Ok(())
}

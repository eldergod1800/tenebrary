//! In a browser there is no WebDAV: storage doesn't answer pages from
//! elsewhere. The settings of a vault may still mention it.

use uuid::Uuid;

use crate::{Error, Result, Target};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ways {
    pub to_path: bool,
    pub put_new: bool,
}

pub enum WebDavTarget {}

impl WebDavTarget {
    pub fn find(_: &str, _: &str, _: &str) -> Result<WebDavTarget> {
        Err(Error::Target("WebDAV storage can't be used from a browser".into()))
    }
    pub fn new(url: &str, user: &str, password: &str, _: Ways) -> Result<WebDavTarget> {
        Self::find(url, user, password)
    }
    pub fn address(&self) -> &str {
        match *self {}
    }
    pub fn ways(&self) -> Ways {
        match *self {}
    }
}

impl Target for WebDavTarget {
    fn id(&self) -> String {
        match *self {}
    }
    fn get_header(&self) -> Result<Option<Vec<u8>>> {
        match *self {}
    }
    fn put_header(&self, _: &[u8]) -> Result<()> {
        match *self {}
    }
    fn devices(&self) -> Result<Vec<Uuid>> {
        match *self {}
    }
    fn read_log(&self, _: Uuid, _: u64, _: usize) -> Result<Vec<(u64, Vec<u8>)>> {
        match *self {}
    }
    fn append(&self, _: Uuid, _: u64, _: &[u8]) -> Result<()> {
        match *self {}
    }
    fn has_blob(&self, _: &str) -> Result<bool> {
        match *self {}
    }
    fn put_blob(&self, _: &str, _: &[u8]) -> Result<()> {
        match *self {}
    }
    fn get_blob(&self, _: &str) -> Result<Option<Vec<u8>>> {
        match *self {}
    }
}

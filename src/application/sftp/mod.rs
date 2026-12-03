mod core;
mod external;
mod mapping;

pub(crate) use core::RemoteDeleteItem;
pub(crate) use core::SftpApplication;

pub(crate) struct BrowseDirectory {
    pub(crate) path: String,
    pub(crate) children: Vec<BrowseDirectoryEntry>,
}

pub(crate) struct BrowseDirectoryEntry {
    pub(crate) name: String,
    pub(crate) path: String,
}

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TransferIgnoreRules {
    pub(crate) uploads: HashSet<PathBuf>,
    pub(crate) downloads: HashSet<String>,
}

pub(crate) enum TransferIgnorePaths {
    Upload(Vec<PathBuf>),
    Download(Vec<String>),
}

impl TransferIgnoreRules {
    pub(crate) fn ignores_upload(&self, path: &Path) -> bool {
        !self.uploads.is_empty()
            && path
                .ancestors()
                .any(|ancestor| self.uploads.contains(ancestor))
    }

    pub(crate) fn ignores_download(&self, mut path: &str) -> bool {
        if self.downloads.is_empty() {
            return false;
        }
        loop {
            if self.downloads.contains(path) {
                return true;
            }
            match path.rsplit_once('/') {
                Some((parent, _)) if path != "/" => {
                    path = if parent.is_empty() { "/" } else { parent }
                }
                _ => return false,
            }
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct LocalEntry {
    pub(crate) name: String,
    pub(crate) path: PathBuf,
    pub(crate) is_directory: bool,
    pub(crate) size: u64,
    pub(crate) modified_at: Option<SystemTime>,
}

#[derive(Clone, Debug)]
pub(crate) struct SftpEntry {
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) is_directory: bool,
    pub(crate) size: u64,
    pub(crate) modified_at: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FileSignature {
    pub(crate) is_directory: bool,
    pub(crate) size: u64,
    pub(crate) modified_at: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SyncDecision {
    Changed,
    Unchanged,
}

impl FileSignature {
    pub(crate) fn from_local(metadata: &std::fs::Metadata) -> Self {
        Self::new(
            metadata.is_dir(),
            metadata.len(),
            metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| duration.as_secs()),
        )
    }

    pub(crate) fn new(is_directory: bool, size: u64, modified_at: Option<u64>) -> Self {
        Self {
            is_directory,
            size,
            modified_at,
        }
    }

    pub(crate) fn compare(&self, other: &Self) -> SyncDecision {
        if self.is_directory != other.is_directory {
            return SyncDecision::Changed;
        }
        if self.is_directory {
            return SyncDecision::Unchanged;
        }
        if self.size == other.size
            && self.modified_at.is_some()
            && self.modified_at == other.modified_at
        {
            SyncDecision::Unchanged
        } else {
            SyncDecision::Changed
        }
    }
}

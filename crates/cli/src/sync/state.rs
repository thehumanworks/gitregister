//! The state files of a remote, `state/remotes/<remote>/…` (ARCHITECTURE section 4.5).

use register_core::event::RemoteName;
use register_core::sync::Parsed;
use register_core::sync::consent::Consent;
use register_host::{EntryKind, Host, HostError, Layout};

use crate::place::{list, there};

/// The most that is read of a state file.
const MOST_READ: u64 = 1024 * 1024;

/// One of the files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Name {
    /// What the user agreed to.
    Consent,
    /// The ledger commit that was last accepted.
    Trusted,
    /// Why the last run did not finish.
    Error,
    /// That a push to the remote was attempted, and no sync has run since.
    Pushed,
}

impl Name {
    /// All of them.
    const ALL: [Name; 4] = [Name::Consent, Name::Trusted, Name::Error, Name::Pushed];

    fn as_str(self) -> &'static str {
        match self {
            Name::Consent => "consent",
            Name::Trusted => "trusted",
            Name::Error => "error",
            Name::Pushed => "pushed",
        }
    }
}

/// The place of the state files of a remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Files {
    directory: String,
    /// The directory of another name, when the file system takes that one for this one. What is there is not of this
    /// remote.
    of_other: Option<String>,
}

impl Files {
    /// Looks for the directory of a remote. It is the one that is listed with exactly the letters of the name.
    pub fn find(
        host: &mut impl Host,
        layout: &Layout,
        remote: &RemoteName,
    ) -> Result<Files, HostError> {
        let all = format!("{}/state/remotes", layout.register());
        let name = remote.as_str();
        let directory = format!("{all}/{name}");
        let mut of_other = None;
        if there(host.metadata(&directory))?.is_some() {
            let (mut is_listed, mut other) = (false, name.to_string());
            let listed = host.visit_dir(&all, &mut |entry, _| {
                is_listed = entry == Some(name);
                let is_other = |entry: &&str| entry.eq_ignore_ascii_case(name);
                if let Some(entry) = entry.filter(is_other) {
                    other = entry.to_string();
                }
                !is_listed
            });
            // The register can go between the two looks, and then there is no other name either.
            let is_there = there(listed)?.is_some();
            of_other = (is_there && !is_listed).then(|| format!("{all}/{other}"));
        }
        Ok(Files {
            directory,
            of_other,
        })
    }

    /// The directory of another name that stands where that of this one would be. Nothing can be written then.
    pub fn of_other(&self) -> Option<&str> {
        self.of_other.as_deref()
    }

    /// The path of a file.
    pub fn path(&self, name: Name) -> String {
        format!("{}/{}", self.directory, name.as_str())
    }

    /// The directory or the first file in it that is a symbolic link. Nothing is used through one (ARCHITECTURE section
    /// 7.2).
    pub fn link(&self, host: &mut impl Host) -> Result<Option<String>, HostError> {
        if self.of_other.is_some() {
            return Ok(None);
        }
        match there(host.metadata(&self.directory))? {
            None => return Ok(None),
            Some(found) if found.kind == EntryKind::Link => {
                return Ok(Some(self.directory.clone()));
            }
            Some(_) => {}
        }
        let entries = list(host, &self.directory)?.map_or(Vec::new(), |listing| listing.entries);
        let link = entries.iter().find(|entry| entry.kind == EntryKind::Link);
        Ok(link.map(|entry| format!("{}/{}", self.directory, entry.name)))
    }

    /// Whether there is any of the files.
    pub fn has_any(&self, host: &mut impl Host) -> Result<bool, HostError> {
        if self.of_other.is_some() {
            return Ok(false);
        }
        for name in Name::ALL {
            if there(host.metadata(&self.path(name)))?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The bytes of a file, or none when it is not there. One that is too large to be a state file has none that make
    /// sense.
    pub fn read(&self, host: &mut impl Host, name: Name) -> Result<Option<Vec<u8>>, HostError> {
        if self.of_other.is_some() {
            return Ok(None);
        }
        match host.read_file(&self.path(name), MOST_READ) {
            Err(HostError::FileTooLarge { .. }) => Ok(Some(Vec::new())),
            read => there(read),
        }
    }

    /// What the user agreed to. A file that this version cannot read is no consent.
    pub fn consent(&self, host: &mut impl Host) -> Result<Option<Consent>, HostError> {
        let bytes = self.read(host, Name::Consent)?;
        let parsed = bytes.and_then(|bytes| Consent::parse(&bytes).ok());
        Ok(parsed.and_then(Parsed::known))
    }

    /// Writes a file that only its owner can read.
    pub fn write(&self, host: &mut impl Host, name: Name, bytes: &[u8]) -> Result<(), HostError> {
        host.write_file_atomic(&self.path(name), bytes)
    }

    /// Removes a file, if it is there. True when it was.
    pub fn remove(&self, host: &mut impl Host, name: Name) -> Result<bool, HostError> {
        Ok(there(host.remove_file(&self.path(name)))?.is_some())
    }
}

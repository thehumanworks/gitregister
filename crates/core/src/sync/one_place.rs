//! Whether a remote is one repository, as far as its URLs tell. gitregister looks only where it fetches (DECISIONS D50).

use std::fmt;

use super::transport::{Remote, shown_url};
use crate::event::RemoteName;

/// A remote that a push would send to several URLs. A repository that missed one push would stay behind unseen, so
/// nothing is published there. To fetch does no harm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeveralPushUrls {
    setting: String,
}

impl fmt::Display for SeveralPushUrls {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "`{}` has several URLs that a push goes to, and gitregister could not see when one of the repositories stays behind. Give each repository a remote name of its own with `git remote add`",
            self.setting
        )
    }
}

impl std::error::Error for SeveralPushUrls {}

/// Refuses a remote with more than one push URL. It stands beside [`Remote::check_push`].
pub fn check_one_push_url(name: &RemoteName, remote: &Remote) -> Result<(), SeveralPushUrls> {
    if remote.push_urls().len() <= 1 {
        return Ok(());
    }
    let setting = format!("remote.{}.{}", name.as_str(), remote.push_key());
    Err(SeveralPushUrls { setting })
}

/// Whether what is sent goes to another URL than the one that is looked at, so that the two could be two repositories.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Places {
    /// It is one URL.
    One,
    /// There are other URLs, and they differ only in what is not shown of a URL.
    Unseen,
    /// There are other URLs.
    Apart,
}

impl Places {
    /// What a remote has.
    pub fn of(remote: &Remote) -> Places {
        let looked_at = remote.fetch_urls().first();
        let shown = looked_at.map(|url| shown_url(url));
        let push = remote.push_urls();
        if push.iter().all(|push| Some(push) == looked_at) {
            Places::One
        } else if push.iter().all(|push| Some(shown_url(push)) == shown) {
            Places::Unseen
        } else {
            Places::Apart
        }
    }
}

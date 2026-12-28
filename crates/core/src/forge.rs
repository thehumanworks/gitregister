//! Which forge a remote is on, and where its API is (ARCHITECTURE section 5.11, REQ-FORGE-005).
//!
//! What is made of a URL here has no name or password of the user in it, and nothing but plain signs: it goes into a request
//! that has a token beside it.

pub mod comments;
mod decision;
pub mod held;
pub mod keeping;
pub mod mark;
pub mod question;
pub mod shown;
pub mod way;

use std::collections::BTreeSet;
use std::fmt;

use crate::record::Forge;

/// The value of a setting that says which forge a host is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    /// A host that is none of the two public ones is a forge of this kind.
    Forge(Forge),
    /// No forge is asked.
    None,
}

impl Setting {
    /// The setting that a value stands for.
    pub fn parse(value: &str) -> Option<Setting> {
        match value {
            "github" => Some(Setting::Forge(Forge::GitHub)),
            "gitlab" => Some(Setting::Forge(Forge::GitLab)),
            "none" => Some(Setting::None),
            _ => None,
        }
    }
}

/// What the configuration says of the forge of one remote, as far as it counts there (DECISIONS D67).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Said {
    Nothing,
    /// By `register.<remote>.forge`, which is about the host of this remote.
    OfRemote(Setting),
    /// By `register.forge`, which names no host.
    OfAll(Setting),
}

/// Why the URL of a remote leads to no project of a forge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoProject {
    /// The setting is `none`.
    SwitchedOff,
    /// It is a path on this machine, or no address that has a host.
    NoHost,
    /// Nothing says which forge the host is. It is not guessed.
    UnknownHost(String),
    /// `register.forge` would say it, and the remotes name more than one host that is not public: these.
    SeveralHosts(BTreeSet<String>),
    /// The path is not that of a project of this forge.
    NoPath { forge: Forge, host: String },
}

/// The servers that the environment of a pipeline names as its own. Whatever brings a token there also says whose it is, so no
/// name has to be guessed (DECISIONS D67).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Servers {
    github: Option<String>,
    gitlab: Option<String>,
}

/// The server of a pipeline of GitLab, from the values of `CI_SERVER_HOST` and `CI_SERVER_PORT`. The port is there for the usual
/// one too, and what is no port says nothing.
pub fn server_of_gitlab(host: Option<&str>, port: Option<&str>) -> Option<String> {
    let host = host_name(host?)?;
    let port = port.and_then(port_number);
    Some(match port {
        None | Some(HTTPS_PORT | HTTP_PORT) => host,
        Some(port) => format!("{host}:{port}"),
    })
}

/// Whether the server of a pipeline of GitLab is that of a remote on this host. The address of a remote with ssh has no port of
/// the web, so its host alone is compared.
fn is_gitlab(server: &str, host: &str, is_web: bool) -> bool {
    let Some((name, port)) = host_and_port(server) else {
        return false;
    };
    match port {
        Some(port) if is_web => format!("{name}:{port}") == host,
        _ => name == host,
    }
}

impl Servers {
    /// From `GITHUB_SERVER_URL`, an address, and what [`server_of_gitlab`] gives. A value of another shape names none.
    pub fn new(github_url: Option<&str>, gitlab: Option<&str>) -> Servers {
        Servers {
            github: github_url.and_then(server_host),
            gitlab: gitlab.map(str::to_string),
        }
    }

    /// The forge that a host is, when exactly one kind of pipeline names it.
    fn forge(&self, host: &str, is_web: bool) -> Option<Forge> {
        let is_github = self.github.as_deref() == Some(host);
        let gitlab = self.gitlab.as_deref();
        let is_gitlab = gitlab.is_some_and(|server| is_gitlab(server, host, is_web));
        match (is_github, is_gitlab) {
            (true, false) => Some(Forge::GitHub),
            (false, true) => Some(Forge::GitLab),
            _ => None,
        }
    }

    /// The server of GitLab with its port, when a remote whose address has no port of the web is on it. A public host is asked
    /// where it always is, whatever the environment says.
    fn with_port(&self, address: &Address<'_>) -> Option<String> {
        let host = &address.host;
        let is_open = !address.is_web && of_public(host).is_none();
        if !is_open || self.forge(host, false) != Some(Forge::GitLab) {
            return None;
        }
        let (name, port) = host_and_port(self.gitlab.as_deref()?)?;
        port.map(|port| format!("{name}:{port}"))
    }
}

/// The public host of a forge.
fn public(forge: Forge) -> &'static str {
    match forge {
        Forge::GitHub => "github.com",
        Forge::GitLab => "gitlab.com",
    }
}

/// The forge whose public host this is.
fn of_public(host: &str) -> Option<Forge> {
    let mut both = [Forge::GitHub, Forge::GitLab].into_iter();
    both.find(|forge| public(*forge) == host)
}

/// The most bytes in the path of a project.
const MAX_PATH_BYTES: usize = 1_024;

/// The longest name of a host.
const MAX_HOST_BYTES: usize = 253;

/// The port of https, which an address does not name.
const HTTPS_PORT: u16 = 443;

/// The same for http. No question goes there without encryption, but the address of a remote can have it.
const HTTP_PORT: u16 = 80;

/// A project on a forge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    forge: Forge,
    /// In small letters, with its port when that is not the usual one.
    host: String,
    /// Whether the host is said with its port of the web: the address of the remote has it, or the pipeline on this server.
    is_web: bool,
    path: String,
}

impl Project {
    /// The project that the fetch URL of a remote names, by what the configuration says of that remote. Whoever is asked is
    /// given a token, so `register.forge`, which names no host, holds only while the remotes name one that is not public
    /// (DECISIONS D100). `urls` gives the fetch URLs of all remotes after every rewrite, and is asked only when that matters.
    pub fn of_remote<E>(
        url: &str,
        said: Said,
        servers: &Servers,
        urls: impl FnOnce() -> Result<Vec<String>, E>,
    ) -> Result<Result<Project, NoProject>, E> {
        let of_all = match said {
            Said::OfAll(setting @ Setting::Forge(_)) => setting,
            Said::OfAll(Setting::None) => return Ok(Err(NoProject::SwitchedOff)),
            Said::OfRemote(setting) => return Ok(Project::find(url, Some(setting), servers)),
            Said::Nothing => return Ok(Project::find(url, None, servers)),
        };
        let host = match Project::find(url, None, servers) {
            Err(NoProject::UnknownHost(host)) => host,
            found => return Ok(found),
        };
        let urls = urls()?;
        let hosts = urls.iter().filter_map(|url| address_in(url, servers));
        let hosts = hosts.map(|address| address.host);
        let mut hosts: BTreeSet<String> = hosts.filter(|host| of_public(host).is_none()).collect();
        hosts.insert(host);
        Ok(if hosts.len() > 1 {
            Err(NoProject::SeveralHosts(hosts))
        } else {
            Project::find(url, Some(of_all), servers)
        })
    }

    /// The project that the fetch URL of a remote names. The two public hosts are what they are, so that the token of one
    /// forge never goes to the other, and so is the server of the pipeline. For any other host the setting decides, which
    /// has to be about this host.
    pub fn find(
        url: &str,
        setting: Option<Setting>,
        servers: &Servers,
    ) -> Result<Project, NoProject> {
        let said = match setting {
            Some(Setting::None) => return Err(NoProject::SwitchedOff),
            Some(Setting::Forge(forge)) => Some(forge),
            None => None,
        };
        let address = address_in(url, servers).ok_or(NoProject::NoHost)?;
        let Address { host, is_web, path } = address;
        let known = of_public(&host).or_else(|| servers.forge(&host, is_web));
        let Some(forge) = known.or(said) else {
            return Err(NoProject::UnknownHost(host));
        };
        let Some(path) = project_path(forge, path) else {
            return Err(NoProject::NoPath { forge, host });
        };
        let path = path.to_string();
        Ok(Project {
            forge,
            host,
            is_web,
            path,
        })
    }

    pub fn forge(&self) -> Forge {
        self.forge
    }

    /// The host as a request names it: with a port when it is not the usual one.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Whether it is on the public host of its forge.
    pub fn is_public(&self) -> bool {
        self.host == public(self.forge)
    }

    /// Whether the address of a server, as `GITHUB_SERVER_URL` has it, is on the host of this project.
    pub fn is_on(&self, server_url: &str) -> bool {
        server_host(server_url).is_some_and(|host| host == self.host)
    }

    /// The path of the project, such as `group/project`.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The address of the API, without a slash at its end.
    pub fn api(&self) -> String {
        match self.forge {
            Forge::GitHub if self.is_public() => "https://api.github.com".to_string(),
            Forge::GitHub => format!("https://{}/api/v3", self.host),
            Forge::GitLab => format!("https://{}/api/v4", self.host),
        }
    }

    /// The whole address of a question.
    pub fn url(&self, question: &str) -> String {
        match self.forge {
            // The other API of a GitHub Enterprise stands beside this one, and that of github.com below the same name.
            Forge::GitHub if question == comments::GRAPHQL && !self.is_public() => {
                format!("https://{}/api/{question}", self.host)
            }
            _ => format!("{}/{question}", self.api()),
        }
    }
}

/// The name of a forge, as a sentence has it.
pub fn name(forge: Forge) -> &'static str {
    match forge {
        Forge::GitHub => "GitHub",
        Forge::GitLab => "GitLab",
    }
}

impl fmt::Display for Project {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}/{}", name(self.forge), self.host, self.path)
    }
}

/// What a URL says.
struct Address<'a> {
    /// With the port of an address of the web, unless it is the usual one: something else answers there. That of ssh or of
    /// Git's own protocol says nothing about the API.
    host: String,
    is_web: bool,
    path: &'a str,
}

/// The host in the address of a server, which is one of the web. The short form of ssh is for a repository.
fn server_host(url: &str) -> Option<String> {
    let (protocol, rest) = url.split_once("://")?;
    let is_web = ["https", "http"].contains(&protocol.to_ascii_lowercase().as_str());
    // One slash too many is for `curl` to pass over, and this is no address that Git is given.
    let is_plain = is_web && !rest.starts_with('/');
    let address = address(url).filter(|_| is_plain);
    address.map(|address| address.host)
}

/// The same as [`address`], and at the port of the pipeline when only that says where the API of the server is.
fn address_in<'a>(url: &'a str, servers: &Servers) -> Option<Address<'a>> {
    let address = address(url)?;
    Some(match servers.with_port(&address) {
        Some(host) => Address {
            host,
            is_web: true,
            path: address.path,
        },
        None => address,
    })
}

/// Takes a URL apart as Git does: with a protocol, or as `<user>@<host>:<path>`.
fn address(url: &str) -> Option<Address<'_>> {
    let Some((protocol, rest)) = url.split_once("://") else {
        return short_address(url);
    };
    let protocol = protocol.to_ascii_lowercase();
    if !["https", "http", "ssh", "git", "git+ssh", "ssh+git"].contains(&protocol.as_str()) {
        return None;
    }
    let usual = match protocol.as_str() {
        "https" => Some(HTTPS_PORT),
        "http" => Some(HTTP_PORT),
        _ => None,
    };
    // `curl`, which Git reaches the web with, passes over one slash too many before the host and refuses two. In the other
    // protocols the host is empty there.
    let rest = match usual {
        Some(_) => rest.strip_prefix('/').unwrap_or(rest),
        None => rest,
    };
    let (place, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (host, port) = host_and_port(without_user(place))?;
    let Some(usual) = usual else {
        return Some(Address {
            host,
            is_web: false,
            path,
        });
    };
    let host = match port.filter(|port| *port != usual) {
        Some(port) => format!("{host}:{port}"),
        None => host,
    };
    Some(Address {
        host,
        is_web: true,
        path,
    })
}

/// The form without a protocol. Git takes it for one only when no slash stands before the colon. The host can be in
/// brackets, with a port of ssh or because it has colons itself.
fn short_address(url: &str) -> Option<Address<'_>> {
    let start = url.split('/').next().unwrap_or_default();
    let name_ends = start.find('[').filter(|at| {
        let before = start.get(..*at).unwrap_or_default();
        before.is_empty() || before.ends_with('@')
    });
    let (host, path) = match name_ends.and_then(|at| url.get(at..)) {
        Some(rest) => {
            let (inside, path) = rest.strip_prefix('[')?.split_once("]:")?;
            let inside = without_user(inside);
            let host = match inside.matches(':').count() {
                0 | 1 => host_and_port(inside)?.0,
                _ => six(inside)?,
            };
            (host, path)
        }
        None => {
            let (place, _) = start.split_once(':')?;
            let (_, path) = url.split_once(':')?;
            // `<helper>::<address>` starts a program.
            if path.starts_with(':') {
                return None;
            }
            (host_and_port(without_user(place))?.0, path)
        }
    };
    Some(Address {
        host,
        is_web: false,
        path,
    })
}

/// What stands after the name and the password of a user.
fn without_user(place: &str) -> &str {
    place.rsplit_once('@').map_or(place, |(_, host)| host)
}

/// A host in small letters and its port, or none when a request could not name it as it stands.
fn host_and_port(place: &str) -> Option<(String, Option<u16>)> {
    let (host, port) = if let Some(rest) = place.strip_prefix('[') {
        let (inside, after) = rest.split_once(']')?;
        let port = match after {
            "" => "",
            after => after.strip_prefix(':')?,
        };
        (six(inside)?, port)
    } else {
        let (host, port) = place.split_once(':').unwrap_or((place, ""));
        (host_name(host)?, port)
    };
    if port.is_empty() {
        return Some((host, None));
    }
    port_number(port).map(|port| (host, Some(port)))
}

fn port_number(port: &str) -> Option<u16> {
    // `parse` alone would also take a sign.
    let is_number = port.bytes().all(|byte| byte.is_ascii_digit());
    let port = port.parse::<u16>().ok().filter(|port| *port > 0);
    port.filter(|_| is_number)
}

fn host_name(host: &str) -> Option<String> {
    // The dot at the end stands for the root of all names.
    let host = host.strip_suffix('.').unwrap_or(host);
    let is_label = |label: &str| {
        let mut bytes = label.bytes();
        !label.is_empty() && bytes.all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
    };
    let is_host = host.len() <= MAX_HOST_BYTES && host.split('.').all(is_label);
    is_host.then(|| host.to_ascii_lowercase())
}

/// An address of version 6, with the brackets that a URL needs.
fn six(inside: &str) -> Option<String> {
    let mut bytes = inside.bytes();
    let is_address = inside.contains(':')
        && inside.len() <= MAX_HOST_BYTES
        && bytes.all(|byte| byte.is_ascii_hexdigit() || b":.".contains(&byte));
    is_address.then(|| format!("[{}]", inside.to_ascii_lowercase()))
}

/// The path of a project, without what a URL has around it. GitHub has an owner and a name; GitLab has groups in groups.
/// Every name on both is made of the signs that are let through here.
fn project_path(forge: Forge, path: &str) -> Option<&str> {
    // The short form can have a slash before the path, and that of a URL has none any more.
    let path = path.strip_prefix('/').unwrap_or(path);
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let is_name = |name: &str| {
        let mut bytes = name.bytes();
        !["", ".", ".."].contains(&name)
            && bytes.all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
    };
    let names = path.split('/').count();
    let is_deep_enough = match forge {
        Forge::GitHub => names == 2,
        Forge::GitLab => names >= 2,
    };
    let is_project = is_deep_enough && path.len() <= MAX_PATH_BYTES && path.split('/').all(is_name);
    is_project.then_some(path)
}

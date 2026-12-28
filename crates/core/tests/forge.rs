//! Which forge a remote is on, what it is asked and what its answers say (ARCHITECTURE section 5.11).

mod support;

use register_core::forge::question::{
    self, NotUnderstood, Part, Request, part, read_commits, read_numbers, read_project,
    read_request, read_requests,
};
use register_core::forge::{NoProject, Project, Said, Servers, Setting};
use register_core::ids::CommitId;
use register_core::record::Forge;
use support::{Rng, check};

const GITHUB: Option<Setting> = Some(Setting::Forge(Forge::GitHub));
const GITLAB: Option<Setting> = Some(Setting::Forge(Forge::GitLab));

fn id(digit: char) -> CommitId {
    CommitId::new(&digit.to_string().repeat(40)).unwrap()
}

/// `<forge> <host> <project> <address of the API>`, or why there is none.
fn found(url: &str, setting: Option<Setting>) -> String {
    found_in(url, setting, &Servers::default())
}

/// The same in the pipeline of one of these servers.
fn found_in(url: &str, setting: Option<Setting>, servers: &Servers) -> String {
    text_of(Project::find(url, setting, servers))
}

fn text_of(found: Result<Project, NoProject>) -> String {
    match found {
        Ok(project) => {
            let forge = match project.forge() {
                Forge::GitHub => "github",
                Forge::GitLab => "gitlab",
            };
            let (host, path) = (project.host(), project.path());
            format!("{forge} {host} {path} {}", project.api())
        }
        Err(NoProject::SwitchedOff) => "off".to_string(),
        Err(NoProject::NoHost) => "no host".to_string(),
        Err(NoProject::UnknownHost(host)) => format!("unknown {host}"),
        Err(NoProject::SeveralHosts(hosts)) => {
            format!("several {}", Vec::from_iter(hosts).join(" "))
        }
        Err(NoProject::NoPath { host, .. }) => format!("no path {host}"),
    }
}

// REQ-FORGE-005: every form of a URL that Git takes.
#[test]
fn the_url_of_the_remote_says_which_forge_it_is() {
    let hub = "github github.com o/r https://api.github.com";
    let lab = "gitlab gitlab.com g/p https://gitlab.com/api/v4";
    let cases = [
        ("https://github.com/o/r.git", hub),
        ("https://github.com/o/r", hub),
        ("https://github.com/o/r/", hub),
        ("https://github.com/o/r.git/", hub),
        ("http://github.com/o/r.git", hub),
        ("HTTPS://GitHub.com/o/r.git", hub),
        ("https://github.com./o/r.git", hub),
        ("https://github.com:443/o/r.git", hub),
        ("https://someone:hunter2@github.com/o/r.git", hub),
        // `curl` passes over one slash too many, so Git reaches this host.
        ("https:///github.com/o/r.git", hub),
        ("http:///github.com:80/o/r.git", hub),
        ("https:///oauth2:hunter2@gitlab.com/g/p.git", lab),
        (
            "https:///gitlab.example.com:8443/a/b",
            "gitlab gitlab.example.com:8443 a/b https://gitlab.example.com:8443/api/v4",
        ),
        ("git://github.com/o/r.git", hub),
        ("ssh://git@github.com/o/r.git", hub),
        ("ssh://git@github.com:22/o/r.git", hub),
        ("ssh://git@github.com:/o/r.git", hub),
        ("git+ssh://git@github.com/o/r.git", hub),
        ("ssh+git://git@github.com/o/r.git", hub),
        ("git@github.com:o/r.git", hub),
        ("git@github.com:/o/r.git/", hub),
        ("github.com:o/r", hub),
        ("[git@github.com:22]:o/r.git", hub),
        ("git@[github.com:22]:o/r.git", hub),
        ("git@gitlab.com:g/p.git", lab),
        ("https://oauth2:hunter2@gitlab.com/g/p.git", lab),
        (
            "https://gitlab.com/a/b/c/d.git",
            "gitlab gitlab.com a/b/c/d https://gitlab.com/api/v4",
        ),
        (
            "https://gitlab.example.com/a/b.c_d-e.git",
            "gitlab gitlab.example.com a/b.c_d-e https://gitlab.example.com/api/v4",
        ),
        // The port of an https address is the one of the API, and that of ssh is not.
        (
            "https://gitlab.example.com:8443/a/b",
            "gitlab gitlab.example.com:8443 a/b https://gitlab.example.com:8443/api/v4",
        ),
        (
            "ssh://git@gitlab.example.com:2222/a/b.git",
            "gitlab gitlab.example.com a/b https://gitlab.example.com/api/v4",
        ),
        // No question goes without encryption, whatever the address of the remote is. Another port is another host.
        ("http://github.com:80/o/r.git", hub),
        (
            "http://gitlab.example.com:8080/a/b.git",
            "gitlab gitlab.example.com:8080 a/b https://gitlab.example.com:8080/api/v4",
        ),
        (
            "git@github.example.com:o/r.git",
            "github github.example.com o/r https://github.example.com/api/v3",
        ),
        (
            "https://github.example.com:8443/o/r",
            "github github.example.com:8443 o/r https://github.example.com:8443/api/v3",
        ),
    ];
    for (url, expected) in cases {
        let setting = match (url.contains(".example."), expected.starts_with("github")) {
            (false, _) => None,
            (true, true) => GITHUB,
            (true, false) => GITLAB,
        };
        assert_eq!(found(url, setting), expected, "{url}");
    }
}

// REQ-FORGE-005, REQ-NFR-006, DECISIONS D67: the server of a pipeline is known, by its whole name and as its own product.
#[test]
fn the_server_of_a_pipeline_is_known() {
    let hub = Some("https://git.example.com");
    let lab = Some("git.example.com");
    let of_hub = "github git.example.com o/r https://git.example.com/api/v3";
    let of_lab = "gitlab git.example.com o/r https://git.example.com/api/v4";
    let unknown = "unknown git.example.com";
    for (github, gitlab, expected) in [
        (hub, None, of_hub),
        (None, lab, of_lab),
        (Some("https://GIT.example.com:443/"), None, of_hub),
        (None, Some("Git.Example.com."), of_lab),
        // Both cannot be, and nothing says which is.
        (hub, lab, unknown),
        (None, None, unknown),
        (Some("https://example.com"), Some("example.com"), unknown),
        (Some("https://git.example.com.evil.example"), None, unknown),
        (
            Some("git.example.com"),
            Some("https://git.example.com"),
            unknown,
        ),
        (Some("http://git.example.com:80"), None, of_hub),
        // The address of a repository is none of a server.
        (Some("git.example.com:8443"), None, unknown),
        (Some("git@git.example.com:x"), None, unknown),
        (Some("ssh://git.example.com"), None, unknown),
        (Some("git://git.example.com/x"), None, unknown),
        (Some("https://git.example.com:8443"), None, unknown),
        (Some("https:///git.example.com"), None, unknown),
        (Some(""), Some(""), unknown),
        (Some("https://"), Some("git.example.com/x"), unknown),
    ] {
        let servers = Servers::new(github, gitlab);
        for url in ["git@git.example.com:o/r.git", "https://git.example.com/o/r"] {
            assert_eq!(
                found_in(url, None, &servers),
                expected,
                "{github:?} {gitlab:?}"
            );
        }
        // No setting changes the server of a pipeline (DECISIONS D100 point 4). It says what else is not known.
        let set = found_in("git@git.example.com:o/r", GITLAB, &servers);
        let expected = if expected == unknown {
            of_lab
        } else {
            expected
        };
        assert_eq!(set, expected);
    }
    let servers = Servers::new(Some("https://gitlab.com"), Some("github.com"));
    let public = found_in("https://github.com/o/r", None, &servers);
    assert_eq!(public, "github github.com o/r https://api.github.com");
    // Which token is for a host depends on this.
    let project = |url| Project::find(url, GITHUB, &Servers::default()).unwrap();
    let own = project("https://git.example.com:8443/o/r");
    assert!(own.is_on("https://git.example.com:8443") && !own.is_public());
    assert!(!own.is_on("https://git.example.com") && !own.is_on(""));
    let usual = project("git@git.example.com:o/r");
    assert!(usual.is_on("http://git.example.com") && !usual.is_on("git@git.example.com:x"));
    assert!(project("git@github.com:o/r").is_public());
    assert!(!project("https://github.com:8443/o/r").is_public());
    // A server is asked at its own port only.
    let servers = Servers::new(Some("https://git.example.com:8443"), lab);
    let at = |url| found_in(url, None, &servers);
    let api = "https://git.example.com:8443/api/v3";
    let expected = format!("github git.example.com:8443 o/r {api}");
    assert_eq!(at("https://git.example.com:8443/o/r"), expected);
    assert_eq!(at("https://git.example.com/o/r"), of_lab);
    assert_eq!(
        at("https://git.example.com:444/o/r"),
        "unknown git.example.com:444"
    );
}

// REQ-FORGE-005, REQ-NFR-006, DECISIONS D67, D100 point 4: an address of ssh has no port of the web. Where the pipeline names
// one for this server, the API is there. A public host has none, whatever the environment says.
#[test]
fn a_remote_with_ssh_is_asked_at_the_port_of_the_pipeline() {
    let usual = "gitlab git.example.com o/r https://git.example.com/api/v4";
    let other = "gitlab git.example.com:8443 o/r https://git.example.com:8443/api/v4";
    let public = "gitlab gitlab.com o/r https://gitlab.com/api/v4";
    let hub = "github github.com o/r https://api.github.com";
    let lab = Some("git.example.com:8443");
    for (url, github, gitlab, expected) in [
        ("ssh://git@git.example.com:2222/o/r", None, lab, other),
        ("git@GIT.example.com.:o/r.git", None, lab, other),
        ("git://git.example.com/o/r", None, lab, other),
        (
            "git@git.example.com:o/r",
            None,
            Some("git.example.com"),
            usual,
        ),
        // An address of the web says its own port, and only the server of the pipeline is known without a setting.
        ("https://git.example.com:8443/o/r", None, lab, other),
        (
            "https://git.example.com/o/r",
            None,
            lab,
            "unknown git.example.com",
        ),
        (
            "git@other.example.com:o/r",
            None,
            lab,
            "unknown other.example.com",
        ),
        (
            "git@[2001:db8::1]:o/r",
            None,
            Some("[2001:db8::1]:8443"),
            "gitlab [2001:db8::1]:8443 o/r https://[2001:db8::1]:8443/api/v4",
        ),
        ("git@gitlab.com:o/r", None, Some("gitlab.com:8443"), public),
        (
            "ssh://git@gitlab.com:22/o/r",
            None,
            Some("gitlab.com:8443"),
            public,
        ),
        ("git@github.com:o/r", None, Some("github.com:8443"), hub),
        // Both name the host, or the host with this port, and nothing says which it is.
        (
            "git@git.example.com:o/r",
            Some("https://git.example.com"),
            lab,
            "unknown git.example.com",
        ),
        (
            "git@git.example.com:o/r",
            Some("https://git.example.com:8443"),
            lab,
            "unknown git.example.com:8443",
        ),
    ] {
        let servers = Servers::new(github, gitlab);
        let found = found_in(url, None, &servers);
        assert_eq!(found, expected, "{url} {github:?} {gitlab:?}");
    }
    // No setting changes it, and without the pipeline nobody knows of the port.
    let (url, servers) = ("git@git.example.com:o/r", Servers::new(None, lab));
    for setting in [None, GITHUB, GITLAB] {
        assert_eq!(found_in(url, setting, &servers), other);
    }
    assert_eq!(found(url, GITLAB), usual);
    // The remote with ssh stands for the server of the pipeline, so `register.forge` would hold for two of them.
    let (own, said) = (
        "https://git.example.com/o/r",
        Said::OfAll(Setting::Forge(Forge::GitLab)),
    );
    let all = |servers: &Servers| {
        let urls = || Ok::<_, ()>(vec![own.to_string(), url.to_string()]);
        text_of(Project::of_remote(own, said, servers, urls).unwrap())
    };
    assert_eq!(
        all(&servers),
        "several git.example.com git.example.com:8443"
    );
    assert_eq!(all(&Servers::default()), usual);
}

// REQ-FORGE-005, REQ-NFR-006, DECISIONS D67: a public host is what it is, so the token of one forge never goes to the other.
#[test]
fn the_setting_does_not_change_a_public_host() {
    let hub = "github github.com o/r https://api.github.com";
    let lab = "gitlab gitlab.com o/r https://gitlab.com/api/v4";
    for setting in [None, GITHUB, GITLAB] {
        assert_eq!(found("git@github.com:o/r.git", setting), hub);
        assert_eq!(found("https://gitlab.com:443/o/r", setting), lab);
    }
    let port = "gitlab github.com:8443 o/r https://github.com:8443/api/v4";
    assert_eq!(found("https://github.com:8443/o/r", GITLAB), port);
    assert_eq!(found("https://github.com/o/r", Some(Setting::None)), "off");
}

// REQ-FORGE-005, DECISIONS D53 point 9, D67: whoever is asked is given a token, and a name proves nothing.
#[test]
fn a_host_that_does_not_say_it_is_not_guessed() {
    for (url, host) in [
        ("https://github.example.com/o/r", "github.example.com"),
        ("git@gitlab.example.com:o/r", "gitlab.example.com"),
        ("https://github.evil.example/o/r", "github.evil.example"),
        (
            "https://github.com.evil.example/o/r",
            "github.com.evil.example",
        ),
        ("https://gitlab/o/r", "gitlab"),
        ("git@github:o/r", "github"),
        ("git@github.com-work:o/r", "github.com-work"),
        ("https://github.com:8443/o/r", "github.com:8443"),
        ("http://gitlab.com:8080/o/r", "gitlab.com:8080"),
        ("https://git.example.com/o/r.git", "git.example.com"),
        ("git@code.example.com:o/r.git", "code.example.com"),
        ("https://mygitlab.example.com/o/r", "mygitlab.example.com"),
        ("https://gitlab-ci.example.com/o/r", "gitlab-ci.example.com"),
        ("https://example.com/gitlab/o/r", "example.com"),
        ("https://example.gitlab.com/o/r", "example.gitlab.com"),
        ("https://github.com@evil.example/o/r", "evil.example"),
        ("https://evil.example/github.com/o/r", "evil.example"),
        ("https://notgithub.com/o/r", "notgithub.com"),
        ("https://www.github.com/o/r", "www.github.com"),
        ("https://bitbucket.org/o/r", "bitbucket.org"),
        ("git@work:o/r.git", "work"),
        ("https://[2001:db8::1]/o/r", "[2001:db8::1]"),
    ] {
        assert_eq!(found(url, None), format!("unknown {host}"), "{url}");
    }
    // The setting says it, whatever the host is called.
    for (url, setting, expected) in [
        (
            "https://git.example.com:444/g/s/p.git",
            GITLAB,
            "gitlab git.example.com:444 g/s/p https://git.example.com:444/api/v4",
        ),
        (
            "git@git.example.com:o/r.git",
            GITHUB,
            "github git.example.com o/r https://git.example.com/api/v3",
        ),
        (
            "ssh://git@[2001:db8::1]:22/o/r",
            GITLAB,
            "gitlab [2001:db8::1] o/r https://[2001:db8::1]/api/v4",
        ),
        (
            "git@[2001:DB8::1]:o/r",
            GITLAB,
            "gitlab [2001:db8::1] o/r https://[2001:db8::1]/api/v4",
        ),
        (
            "https://gitlab.example.com/o/r",
            GITHUB,
            "github gitlab.example.com o/r https://gitlab.example.com/api/v3",
        ),
        ("https://github.com/o/r", Some(Setting::None), "off"),
        ("/srv/git/r.git", Some(Setting::None), "off"),
    ] {
        assert_eq!(found(url, setting), expected, "{url}");
    }
}

// REQ-FORGE-005, REQ-NFR-006: what is no address of a project gives no question.
#[test]
fn an_address_without_a_host_or_a_project_is_refused() {
    let long = format!("https://github.com/o/{}", "r".repeat(2_000));
    for url in [
        "",
        "/srv/git/r.git",
        "../r.git",
        "./github.com:o/r",
        "r.git",
        "file:///srv/git/r.git",
        "file://github.com/o/r",
        "ext::ssh github.com o/r",
        "helper::https://github.com/o/r",
        "https://",
        // Git refuses these: `curl` does not take two slashes too many, and ssh and Git's own protocol have an empty host
        // where one is.
        "https:///",
        "https:////github.com/o/r",
        "http:////github.com/o/r",
        "https://///github.com/o/r",
        "ssh:///github.com/o/r",
        "git+ssh:///git@github.com/o/r",
        "git:///github.com/o/r",
        "https://github..com/o/r",
        "https://github.com:port/o/r",
        "https://github.com:0/o/r",
        "https://github.com:+22/o/r",
        "https://github.com:99999/o/r",
        "https://git hub.com/o/r",
        "https://github.com\\@evil.example\\/o/r",
        "https://github.com%2fevil.example/o/r",
        "https://github.com\"/o/r",
        "https://[github.com/o/r",
        "https://[::1/o/r",
        "https://[]/o/r",
        "https://gïthub.com/o/r",
        ":o/r",
    ] {
        assert_eq!(found(url, GITHUB), "no host", "{url}");
    }
    for url in [
        "https://github.com",
        "https://github.com/",
        "https://github.com/o",
        "https://github.com/o/r/s",
        "https://github.com//r",
        "https://github.com/o/.git",
        "https://github.com/o/..",
        "https://github.com/./r",
        "https://github.com/o/r?x=1",
        "https://github.com/o/r#x",
        "https://github.com/o/r%2f..",
        "https://github.com/o/{r}",
        "https://github.com/o/r\nheader",
        "ssh://git@github.com/~o/r",
        "git@github.com:",
        &long,
    ] {
        assert_eq!(found(url, None), "no path github.com", "{url}");
    }
    assert_eq!(found("https://gitlab.com/p", None), "no path gitlab.com");
    assert_eq!(found("https:///o/r", GITHUB), "no path o");
}

// REQ-FORGE-005, REQ-NFR-006: whatever a URL is, what is made of it is an address on one host and holds no user of it.
#[test]
fn any_url_gives_a_plain_address_or_none() {
    let words = [
        "https://",
        "ssh://",
        "git@",
        "github.com",
        "gitlab.x",
        ":",
        "/",
        "@",
        "[",
        "]",
        "o",
        "r",
        ".git",
        "..",
        "%",
        "\"",
        "\\",
        "\n",
        "22",
        "::",
        "?",
        "é",
        "user:pw@",
    ];
    let make = |rng: &mut Rng, size: usize| {
        let picked = (0..size).map(|_| *rng.pick(&words));
        picked.collect::<String>()
    };
    check(20_000, 9, make, |url: &String| {
        [None, GITHUB, GITLAB].into_iter().all(|setting| {
            let Ok(project) = Project::find(url, setting, &Servers::default()) else {
                return true;
            };
            let address = project.url(&project.about());
            let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-._:/%[]".contains(&byte);
            // A name before the host, as Git reads it, is not in the address. The path can have any word.
            let is_whole = address.strip_prefix(project.api().as_str());
            address.starts_with("https://")
                && address.bytes().all(is_plain)
                && !project.host().contains("pw")
                && is_whole.is_some_and(|rest| rest.starts_with('/'))
        })
    });
}

// REQ-FORGE-005, REQ-NFR-006, DECISIONS D100 point 4: `register.forge` says it for one host alone. The setting of the remote says
// it whatever else there is, and neither changes what is known.
#[test]
fn a_setting_without_a_host_holds_for_one_host() {
    let own = "https://git.example.com/o/r";
    let on_own = "gitlab git.example.com o/r https://git.example.com/api/v4";
    let several = "several git.example.com other.example.com";
    let of_all = Said::OfAll(Setting::Forge(Forge::GitLab));
    let of_remote = Said::OfRemote(Setting::Forge(Forge::GitLab));
    let hub = "github github.com o/r https://api.github.com";
    for (url, said, urls, expected) in [
        (own, of_all, &[own][..], on_own),
        // The remote itself counts, also when it is not among them.
        (own, of_all, &[], on_own),
        (own, of_all, &["git@other.example.com:o/r"], several),
        (own, of_all, &[own, "ssh://other.example.com/o/r"], several),
        // Where no project is, is a host all the same.
        (own, of_all, &[own, "https://other.example.com"], several),
        (
            own,
            of_all,
            &[own, "https://git.example.com:8443/o/r"],
            "several git.example.com git.example.com:8443",
        ),
        (
            own,
            of_all,
            &[own, "https://github.com:8443/o/r"],
            "several git.example.com github.com:8443",
        ),
        // The same host in other words, the public ones, and what has none.
        (
            own,
            of_all,
            &[
                "git@GIT.example.com.:x",
                "http://git.example.com:80/x",
                "ssh://git@git.example.com:2222/x",
                "https://github.com/o/r",
                "git@gitlab.com:o/r",
                "/srv/git/r.git",
                "../other.example.com:x",
                "file://other.example.com/r",
                "",
            ],
            on_own,
        ),
        (own, of_remote, &["git@other.example.com:o/r"], on_own),
        (own, Said::Nothing, &[own], "unknown git.example.com"),
        (own, Said::OfAll(Setting::None), &[own], "off"),
        (own, Said::OfRemote(Setting::None), &[own], "off"),
        (
            "https://github.com/o/r",
            of_all,
            &[own, "git@other.example.com:x"],
            hub,
        ),
        ("https://github.com/o/r", of_remote, &[own], hub),
        ("/srv/git/r.git", of_all, &[own], "no host"),
    ] {
        let servers = Servers::default();
        let urls = Vec::from_iter(urls.iter().map(|url| url.to_string()));
        let found = Project::of_remote(url, said, &servers, || Ok::<_, ()>(urls.clone()));
        assert_eq!(text_of(found.unwrap()), expected, "{url} {said:?} {urls:?}");
    }
    // When they cannot be read, nobody is asked. Where it does not matter they are not read.
    let unread = |url, said, servers: &Servers| {
        let found = Project::of_remote(url, said, servers, || Err("unread"));
        found.map(text_of)
    };
    let nowhere = Servers::default();
    assert_eq!(unread(own, of_all, &nowhere), Err("unread"));
    assert_eq!(unread(own, of_remote, &nowhere), Ok(on_own.to_string()));
    let public = unread("https://github.com/o/r", of_all, &nowhere);
    assert_eq!(public, Ok(hub.to_string()));
    let pipeline = Servers::new(Some("https://git.example.com"), None);
    let on_pipeline = "github git.example.com o/r https://git.example.com/api/v3";
    for said in [of_all, of_remote] {
        let found = unread(own, said, &pipeline);
        assert_eq!(found, Ok(on_pipeline.to_string()));
    }
}

// REQ-FORGE-005, REQ-NFR-006, DECISIONS D100 point 4: a token goes to a host only if that host is public, is the pipeline's, or
// a setting that holds names it.
#[test]
fn a_token_goes_only_to_a_host_that_somebody_named() {
    // Each address with its host, as a request names it. The port of an address of ssh is only known from a pipeline.
    const URLS: [(&str, &str); 15] = [
        ("https://github.com/o/r", "github.com"),
        ("git@gitlab.com:o/r", "gitlab.com"),
        ("https://a.example.com/o/r", "a.example.com"),
        ("ssh://git@A.example.com:22/o/r", "a.example.com"),
        ("https://a.example.com:8443/o/r", "a.example.com:8443"),
        ("git@b.example.com:o/r.git", "b.example.com"),
        ("http://b.example.com:80/o/r", "b.example.com"),
        ("https://github.com:8443/o/r", "github.com:8443"),
        ("https:///a.example.com/o/r", "a.example.com"),
        ("https:///github.com/o/r", "github.com"),
        ("https:////a.example.com/o/r", ""),
        ("git@github.com-work:o/r", "github.com-work"),
        ("https://[2001:DB8::1]/o/r", "[2001:db8::1]"),
        ("/srv/git/r.git", ""),
        ("file://c.example.com/o/r", ""),
    ];
    let setting = |rng: &mut Rng| {
        *rng.pick(&[
            Setting::None,
            Setting::Forge(Forge::GitHub),
            Setting::Forge(Forge::GitLab),
        ])
    };
    let make = |rng: &mut Rng, size: usize| {
        let remotes = Vec::from_iter((0..size).map(|_| *rng.pick(&URLS)));
        let said = match rng.below(4) {
            0 => Said::Nothing,
            1 => Said::OfRemote(setting(rng)),
            _ => Said::OfAll(setting(rng)),
        };
        const SERVERS: [&str; 6] = [
            "a.example.com",
            "a.example.com:8443",
            "b.example.com",
            "b.example.com:8443",
            "github.com:8443",
            "gitlab.com:8443",
        ];
        let mut server = || (rng.below(2) == 0).then(|| *rng.pick(&SERVERS));
        (remotes, said, server(), server())
    };
    let is_public = |host: &str| ["github.com", "gitlab.com"].contains(&host);
    check(20_000, 5, make, |(remotes, said, hub, lab)| {
        let hub_url = hub.map(|host| format!("https://{host}"));
        let servers = Servers::new(hub_url.as_deref(), *lab);
        // An address of ssh has no port of the web, so the host alone says which server of GitLab it is.
        let bare = |lab: &'static str| lab.strip_suffix(":8443").unwrap_or(lab);
        let is_lab = |url: &str, host: &str| {
            *lab == Some(host) || (!url.starts_with("http") && lab.map(bare) == Some(host))
        };
        let of_pipeline = |url, host| match (*hub == Some(host), is_lab(url, host)) {
            (true, false) => Some(Forge::GitHub),
            (false, true) => Some(Forge::GitLab),
            _ => None,
        };
        // It is asked at the port of that server, but for a public host.
        let at = |url, host| match *lab {
            Some(lab) if !is_public(host) && of_pipeline(url, host) == Some(Forge::GitLab) => lab,
            _ => host,
        };
        let urls = Vec::from_iter(remotes.iter().map(|(url, _)| url.to_string()));
        let remotes = Vec::from_iter(remotes.iter().map(|(url, host)| (*url, at(url, host))));
        let own = remotes.iter().map(|(_, host)| *host);
        let mut own = Vec::from_iter(own.filter(|host| !host.is_empty() && !is_public(host)));
        own.sort_unstable();
        own.dedup();
        remotes.iter().all(|(url, host)| {
            let found = Project::of_remote(url, *said, &servers, || Ok::<_, ()>(urls.clone()));
            let named = match said {
                Said::OfRemote(Setting::Forge(forge)) => Some(*forge),
                Said::OfAll(Setting::Forge(forge)) if own == [*host] => Some(*forge),
                _ => None,
            };
            let is_off = matches!(
                said,
                Said::OfAll(Setting::None) | Said::OfRemote(Setting::None)
            );
            let expected = match *host {
                _ if is_off => None,
                "" => None,
                "github.com" => Some(Forge::GitHub),
                "gitlab.com" => Some(Forge::GitLab),
                host => of_pipeline(url, host).or(named),
            };
            let found = found.unwrap().ok();
            // The invariant itself, whatever the rest of this test takes for right.
            if let Some(project) = &found {
                let host = project.host();
                let is_named = is_public(host) || [*hub, *lab].contains(&Some(host));
                assert!(is_named || named.is_some(), "{url} {host}");
            }
            let found = found.map(|project| (project.host().to_string(), project.forge()));
            found == expected.map(|forge| (host.to_string(), forge))
        })
    });
}

// REQ-FORGE-005
#[test]
fn the_setting_has_three_values() {
    assert_eq!(Setting::parse("github"), GITHUB);
    assert_eq!(Setting::parse("gitlab"), GITLAB);
    assert_eq!(Setting::parse("none"), Some(Setting::None));
    for other in ["", "GitHub", "gitlab ", "bitbucket"] {
        assert_eq!(Setting::parse(other), None);
    }
}

// REQ-LINEAGE-004, REQ-PRIV-001: only the project, commit IDs and numbers are in a question.
#[test]
fn the_questions_hold_ids_and_numbers() {
    let hub = Project::find("git@github.com:o/r.git", None, &Servers::default()).unwrap();
    let lab = Project::find("git@gitlab.com:g/s/p.git", None, &Servers::default()).unwrap();
    let a = "a".repeat(40);
    let of = |project: &Project| {
        [
            project.about(),
            project.requests_of(&id('a'), 1),
            project.request(7),
            project.commits_of(7, 3),
        ]
    };
    assert_eq!(
        of(&hub),
        [
            "repos/o/r".to_string(),
            format!("repos/o/r/commits/{a}/pulls?per_page=100&page=1"),
            "repos/o/r/pulls/7".to_string(),
            "repos/o/r/pulls/7/commits?per_page=100&page=3".to_string(),
        ]
    );
    let requests = "merge_requests?per_page=100&page=1";
    assert_eq!(
        of(&lab),
        [
            "projects/g%2Fs%2Fp".to_string(),
            format!("projects/g%2Fs%2Fp/repository/commits/{a}/{requests}"),
            "projects/g%2Fs%2Fp/merge_requests/7".to_string(),
            "projects/g%2Fs%2Fp/merge_requests/7/commits?per_page=100&page=3".to_string(),
        ]
    );
    assert_eq!(
        lab.url(&lab.request(7)),
        "https://gitlab.com/api/v4/projects/g%2Fs%2Fp/merge_requests/7"
    );
}

fn github(number: &str, (merged, at): (bool, &str), merge: &str) -> String {
    let head = "d".repeat(40);
    format!(
        r#"{{"number":{number},"title":"\u001b[2J a title","merged":{merged},"merged_at":{at},"commits":300,"merge_commit_sha":{merge},"head":{{"sha":"{head}"}}}}"#
    )
}

fn gitlab(number: &str, state: &str, merge: &str, squash: &str) -> String {
    let head = "d".repeat(40);
    format!(
        r#"{{"iid":{number},"id":99,"title":"x","state":{state},"merge_commit_sha":{merge},"squash_commit_sha":{squash},"sha":"{head}"}}"#
    )
}

fn quoted(digit: char) -> String {
    format!("\"{}\"", digit.to_string().repeat(40))
}

// REQ-LINEAGE-004
#[test]
fn a_list_of_requests_is_read() {
    let time = "\"2026-01-01T00:00:00Z\"";
    let one = |number, is_merged, merge, squash, commits| Request {
        number,
        is_merged,
        merge,
        squash,
        head: Some(id('d')),
        commits,
    };
    let of_hub = |text: String| read_request(text.as_bytes(), &id('b')).unwrap();
    let merged = of_hub(github("7", (true, time), &quoted('a')));
    assert_eq!(merged, one(7, true, Some(id('a')), None, Some(300)));
    let open = of_hub(github("9007199254740991", (false, "null"), "null"));
    let expected = one(9_007_199_254_740_991, false, None, None, Some(300));
    assert_eq!(open, expected);
    // Only the number is read from the list, whatever else is there or not.
    let list = br#"[{"number":7},{"number":9,"merged_at":true,"merge_commit_sha":3}]"#;
    assert_eq!(read_numbers(list), Ok(vec![7, 9]));
    assert_eq!(read_numbers(b"[]"), Ok(vec![]));

    let text = format!(
        "[{},{}]",
        gitlab("7", "\"merged\"", "null", &quoted('b')),
        gitlab("8", "\"opened\"", &quoted('a'), "null")
    );
    let read = read_requests(text.as_bytes(), &id('b')).unwrap();
    let last = one(8, false, Some(id('a')), None, None);
    assert_eq!(read, [one(7, true, None, Some(id('b')), None), last]);
    assert_eq!(read_requests(b"[]", &id('b')), Ok(vec![]));
}

// REQ-LINEAGE-004, ARCHITECTURE section 7.2: an answer is untrusted, and one odd thing in it spoils it.
#[test]
fn an_id_or_a_number_of_another_shape_is_refused() {
    let (time, sha) = ("\"2026-01-01T00:00:00Z\"", quoted('a'));
    let merged = (true, time);
    let odd_ids = [
        "\"HEAD\"".to_string(),
        "\"\"".to_string(),
        "7".to_string(),
        "\"--upload-pack=x\"".to_string(),
        format!("\"{}\"", "A".repeat(40)),
        format!("\"{}\"", "g".repeat(40)),
        format!("\"{}\"", "a".repeat(39)),
        // The length of the other object format.
        format!("\"{}\"", "a".repeat(64)),
    ];
    let odd_numbers = [
        "-7",
        "0",
        "1.5",
        "\"7\"",
        "null",
        "9007199254740992",
        "1e3000",
    ];
    let mut hub = vec![
        github("7", (true, "true"), &sha),
        // The two that say whether it is merged do not agree.
        github("7", (true, "null"), &sha),
        github("7", (false, time), &sha),
        "7".to_string(),
        "{}".to_string(),
        github("7", merged, &sha).replace("merged_at", "x"),
        github("7", merged, &sha).replace("\"merged\"", "\"x\""),
    ];
    for odd in ["-1", "1.5", "\"3\"", "null"] {
        hub.push(github("7", merged, &sha).replace("300", odd));
    }
    hub.extend(odd_numbers.map(|number| github(number, merged, &sha)));
    hub.extend(odd_ids.iter().map(|odd| github("7", merged, odd)));
    let mut lab = vec![gitlab("7", "null", &sha, "null"), "[]".to_string()];
    lab.extend(odd_numbers.map(|number| gitlab(number, "\"merged\"", &sha, "null")));
    for odd in &odd_ids {
        lab.push(gitlab("7", "\"merged\"", odd, "null"));
        lab.push(gitlab("7", "\"merged\"", "null", odd));
    }
    for item in hub {
        let read = read_request(item.as_bytes(), &id('b'));
        assert_eq!(read, Err(NotUnderstood), "{item}");
    }
    for number in odd_numbers {
        let text = format!(r#"[{{"number":1}},{{"number":{number}}}]"#);
        assert_eq!(read_numbers(text.as_bytes()), Err(NotUnderstood), "{text}");
    }
    for item in lab {
        let read = read_requests(format!("[{item}]").as_bytes(), &id('b'));
        assert_eq!(read, Err(NotUnderstood), "{item}");
    }
    for text in [
        "",
        "{}",
        "[]",
        "null",
        "<html>",
        r#"{"message":"404 Not Found"}"#,
        r#"[{"id":1}]"#,
        r#"{"id":"1"}"#,
        r#"{"id":null}"#,
        r#"{"id":0}"#,
        r#"{"id":1"#,
    ] {
        assert_eq!(read_project(text.as_bytes()), Err(NotUnderstood), "{text}");
    }
    assert_eq!(read_project(br#"{"name":"r","id":4711}"#), Ok(()));
    for forge in [Forge::GitHub, Forge::GitLab] {
        for text in ["", "{}", "null", "<html>", "[", "{\"message\":\"no\"}"] {
            assert_eq!(read_numbers(text.as_bytes()), Err(NotUnderstood), "{text}");
            let read = read_request(text.as_bytes(), &id('b'));
            assert_eq!(read, Err(NotUnderstood), "{text}");
            let read = read_requests(text.as_bytes(), &id('b'));
            assert_eq!(read, Err(NotUnderstood), "{text}");
            let read = read_commits(forge, text.as_bytes(), &id('b'));
            assert_eq!(read, Err(NotUnderstood), "{text}");
        }
        for odd in &odd_ids {
            let text = format!(r#"[{{"id":{odd},"sha":{odd}}}]"#);
            let read = read_commits(forge, text.as_bytes(), &id('b'));
            assert_eq!(read, Err(NotUnderstood), "{text}");
        }
    }
}

// REQ-LINEAGE-004
#[test]
fn the_commits_of_a_request_are_read() {
    let text = format!(r#"[{{"sha":{},"id":"x"}}]"#, quoted('a'));
    let read = read_commits(Forge::GitHub, text.as_bytes(), &id('b'));
    assert_eq!(read, Ok(vec![id('a')]));
    let text = format!(r#"[{{"id":{0},"title":"x"}},{{"id":{0}}}]"#, quoted('a'));
    let read = read_commits(Forge::GitLab, text.as_bytes(), &id('b'));
    assert_eq!(read, Ok(vec![id('a'), id('a')]));
}

// REQ-LINEAGE-004: every request that names a commit as its own, each once.
#[test]
fn the_request_that_a_commit_merged_is_found() {
    let one = |number, is_merged, merge: Option<char>, squash: Option<char>| Request {
        number,
        is_merged,
        merge: merge.map(id),
        squash: squash.map(id),
        head: None,
        commits: None,
    };
    let requests = [
        one(9, true, Some('a'), None),
        one(1, false, Some('a'), None),
        one(2, true, Some('b'), None),
        one(5, true, Some('b'), Some('a')),
        one(6, true, None, None),
        one(9, true, Some('a'), None),
    ];
    let of = |digit| {
        let its = question::merged_by(&requests, &id(digit));
        Vec::from_iter(its.iter().map(|one| one.number))
    };
    assert_eq!(of('a'), [5, 9]);
    assert_eq!(of('b'), [2, 5]);
    assert_eq!(of('c'), []);
}

// REQ-LINEAGE-004, DECISIONS D53 point 11: only the last commit of a rebase has a known origin.
#[test]
fn a_rebase_gives_the_last_commit_only() {
    let request = |merge: char, squash: Option<char>| Request {
        number: 7,
        is_merged: true,
        merge: Some(id(merge)),
        squash: squash.map(id),
        head: Some(id('d')),
        commits: None,
    };
    let merged = request('a', None);
    let three = ['1', '2', 'd'].map(id);
    for forge in [Forge::GitHub, Forge::GitLab] {
        // A merge commit, the first commit of a history, a request of one commit.
        assert_eq!(part(forge, &merged, &id('a'), 2, &three), Part::Every);
        assert_eq!(part(forge, &merged, &id('a'), 0, &three), Part::Every);
        assert_eq!(part(forge, &merged, &id('a'), 1, &three[2..]), Part::Every);
        // One of the request's own: in its list, or its last one where the list is cut.
        for parents in [0, 1, 2] {
            let of = |digit| part(forge, &merged, &id(digit), parents, &three[..2]);
            assert_eq!([of('1'), of('2'), of('d')], [Part::Itself; 3]);
        }
    }
    let of_hub = part(Forge::GitHub, &merged, &id('a'), 1, &three);
    assert_eq!(of_hub, Part::AskParent);
    let of_lab = part(Forge::GitLab, &merged, &id('a'), 1, &three);
    assert_eq!(of_lab, Part::Last);
    let squashed = request('b', Some('a'));
    let of_squash = part(Forge::GitLab, &squashed, &id('a'), 1, &three);
    assert_eq!(of_squash, Part::Every);
    // GitHub says how many there are, also when it lists fewer.
    let cut = Request {
        commits: Some(300),
        ..merged
    };
    assert_eq!(cut.commit_count(&three), 300);
    let of_cut = part(Forge::GitHub, &cut, &id('a'), 1, &three[2..]);
    assert_eq!(of_cut, Part::AskParent);
}

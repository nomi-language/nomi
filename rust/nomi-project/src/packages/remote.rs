//! A repository on another machine: its tags, and its archive at one.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use nomi_text::quote::quote;

use super::archive::Archive;
use super::Session;
use crate::disk::Temporary;
use crate::version::{is_commit, is_version};

/// Why a repository did not answer.
pub(crate) struct Failure {
    pub text: String,
    pub kind: Kind,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    /// The command may not ask for it.
    Offline,
    /// The host says that it is not there, or git does. What was taken for a
    /// repository may be a directory in one.
    Missing,
    Other,
}

impl From<String> for Failure {
    fn from(text: String) -> Failure {
        let kind = Kind::Other;
        Failure { text, kind }
    }
}

/// What a command that may not fetch says of what the cache lacks.
pub(crate) fn offline(what: &str, is_part: bool) -> Failure {
    let text = match is_part {
        true => format!("the package cache holds {what} incomplete, and --offline forbids fetching it again; run the command without --offline to fetch it again"),
        false => format!("{what} is not in the package cache, and --offline forbids fetching it"),
    };
    let kind = Kind::Offline;
    Failure { text, kind }
}

/// A host whose repositories are read without git.
struct Known {
    base: String,
    form: Form,
    /// How many names a repository's path has, or None when that varies.
    depth: Option<usize>,
}

/// How a host writes the address of an archive.
#[derive(Clone, Copy)]
enum Form {
    GitHub,
    GitLab,
    Codeberg,
    Bitbucket,
    SourceHut,
}

const KNOWN: [(&str, Form, Option<usize>); 5] = [
    ("github.com", Form::GitHub, Some(2)),
    ("gitlab.com", Form::GitLab, None),
    ("codeberg.org", Form::Codeberg, Some(2)),
    ("bitbucket.org", Form::Bitbucket, Some(2)),
    ("git.sr.ht", Form::SourceHut, Some(2)),
];

impl Known {
    /// The host of `repo`, when it is a known one.
    fn of(repo: &str, session: &Session) -> Option<Known> {
        let host = host_of(repo);
        if let Some((_, base)) = session.served.iter().find(|x| x.0 == host) {
            return Some(Known {
                base: base.strip_suffix('/').unwrap_or(base).to_string(),
                form: Form::GitHub,
                depth: None,
            });
        }
        let (_, form, depth) = KNOWN.into_iter().find(|x| x.0 == host)?;
        let base = format!("https://{host}");
        Some(Known { base, form, depth })
    }

    fn archive(&self, path: &str, version: &str) -> String {
        let base = &self.base;
        match self.form {
            Form::GitHub if !is_commit(version) => {
                format!("{base}/{path}/archive/refs/tags/{version}.tar.gz")
            }
            Form::GitHub | Form::Codeberg | Form::SourceHut => {
                format!("{base}/{path}/archive/{version}.tar.gz")
            }
            Form::GitLab => {
                let name = path.rsplit('/').next().unwrap_or_default();
                format!("{base}/{path}/-/archive/{version}/{name}-{version}.tar.gz")
            }
            Form::Bitbucket => format!("{base}/{path}/get/{version}.tar.gz"),
        }
    }

    /// Where the host lists the repository's tags to git.
    fn tags(&self, path: &str) -> String {
        let end = match self.form {
            Form::SourceHut => "",
            _ => ".git",
        };
        let base = &self.base;
        format!("{base}/{path}{end}/info/refs?service=git-upload-pack")
    }
}

fn host_of(repo: &str) -> &str {
    repo.split_once('/').map_or(repo, |x| x.0)
}

fn path_of(repo: &str) -> &str {
    repo.split_once('/').map_or("", |x| x.1)
}

/// How many names after its host a repository's path has on the host of
/// `repo`, when it is a number that is the same for all.
pub(crate) fn depth(repo: &str, session: &Session) -> Option<usize> {
    Known::of(repo, session)?.depth
}

/// The program that `git` names on the command path.
pub(crate) fn find_git() -> Option<PathBuf> {
    let name = if cfg!(windows) { "git.exe" } else { "git" };
    let path = std::env::var_os("PATH")?;
    let mut all = std::env::split_paths(&path).map(|x| x.join(name));
    all.find(|x| is_program(x))
}

#[cfg(unix)]
fn is_program(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let found = std::fs::metadata(path);
    found.is_ok_and(|x| x.is_file() && x.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_program(path: &Path) -> bool {
    path.is_file()
}

/// A request that a server did not answer with what was asked for.
enum Refusal {
    /// The repository is private, or is not there. git may read it with the
    /// user's credentials.
    Refused(String),
    Failed(String),
}

fn get(url: &str, session: &Session) -> Result<Vec<u8>, Refusal> {
    let answer = session.host.get(url);
    let answer = answer.map_err(|why| Refusal::Failed(format!("reading {url}: {why}")))?;
    match answer.code {
        200 => Ok(answer.body),
        401 | 403 | 404 | 410 => Err(Refusal::Refused(answer.status)),
        _ => Err(Refusal::Failed(format!("reading {url}: {}", answer.status))),
    }
}

/// How git reaches a repository.
#[derive(Clone, Copy, PartialEq)]
enum Route {
    Https,
    /// For a private repository, whose readers often have a key alone.
    Ssh,
}

/// A run of git that failed.
struct GitFailure {
    text: String,
    /// What it said.
    detail: String,
    code: Option<i32>,
}

impl GitFailure {
    /// Whether it had no credentials to send, or had them refused. git says so
    /// in its message alone.
    fn wants_credentials(&self) -> bool {
        const SAID: [&str; 3] = [
            "fatal: could not read Username for '",
            "fatal: could not read Password for '",
            "fatal: Authentication failed for '",
        ];
        self.code == Some(128) && SAID.iter().any(|x| self.detail.contains(x))
    }

    /// Whether the server does not give out a commit by its digits.
    fn refuses_commit(&self) -> bool {
        const SAID: [&str; 4] = [
            "not our ref",
            "unadvertised object",
            "couldn't find remote ref",
            "no such remote ref",
        ];
        SAID.iter().any(|x| self.detail.contains(x))
    }
}

/// Why git read nothing: over HTTPS, and over SSH when that was tried too.
struct Unread {
    repo: String,
    first: GitFailure,
    second: Option<GitFailure>,
}

impl Unread {
    fn refuses_commit(&self) -> bool {
        let last = self.second.as_ref();
        self.first.refuses_commit() || last.is_some_and(GitFailure::refuses_commit)
    }

    fn text(&self) -> String {
        let Some(second) = &self.second else {
            return self.first.text.clone();
        };
        let [first, second] = [&self.first, second].map(|x| x.text.replace('\n', "\n\t    "));
        format!("git could not read repository {} over HTTPS or over SSH:\n\t{first}\n\t{second}\ngit reads a private repository over SSH with a key the host accepts, or over HTTPS with a credential helper (`git help credentials`)", self.repo)
    }
}

/// The tags of a repository, each with the commit that it names.
pub(crate) type Tags = BTreeMap<String, String>;

/// The repositories that a command reads.
pub(crate) struct Remote<'a> {
    session: &'a Session<'a>,
    tags: HashMap<String, Tags>,
    /// The repositories that git read, and how.
    read: HashMap<String, Route>,
    /// The hosts that have a repository which git read over SSH, so that the
    /// others are not tried over HTTPS first.
    over_ssh: Vec<String>,
    ssh: Option<String>,
}

impl<'a> Remote<'a> {
    pub fn new(session: &'a Session<'a>) -> Remote<'a> {
        Remote {
            session,
            tags: HashMap::new(),
            read: HashMap::new(),
            over_ssh: Vec::new(),
            ssh: None,
        }
    }

    /// The tags of `repo` that are versions.
    pub fn tags(&mut self, repo: &str) -> Result<&Tags, Failure> {
        if !self.tags.contains_key(repo) {
            let refs = self.refs(repo)?;
            self.tags.insert(repo.to_string(), commits(refs));
        }
        Ok(&self.tags[repo])
    }

    fn refs(&mut self, repo: &str) -> Result<Vec<Ref>, Failure> {
        if self.session.is_offline {
            return Err(offline(&format!("repository {repo}"), false));
        }
        if let Some(known) = Known::of(repo, self.session) {
            let url = known.tags(path_of(repo));
            match get(&url, self.session) {
                Ok(data) => {
                    let data = &data[..data.len().min(MOST_TAGS)];
                    let read = advertised(data);
                    return read.map_err(|why| format!("reading {url}: {why}").into());
                }
                Err(Refusal::Failed(why)) => return Err(why.into()),
                Err(Refusal::Refused(status)) => self.need_git(repo, Some(&status))?,
            }
        }
        self.need_git(repo, None)?;
        let args = |url: &str| ["ls-remote", "--tags", url].map(String::from).to_vec();
        let out = self.git_read(repo, None, &args).map_err(|why| Failure {
            text: why.text(),
            kind: Kind::Missing,
        })?;
        let text = String::from_utf8_lossy(&out);
        let refs = text.lines().filter_map(|x| x.trim().split_once('\t'));
        let refs = refs.map(|(object, name)| Ref {
            name: name.to_string(),
            object: object.to_string(),
        });
        Ok(refs.collect())
    }

    /// Fails when there is no git to read `repo` with. `refused` is what its
    /// known host said of it.
    fn need_git(&self, repo: &str, refused: Option<&str>) -> Result<(), Failure> {
        if self.session.git.is_some() {
            return Ok(());
        }
        let host = host_of(repo);
        let (kind, why) = match refused {
            Some(status) => (Kind::Missing, format!("was refused by {host} ({status}), as a private repository is, which nomi reads through git")),
            None => (Kind::Other, format!("is on {host}, a host nomi reads only through git")),
        };
        let text = format!("repository {repo} {why}, and git is not on PATH");
        Err(Failure { text, kind })
    }

    /// The archive of `repo` at `version`, a tag or a commit.
    pub fn archive(&mut self, repo: &str, version: &str) -> Result<Archive, Failure> {
        let known = Known::of(repo, self.session);
        if let Some(known) = known.filter(|_| !self.read.contains_key(repo)) {
            let url = known.archive(path_of(repo), version);
            match get(&url, self.session) {
                Ok(data) => {
                    let is_gzip = true;
                    return Ok(Archive { data, is_gzip });
                }
                Err(Refusal::Failed(why)) => return Err(why.into()),
                Err(Refusal::Refused(status)) => self.need_git(repo, Some(&status))?,
            }
        }
        self.need_git(repo, None)?;
        let data = self.git_archive(repo, version)?;
        let is_gzip = false;
        Ok(Archive { data, is_gzip })
    }

    fn git_archive(&mut self, repo: &str, version: &str) -> Result<Vec<u8>, Failure> {
        let made = Temporary::new(&std::env::temp_dir(), "nomi-git");
        let made = made.map_err(|why| Failure::from(format!("a directory for git: {why}")))?;
        let dir = Some(made.path());
        let failed = |why: GitFailure| Failure::from(why.text);
        self.git(dir, None, &["init", "-q"]).map_err(failed)?;
        let want = match is_commit(version) {
            true => version.to_string(),
            false => format!("refs/tags/{version}"),
        };
        let args = |url: &str| {
            let args = ["fetch", "-q", "--depth", "1", url, &want];
            args.map(String::from).to_vec()
        };
        self.git_read(repo, dir, &args).map_err(|why| {
            let text = why.text();
            Failure::from(match is_commit(version) && why.refuses_commit() {
                true => format!("the server of {repo} does not serve commit {version}: the commit is not in the repository, or the server serves a commit by its id only when a branch or tag names it, so it needs git's protocol version 2 or uploadpack.allowReachableSHA1InWant; push a branch or tag that reaches the commit, or take a tag instead ({text})"),
                false => text,
            })
        })?;
        let prefix = format!("--prefix={version}/");
        let args = ["archive", "--format=tar", &prefix, "FETCH_HEAD"];
        self.git(dir, None, &args).map_err(failed)
    }

    /// Runs git with what `args` makes of the repository's address. One that
    /// wants credentials over HTTPS is tried over SSH.
    fn git_read(
        &mut self,
        repo: &str,
        dir: Option<&Path>,
        args: &dyn Fn(&str) -> Vec<String>,
    ) -> Result<Vec<u8>, Unread> {
        let known = self.read.get(repo).copied();
        let is_ssh = self.over_ssh.iter().any(|x| x == host_of(repo));
        let route = known.unwrap_or(if is_ssh { Route::Ssh } else { Route::Https });
        let mut run = |route| {
            let (url, ssh) = match route {
                Route::Ssh => (format!("ssh://git@{repo}"), Some(self.ssh_command())),
                Route::Https => match Known::of(repo, self.session) {
                    Some(x) => (format!("{}/{}", x.base, path_of(repo)), None),
                    None => (format!("https://{repo}"), None),
                },
            };
            let args = args(&url);
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            self.git(dir, ssh.as_deref(), &args)
        };
        let unread = |first, second| Unread {
            repo: repo.to_string(),
            first,
            second,
        };
        let (out, route) = match run(route) {
            Ok(out) => (out, route),
            Err(why) => {
                let is_first = known.is_none() && route == Route::Https;
                if !is_first || !why.wants_credentials() {
                    return Err(unread(why, None));
                }
                match run(Route::Ssh) {
                    Ok(out) => (out, Route::Ssh),
                    Err(second) => return Err(unread(why, Some(second))),
                }
            }
        };
        if route == Route::Ssh && !is_ssh {
            self.over_ssh.push(host_of(repo).to_string());
        }
        self.read.insert(repo.to_string(), route);
        Ok(out)
    }

    /// The command that git runs SSH with: the user's own, that asks for
    /// nothing, since no one may be there to answer.
    fn ssh_command(&mut self) -> String {
        if let Some(command) = &self.ssh {
            return command.clone();
        }
        let set = |name| std::env::var(name).ok().filter(|x| !x.is_empty());
        let configured = || {
            let out = self.git(None, None, &["config", "--get", "core.sshCommand"]);
            let out = String::from_utf8_lossy(&out.ok()?).trim().to_string();
            Some(out).filter(|x| !x.is_empty())
        };
        let quoted = |x: String| format!("'{}'", x.replace('\'', r"'\''"));
        let command = set("GIT_SSH_COMMAND")
            .or_else(configured)
            .or_else(|| set("GIT_SSH").map(quoted))
            .unwrap_or_else(|| "ssh".to_string());
        let command = format!("{command} -o BatchMode=yes");
        self.ssh.insert(command).clone()
    }

    /// Runs git in `dir`, and answers what it prints. It asks the terminal for
    /// nothing, and speaks the English that a [`GitFailure`] is read by.
    fn git(
        &self,
        dir: Option<&Path>,
        ssh: Option<&str>,
        args: &[&str],
    ) -> Result<Vec<u8>, GitFailure> {
        let failed = |detail: String, code| GitFailure {
            text: format!("git {}: {detail}", args.join(" ")),
            detail,
            code,
        };
        let program = self.session.git.as_deref().unwrap_or(Path::new("git"));
        let mut command = Command::new(program);
        command.args(args).stdin(Stdio::null());
        command.envs([("GIT_TERMINAL_PROMPT", "0"), ("LC_ALL", "C")]);
        command.current_dir(dir.unwrap_or(&self.session.here));
        if let Some(ssh) = ssh {
            command.env("GIT_SSH_COMMAND", ssh);
        }
        let out = command.output();
        let out = out.map_err(|why| failed(why.to_string(), None))?;
        if out.status.success() {
            return Ok(out.stdout);
        }
        let said = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let code = out.status.code();
        let detail = match (said.is_empty(), code) {
            (false, _) => said,
            (true, Some(code)) => format!("exit status {code}"),
            (true, None) => out.status.to_string(),
        };
        Err(failed(detail, code))
    }
}

/// The most octets of a listing of tags that are read.
const MOST_TAGS: usize = 64 << 20;

/// What a repository calls one of its objects.
struct Ref {
    name: String,
    object: String,
}

/// The refs that a server lists to git: lines that each start with their
/// length in four digits of base 16, which counts the digits too. `0000` ends a
/// part of the list.
fn advertised(mut data: &[u8]) -> Result<Vec<Ref>, String> {
    let cut = || "the tag advertisement ends inside a line".to_string();
    let mut out = Vec::new();
    while !data.is_empty() {
        let digits = data.get(..4).ok_or_else(cut)?;
        let is_number = digits.iter().all(u8::is_ascii_hexdigit);
        let length = std::str::from_utf8(digits).ok().filter(|_| is_number);
        let length = length.and_then(|x| usize::from_str_radix(x, 16).ok());
        let length = length.ok_or_else(|| {
            let digits = quote(digits);
            format!("the tag advertisement has a line length {digits}")
        })?;
        if length == 0 {
            data = &data[4..];
            continue;
        }
        let line = data.get(4..length).ok_or_else(cut)?;
        data = &data[length..];
        let line = line.strip_suffix(b"\n").unwrap_or(line);
        if line.starts_with(b"#") {
            continue;
        }
        // The first line has what the server can do after a zero.
        let line = line.split(|x| *x == 0).next().unwrap_or_default();
        let text = String::from_utf8_lossy(line);
        let Some((object, name)) = text.split_once(' ') else {
            let line = quote(line);
            return Err(format!("the tag advertisement has a line {line}"));
        };
        out.push(Ref {
            name: name.to_string(),
            object: object.to_string(),
        });
    }
    Ok(out)
}

/// The commit of each tag that is a version. A tag with a message is an object
/// of its own, and `<tag>^{}` names its commit.
fn commits(refs: Vec<Ref>) -> Tags {
    let (mut out, mut peeled) = (Tags::new(), Tags::new());
    for Ref { name, object } in refs {
        let Some(tag) = name.strip_prefix("refs/tags/") else {
            continue;
        };
        match tag.strip_suffix("^{}") {
            Some(tag) => _ = peeled.insert(tag.to_string(), object),
            None if is_version(tag) => _ = out.insert(tag.to_string(), object),
            None => {}
        }
    }
    peeled.retain(|tag, _| out.contains_key(tag));
    out.extend(peeled);
    out
}

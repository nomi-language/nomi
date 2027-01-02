//! A run of `scripts/install.sh`, which sees nothing of this machine: its home
//! and every directory that a user's files go in are the test's own, and PATH
//! has only what the script needs and what the test puts there. The script
//! removes files that it finds on PATH, when it is told to.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::ops::Deref;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

use crate::host::Host;
use crate::{read, root};

/// A directory of a test's own, which is removed after it.
pub struct Dir(PathBuf);

impl Dir {
    pub fn new() -> Dir {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let of_run = format!("release-{}-{count}", std::process::id());
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(of_run);
        fs::create_dir_all(&dir).unwrap();
        Dir(dir.canonicalize().unwrap())
    }
}

impl Deref for Dir {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The platform of this machine as an archive has it.
pub fn platform() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "darwin_arm64",
        ("macos", _) => "darwin_amd64",
        (_, "aarch64") => "linux_arm64",
        _ => "linux_amd64",
    }
}

/// A `nomi` that prints `line`, whatever it is asked.
pub fn says(line: &str) -> String {
    format!("#!/bin/sh\ncat <<'EOF'\n{line}\nEOF\n")
}

/// A machine: a home, and what is on PATH.
pub struct Machine {
    pub home: Dir,
    tools: Dir,
    shell: &'static str,
}

pub struct Ran {
    pub status: i32,
    pub out: String,
    pub err: String,
}

impl Ran {
    /// Holds that the script ended with `status`.
    pub fn ends(self, status: i32) -> Ran {
        let Ran { out, err, .. } = &self;
        assert_eq!(self.status, status, "{out}{err}");
        self
    }

    pub fn prints(&self, said: &str) {
        assert!(self.out.contains(said), "{said:?} is not in:\n{}", self.out);
    }

    pub fn prints_no(&self, said: &str) {
        assert!(!self.out.contains(said), "{said:?} is in:\n{}", self.out);
    }

    pub fn refuses(&self, said: &str) {
        assert!(self.err.contains(said), "{said:?} is not in:\n{}", self.err);
    }
}

/// Runs `check` on a machine of each shell that the script has to hold to.
pub fn each_shell(check: fn(&Machine)) {
    let dash = ["/bin/dash", "/usr/bin/dash", "/usr/local/bin/dash"];
    let dash = dash.into_iter().find(|x| Path::new(x).exists());
    for shell in ["/bin/sh"].into_iter().chain(dash) {
        println!("under {shell}");
        check(&Machine::new(shell));
    }
}

/// What the script runs, but for what sums a file.
const TOOLS: [&str; 17] = [
    "awk", "basename", "cat", "chmod", "curl", "dirname", "grep", "gzip", "mkdir", "mktemp", "mv",
    "readlink", "rm", "sed", "sysctl", "tar", "uname",
];

impl Machine {
    pub fn new(shell: &'static str) -> Machine {
        let machine = Machine {
            home: Dir::new(),
            tools: Dir::new(),
            shell,
        };
        for name in TOOLS.into_iter().chain(["sha256sum", "shasum"]) {
            let path = std::env::var_os("PATH").unwrap();
            let found = std::env::split_paths(&path).map(|x| x.join(name));
            if let Some(found) = found.into_iter().find(|x| x.is_file()) {
                symlink(found, machine.tools.join(name)).unwrap();
            }
        }
        machine
    }

    /// Another machine, with the shell of this one.
    pub fn another(&self) -> Machine {
        Machine::new(self.shell)
    }

    /// Takes away what sums a file.
    pub fn sums_nothing(&self) {
        for name in ["sha256sum", "shasum"] {
            let _ = fs::remove_file(self.tools.join(name));
        }
    }

    /// Where the script puts what it installs.
    pub fn bin(&self) -> PathBuf {
        self.home.join(".nomi/bin")
    }

    /// Writes an executable called nomi into the directory `name` of the home.
    pub fn has(&self, name: &str, text: &str) -> PathBuf {
        let file = self.home.join(name).join("nomi");
        self.write(&file, text);
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        file
    }

    /// Links `to` as nomi in the directory `name` of the home.
    pub fn links(&self, name: &str, to: &Path) -> PathBuf {
        let link = self.home.join(name).join("nomi");
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        symlink(to, &link).unwrap();
        link
    }

    pub fn write(&self, file: &Path, text: &str) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    /// The script, installing from `host`, with the directories of `first` before
    /// the tools on PATH.
    pub fn command(&self, host: &Host, first: &[&Path], env: &[(&str, &str)]) -> Command {
        let mut command = Command::new(self.shell);
        let path = first.iter().copied().chain([&*self.tools]);
        command
            .arg(root().join("scripts/install.sh"))
            .env_clear()
            .envs(self.own())
            // A shell that the script knows no profile of.
            .env("SHELL", "/bin/sh")
            .env("PATH", std::env::join_paths(path).unwrap())
            .env("NOMI_INSTALL_BASE_URL", &host.url)
            .envs(env.iter().copied());
        command
    }

    /// The variables that name where a user's files are.
    pub fn own(&self) -> [(&'static str, PathBuf); 4] {
        [
            ("HOME", self.home.to_path_buf()),
            ("XDG_CONFIG_HOME", self.home.join(".config")),
            ("XDG_DATA_HOME", self.home.join(".local/share")),
            ("XDG_CACHE_HOME", self.home.join(".cache")),
        ]
    }

    pub fn install(&self, host: &Host, first: &[&Path], env: &[(&str, &str)]) -> Ran {
        ran(&mut self.command(host, first, env))
    }

    /// Has the shell read the script from a pipe, as `curl ... | sh` does.
    pub fn install_piped(&self, host: &Host, first: &[&Path], env: &[(&str, &str)]) -> Ran {
        let named = self.command(host, first, env);
        let mut piped = Command::new(named.get_program());
        let script = File::open(root().join("scripts/install.sh")).unwrap();
        piped.stdin(Stdio::from(script)).env_clear();
        piped.envs(named.get_envs().filter_map(|(name, is)| Some((name, is?))));
        ran(&mut piped)
    }

    /// Every file of the home but those of `dir`, with what is in it.
    pub fn files_but(&self, dir: &Path) -> BTreeMap<String, String> {
        let (mut files, mut dirs) = (BTreeMap::new(), vec![self.home.to_path_buf()]);
        while let Some(at) = dirs.pop() {
            for entry in fs::read_dir(at).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() && path != dir {
                    dirs.push(path);
                } else if path.is_file() {
                    let name = path.strip_prefix(&*self.home).unwrap();
                    files.insert(name.to_str().unwrap().to_string(), read(&path));
                }
            }
        }
        files
    }
}

pub fn ran(command: &mut Command) -> Ran {
    let ran = command.output().unwrap();
    let [out, err] = [ran.stdout, ran.stderr].map(|x| String::from_utf8(x).unwrap());
    let status = ran.status.code().unwrap();
    Ran { status, out, err }
}

/// The names of what is in a directory, which are none when there is no such.
pub fn names(dir: &Path) -> Vec<String> {
    let all = fs::read_dir(dir).into_iter().flatten();
    let name = |x: std::io::Result<fs::DirEntry>| x.unwrap().file_name();
    let mut all: Vec<_> = all.map(|x| name(x).into_string().unwrap()).collect();
    all.sort();
    all
}

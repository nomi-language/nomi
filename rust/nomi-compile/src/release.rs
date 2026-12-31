//! The releases of Nomi: which one is the latest, and the files of an archive
//! of one. `nomi upgrade` and a build that lacks its engine read them here
//! alone, over [`nomi_host::get`], which is what every request of the command
//! goes through.
//!
//! What a release has, which scripts/release.sh writes:
//!
//! ```text
//! <root>/latest                                    leads to <root>/tag/<version>
//! <root>/download/<version>/
//!   nomi_<version>_checksums.txt                   the SHA-256 of each archive
//!   nomi_<version>_<os>_<arch>.tar.gz              nomi, and the engines beside it
//!   nomi_<version>_<os>_<arch>_engines.tar.gz      the engines of that target
//!   nomi_<version>_wasip1_wasm_engines.tar.gz      the WebAssembly modules
//! ```
//!
//! An archive has its files outside any directory. It is read only once it is
//! held to its sum.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use nomi_cache::hex;
use nomi_cache::version::is_release;
use nomi_project::packages::Archive;
use nomi_text::quote::quote;

/// The variable that names another root, which only a test needs.
const VARIABLE: &str = "NOMI_RELEASE_BASE_URL";

const ROOT: &str = "https://github.com/nomi-language/nomi/releases";

/// How long a server may take over a whole archive.
pub const ANSWERS: Duration = Duration::from_secs(10 * 60);

static OFFLINE: AtomicBool = AtomicBool::new(false);

/// Has the process ask for nothing of a release, as `--offline` says.
pub fn forbid() {
    OFFLINE.store(true, Ordering::Relaxed);
}

pub(crate) fn is_forbidden() -> bool {
    OFFLINE.load(Ordering::Relaxed)
}

/// A file of an archive: its name and its octets.
pub type File = (String, Vec<u8>);

/// Where the releases are.
pub struct Releases {
    root: String,
}

impl Releases {
    pub fn of_environment() -> Releases {
        let named = std::env::var(VARIABLE).ok().filter(|x| !x.is_empty());
        Releases::at(named.as_deref().unwrap_or(ROOT))
    }

    pub fn at(root: &str) -> Releases {
        let root = root.trim_end_matches('/').to_string();
        Releases { root }
    }

    /// The version of the latest release, which is where the host leads.
    pub fn latest(&self) -> Result<String, String> {
        let url = format!("{}/latest", self.root);
        let page = nomi_host::get(&url, ANSWERS).map_err(|why| format!("{url}: {why}"))?;
        let version = page.url.split_once("/tag/").map(|x| x.1);
        let version = version.filter(|x| is_release(x));
        version.map(str::to_string).ok_or_else(|| {
            let to = quote(page.url.as_bytes());
            format!("{url} names no release (HTTP {}, at {to})", page.status)
        })
    }

    /// The address of the archive of `version` for `target`, `linux/amd64`.
    /// The one with `nomi` has the `part` "", and that of the engines alone
    /// "_engines".
    pub(crate) fn archive(&self, version: &str, target: &str, part: &str) -> String {
        let target = target.replace('/', "_");
        self.file(version, &format!("{target}{part}.tar.gz"))
    }

    fn file(&self, version: &str, end: &str) -> String {
        let root = &self.root;
        format!("{root}/download/{version}/nomi_{version}_{end}")
    }

    /// The files of an [`archive`](Releases::archive).
    pub fn files(&self, version: &str, target: &str, part: &str) -> Result<Vec<File>, String> {
        let url = self.archive(version, target, part);
        let sums = self.file(version, "checksums.txt");
        let name = url.rsplit('/').next().unwrap_or_default();
        let want = sum_of(&got(&sums)?, name).ok_or_else(|| {
            format!("the {version} release's checksum file {sums} lists no {name}")
        })?;
        let data = got(&url)?;
        let is = hex(&nomi_crypto::sha256(&data));
        if is != want {
            return Err(format!("{url} does not match the release's checksum file {sums}: the file says sha256 {want}, the download is {is}. Nothing was installed"));
        }
        let is_gzip = true;
        let files = Archive { data, is_gzip }.top_files();
        files.map_err(|why| format!("reading {url}: {why}"))
    }
}

fn got(url: &str) -> Result<Vec<u8>, String> {
    let page = nomi_host::get(url, ANSWERS).map_err(|why| format!("{url}: {why}"))?;
    match page.code {
        200 => Ok(page.body),
        _ => Err(format!("{url}: HTTP {}", page.status)),
    }
}

/// The sum of the file `name` in what `shasum` wrote, whose lines are a sum and
/// a name that may start with `*` and `./`.
fn sum_of(sums: &[u8], name: &str) -> Option<String> {
    let text = String::from_utf8_lossy(sums);
    let mut lines = text.lines().filter_map(|line| {
        let mut words = line.split_whitespace();
        let (sum, file) = (words.next()?, words.next()?);
        let file = file.strip_prefix('*').unwrap_or(file);
        let file = file.strip_prefix("./").unwrap_or(file);
        let is_it = file == name && sum.len() == 64 && words.next().is_none();
        is_it.then(|| sum.to_ascii_lowercase())
    });
    lines.next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sum_is_found_by_the_name_of_its_file() {
        let sums = [&"a".repeat(64), &"B".repeat(64), &"c".repeat(64), "dd"];
        let names = ["./one.tar.gz", "*two.tar.gz", "three.tar.gz more", "four"];
        let lines = sums.iter().zip(names).map(|(x, y)| format!("{x}  {y}\n"));
        let text: String = lines.collect();
        let of = |name| sum_of(text.as_bytes(), name);
        assert_eq!(of("one.tar.gz"), Some("a".repeat(64)));
        assert_eq!(of("two.tar.gz"), Some("b".repeat(64)));
        for none in ["three.tar.gz", "four", "five", "tar.gz"] {
            assert_eq!(of(none), None, "{none}");
        }
    }
}

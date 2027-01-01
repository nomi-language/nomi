//! A server that has releases as GitHub has them: `/releases/latest` leads to
//! the page of the latest tag, and `/releases/download/<version>/<name>` is a
//! file of a release.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::sync::{Arc, Mutex};

use nomi_crypto::sha256;

use crate::run::Dir;

#[derive(Default)]
struct Has {
    latest: String,
    /// By their paths below `download`.
    files: BTreeMap<String, Vec<u8>>,
    asked: Vec<String>,
}

#[derive(Clone)]
pub struct Host {
    /// Where the releases are.
    pub url: String,
    has: Arc<Mutex<Has>>,
}

impl Host {
    pub fn new() -> Host {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/releases", listener.local_addr().unwrap());
        let has = Arc::new(Mutex::new(Has::default()));
        let host = Host { url, has };
        let own = host.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let own = own.clone();
                // A client that goes away early is told nothing.
                std::thread::spawn(move || stream.map(|x| own.answer(x)));
            }
        });
        host
    }

    fn answer(&self, stream: TcpStream) -> std::io::Result<()> {
        let mut lines = BufReader::new(stream.try_clone()?).lines();
        let first = lines.next().transpose()?.unwrap_or_default();
        while lines.next().transpose()?.is_some_and(|x| !x.is_empty()) {}
        let path = first.split(' ').nth(1).unwrap_or_default().to_string();
        let mut has = self.has.lock().unwrap();
        has.asked.push(path.clone());
        let file = path.strip_prefix("/releases/download/");
        let to = format!("{}/tag/{}", self.url, has.latest);
        let (status, header, body) = match file.and_then(|x| has.files.get(x)) {
            Some(file) => ("200 OK", String::new(), file.clone()),
            None if path == "/releases/latest" => {
                ("302 Found", format!("Location: {to}\r\n"), Vec::new())
            }
            None if to.ends_with(&path) => ("200 OK", String::new(), b"a release".to_vec()),
            None => ("404 Not Found", String::new(), Vec::new()),
        };
        drop(has);
        let mut stream = stream;
        let length = body.len();
        write!(
            stream,
            "HTTP/1.1 {status}\r\n{header}Content-Length: {length}\r\nConnection: close\r\n\r\n"
        )?;
        stream.write_all(&body)
    }

    pub fn is_latest(&self, version: &str) {
        self.has.lock().unwrap().latest = version.to_string();
    }

    /// The paths that were asked for, in order.
    pub fn asked(&self) -> Vec<String> {
        self.has.lock().unwrap().asked.clone()
    }

    pub fn add(&self, version: &str, name: &str, file: Vec<u8>) {
        let path = format!("{version}/{name}");
        self.has.lock().unwrap().files.insert(path, file);
    }

    /// Adds the release `version`, whose archive for `platform`, `linux_arm64`,
    /// has these files. Answers the archive's name.
    pub fn publish(&self, version: &str, platform: &str, files: &[(&str, &str)]) -> String {
        self.publish_as(version, platform, files, None)
    }

    /// The checksums say that the archive's sum is `sum`, when there is one.
    pub fn publish_as(
        &self,
        version: &str,
        platform: &str,
        files: &[(&str, &str)],
        sum: Option<&str>,
    ) -> String {
        let archive = format!("nomi_{version}_{platform}.tar.gz");
        let dir = Dir::new();
        for (name, text) in files {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let names = files.iter().map(|x| x.0);
        let mut tar = Command::new("tar");
        tar.args(["-czf", "-", "-C"]).arg(&*dir).args(names);
        let made = tar.env("COPYFILE_DISABLE", "1").output().unwrap();
        assert!(made.status.success(), "{made:?}");
        let own: String = sha256(&made.stdout)
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect();
        // Every archive of a release has a line, as `release.sh` writes it.
        let other = "0".repeat(64);
        let sums = format!(
            "{other}  ./nomi_{version}_{platform}_engines.tar.gz\n{}  ./{archive}\n",
            sum.unwrap_or(&own)
        );
        self.add(version, &archive, made.stdout);
        let name = format!("nomi_{version}_checksums.txt");
        self.add(version, &name, sums.into_bytes());
        archive
    }
}

//! A host of releases at a port of this machine, for the tests of what reads
//! one. No test asks for a real release.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};

use nomi_cache::hex;
use nomi_crypto::compress::{encode, Encoding, Format};

#[derive(Default)]
struct Held {
    latest: String,
    /// What is below `download/`, by its path from there.
    files: BTreeMap<String, Vec<u8>>,
    asked: Vec<String>,
}

/// The host, which answers for as long as the test runs.
pub struct Host {
    /// The root of its releases.
    pub url: String,
    held: Arc<Mutex<Held>>,
}

impl Host {
    /// A host whose latest release is `latest`.
    pub fn new(latest: &str) -> Host {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/releases", listener.local_addr().unwrap());
        let held = Arc::new(Mutex::new(Held {
            latest: latest.to_string(),
            ..Held::default()
        }));
        let of_thread = held.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                // A client that went away is no concern of the next one.
                let _ = answer(stream, &of_thread);
            }
        });
        Host { url, held }
    }

    /// Puts an archive of `version` there whose name ends in `end`,
    /// `linux_amd64_engines`, and its line in the file of sums. A sum that is
    /// not `right` is of zeros.
    pub fn publish(&self, version: &str, end: &str, files: &[(&str, &[u8])], right: bool) {
        let name = format!("nomi_{version}_{end}.tar.gz");
        let data = tar_gz(files);
        let sum = match right {
            true => hex(&nomi_crypto::sha256(&data)),
            false => "0".repeat(64),
        };
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let sums = format!("{version}/nomi_{version}_checksums.txt");
        let sums = held.files.entry(sums).or_default();
        sums.extend(format!("{sum}  ./{name}\n").bytes());
        held.files.insert(format!("{version}/{name}"), data);
    }

    /// The paths that were asked for, from the root of the releases.
    pub fn asked(&self) -> Vec<String> {
        let held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        held.asked.clone()
    }
}

fn answer(mut stream: TcpStream, held: &Mutex<Held>) -> std::io::Result<()> {
    let mut lines = BufReader::new(stream.try_clone()?).lines();
    let first = lines.next().unwrap_or_else(|| Ok(String::new()))?;
    while lines.next().transpose()?.is_some_and(|x| !x.is_empty()) {}
    let path = first.split(' ').nth(1).unwrap_or_default();
    let path = path.strip_prefix("/releases/").unwrap_or(path).to_string();
    let mut held = held.lock().unwrap_or_else(PoisonError::into_inner);
    held.asked.push(path.clone());
    let file = path.strip_prefix("download/");
    let (head, body) = match file.and_then(|x| held.files.get(x)) {
        Some(data) => ("200 OK".to_string(), data.clone()),
        None if path == "latest" => {
            let to = format!("/releases/tag/{}", held.latest);
            (format!("302 Found\r\nLocation: {to}"), Vec::new())
        }
        None if path.starts_with("tag/v") => ("200 OK".to_string(), b"a page".to_vec()),
        None => ("404 Not Found".to_string(), b"none".to_vec()),
    };
    let length = body.len();
    write!(
        stream,
        "HTTP/1.1 {head}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
    )?;
    stream.write_all(&body)
}

/// The files as `tar -czf` of their directory has them: the directory itself,
/// and each file with `./` before its name.
fn tar_gz(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut tar = Vec::new();
    let mut add = |name: &str, kind: u8, data: &[u8]| {
        let mut head = [0; 512];
        head[..name.len()].copy_from_slice(name.as_bytes());
        head[124..135].copy_from_slice(format!("{:011o}", data.len()).as_bytes());
        head[148..156].fill(b' ');
        head[156] = kind;
        head[257..263].copy_from_slice(b"ustar\0");
        let sum: u32 = head.iter().map(|x| u32::from(*x)).sum();
        head[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
        tar.extend(head);
        tar.extend(data);
        tar.resize(tar.len().next_multiple_of(512), 0);
    };
    add("./", b'5', b"");
    for (name, data) in files {
        add(&format!("./{name}"), b'0', data);
    }
    tar.extend([0; 1024]);
    let encoding = Encoding {
        format: Format::Gzip,
        level: 6,
        name: "",
        comment: "",
        modified: 0,
        os: 255,
        dictionary: None,
    };
    encode(&encoding, &tar)
}

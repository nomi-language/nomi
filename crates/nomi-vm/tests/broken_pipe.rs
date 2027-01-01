//! What `nomi-engine` does when nothing reads what it writes.

use std::process::{Command, Stdio};

/// Its usage is the one thing that it writes without an image to run.
#[test]
fn a_pipe_nothing_reads_ends_the_process_as_sigpipe_does() {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let status = Command::new(env!("CARGO_BIN_EXE_nomi-engine"))
        .stdin(Stdio::null())
        .stderr(writer)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(128 + 13));
}

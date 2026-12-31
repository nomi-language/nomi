//! Programs whose tasks wait for sockets, run by `nomi-rs`: what the scheduler
//! and the poller must agree on (`rust/PARKING.md`). Everything is on loopback.

use std::io::Write;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::Duration;

/// Runs a command on a program, which is written to a file of that name.
fn nomi(command: &str, name: &str, program: &str) -> Output {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("sockets");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(name);
    std::fs::write(&file, program).unwrap();
    let mut run = Command::new(env!("CARGO_BIN_EXE_nomi-rs"));
    run.arg(command).arg(file);
    run.env("NOMI_ARTIFACT_CACHE", "off").output().unwrap()
}

/// Both cases wait for a line that comes from outside the program after half a
/// second. In the first every task waits, which is no deadlock. In the second a
/// sleep of an hour is the only timer, and a virtual clock that went to it
/// would show it in the time that passed.
const VIRTUAL: &str = r#"import
    std::duration.Duration
    std::instant.Monotonic
    std::io.Reader
    std::net.{self, Connection}
    std::tasks.Task
    std::testing.Clock
    std::timer
end

group "under a virtual clock"
    clock Clock.Virtual

    test "a read alone is no deadlock"
        conn = must net.dial("ADDRESS")
        assert Reader.read_line(Connection.reader(conn)) == Ok(Some("late"))
        Connection.close(conn)
    end

    test "a sleep beside a read does not pass"
        conn = must net.dial("ADDRESS")
        since = Monotonic.now()

        concurrent scope
            sleeper = Task.spawn(scope, fn -> timer.sleep(Duration.hours(1)))
            assert Reader.read_line(Connection.reader(conn)) == Ok(Some("late"))
            assert Duration.as_millis(Monotonic.elapsed(since)) == 0
            Task.cancel(sleeper)
        end

        Connection.close(conn)
    end
end
"#;

#[test]
fn a_virtual_clock_stands_still_while_a_task_waits_for_a_socket() {
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = door.local_addr().unwrap().to_string();
    // It ends with the process when a program does not dial.
    std::thread::spawn(move || {
        for conn in door.incoming() {
            std::thread::sleep(Duration::from_millis(500));
            conn.unwrap().write_all(b"late\n").unwrap();
        }
    });
    let ran = nomi(
        "test",
        "virtual_test.nomi",
        &VIRTUAL.replace("ADDRESS", &address),
    );
    let said = String::from_utf8_lossy(&ran.stdout);
    assert!(ran.status.success(), "{ran:?}");
    assert!(said.contains("2 passed, 0 failed"), "{said}");
}

/// A wait that is canceled or timed out ends, and what comes after it is there
/// for the next one.
const CANCELED: &str = r#"import
    std::duration.Duration
    std::io.{self, Reader, Writer}
    std::net.{self, Connection}
    std::tasks.Task
    std::timer
end

fn main()
    listener = must net.listen("127.0.0.1:0")
    short = Duration.milliseconds(50)

    accepted = Task.with_timeout(short, fn -> net.Listener.accept(listener))
    io.print("accept timed out ${Result.err?(accepted)}")
    conn = must net.dial(net.Listener.address(listener))
    other = must net.Listener.accept(listener)
    reader = Connection.reader(conn)

    read = Task.with_timeout(short, fn -> Reader.read_line(reader))
    io.print("read timed out ${Result.err?(read)}")
    must Writer.write_text(Connection.writer(other), "one\n")
    io.print("then ${Reader.read_line(reader) == Ok(Some("one"))}")

    // The end of the block cancels both.
    concurrent scope
        reads = Task.spawn(scope, fn -> Reader.read_line(reader))
        accepts = Task.spawn(scope, fn -> net.Listener.accept(listener))
        timer.sleep(short)
        Task.cancel(reads)
        Task.cancel(accepts)
    end

    must Writer.write_text(Connection.writer(other), "two\n")
    io.print("then ${Reader.read_line(reader) == Ok(Some("two"))}")

    // Another task closes what each waits for.
    concurrent scope
        reads = Task.spawn(scope, fn -> Reader.read_line(reader))
        accepts = Task.spawn(scope, fn -> net.Listener.accept(listener))
        timer.sleep(short)
        Connection.close(other)
        net.Listener.close(listener)
        io.print("read ended ${Task.await(reads) == Ok(None)}")
        io.print("accept closed ${Result.err?(Task.await(accepts))}")
    end
end
"#;

#[test]
fn a_canceled_wait_for_a_socket_leaves_it_to_the_next() {
    let ran = nomi("run", "canceled.nomi", CANCELED);
    let want = "accept timed out True\nread timed out True\nthen True\nthen True\n\
                read ended True\naccept closed True\n";
    assert_eq!(String::from_utf8_lossy(&ran.stdout), want, "{ran:?}");
    assert!(ran.status.success(), "{ran:?}");
}

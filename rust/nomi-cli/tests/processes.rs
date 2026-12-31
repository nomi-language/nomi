//! Programs whose tasks wait for programs that they started, run by `nomi-rs`
//! (`rust/PARKING.md`).

#![cfg(unix)]

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::Duration;

/// `nomi-rs` with a program, which is written to a file of that name.
fn nomi(command: &str, name: &str, program: &str) -> Command {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("processes");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(name);
    std::fs::write(&file, program).unwrap();
    let mut run = Command::new(env!("CARGO_BIN_EXE_nomi-rs"));
    run.arg(command).arg(file).current_dir(dir);
    run.env("NOMI_ARTIFACT_CACHE", "off");
    run
}

/// One task waits for a line of a program that sleeps, and one for the end of
/// another.
const IDLE: &str = r#"import
    std::io.{self, Reader}
    std::process.{self, Child, Command}
    std::tasks.Task
end

fn main()
    reads = must process.spawn(Command{program: "sh", args: ["-c", "sleep 4; echo one"]})
    defer Child.kill(reads)
    ends = must process.spawn(Command{program: "sleep", args: ["4"]})
    defer Child.kill(ends)

    concurrent scope
        line = Task.spawn(scope, fn -> Reader.read_line(Child.stdout(reads)))
        status = Task.spawn(scope, fn -> Child.wait(ends))
        io.print("waiting")
        io.print("read ${Task.await(line) == Ok(Some("one"))}")
        io.print("ended ${Task.await(status) == Ok(process.Status.Exited{code: 0})}")
    end
end
"#;

/// The time that a process has had of the processors.
fn used(id: u32) -> Duration {
    let ps = Command::new("ps")
        .args(["-o", "time=", "-p", &id.to_string()])
        .output();
    let text = String::from_utf8(ps.unwrap().stdout).unwrap();
    let parts = text.trim().split(':').map(|x| x.parse::<f64>().unwrap());
    Duration::from_secs_f64(parts.fold(0.0, |all, x| all * 60.0 + x))
}

/// The times are of the processors, so a machine that does other work changes
/// nothing. macOS counts hundredths of a second, and Linux whole ones.
#[test]
fn a_wait_for_a_program_uses_no_processor() {
    let mut run = nomi("run", "idle.nomi", IDLE)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(run.stdout.take().unwrap()).lines();
    assert_eq!(lines.next().unwrap().unwrap(), "waiting");
    std::thread::sleep(Duration::from_millis(500));
    let before = used(run.id());
    std::thread::sleep(Duration::from_secs(3));
    let used = used(run.id()) - before;
    let rest: Vec<String> = lines.map(Result::unwrap).collect();
    assert_eq!(rest, ["read True", "ended True"]);
    assert!(run.wait().unwrap().success());
    assert!(used <= Duration::from_millis(30), "{used:?}");
}

/// A virtual clock stands still while a task waits for a program, and such a
/// wait is no deadlock. One that is canceled or timed out kills the program and
/// leaves the output to the next read.
const WAITS: &str = r#"import
    std::duration.Duration
    std::instant.Monotonic
    std::io.{Reader, Writer}
    std::process.{self, Child, Command, Status}
    std::tasks.Task
    std::testing.Clock
    std::timer
end

fn shell(script: String) -> Child
    must process.spawn(Command{program: "sh", args: ["-c", script]})
end

group "under a virtual clock"
    clock Clock.Virtual

    test "a sleep beside a wait for a program does not pass"
        child = shell("sleep 0.3; echo one; sleep 0.3; exit 3")
        defer Child.kill(child)
        since = Monotonic.now()

        concurrent scope
            sleeper = Task.spawn(scope, fn -> timer.sleep(Duration.hours(1)))
            assert Reader.read_line(Child.stdout(child)) == Ok(Some("one"))
            assert Child.wait(child) == Ok(Status.Exited{code: 3})
            assert Duration.as_millis(Monotonic.elapsed(since)) == 0
            Task.cancel(sleeper)
        end
    end
end

test "a read that is timed out leaves the line to the next"
    child = shell("read it; echo one")
    defer Child.kill(child)
    stdout = Child.stdout(child)
    read = Task.with_timeout(Duration.milliseconds(50), fn -> Reader.read_line(stdout))
    assert Result.err?(read)
    must Writer.write_text(Child.stdin(child), "go\n")
    must Writer.flush(Child.stdin(child))
    assert Reader.read_line(stdout) == Ok(Some("one"))
end

test "a wait that is timed out kills the program"
    child = shell("sleep 30")
    defer Child.kill(child)
    wait = Task.with_timeout(Duration.milliseconds(50), fn -> Child.wait(child))
    assert Result.err?(wait)
    assert Child.wait(child) == Ok(Status.Signaled{signal: 9})
end
"#;

#[test]
fn a_wait_for_a_program_is_parked_and_can_be_given_up() {
    let ran: Output = nomi("test", "waits_test.nomi", WAITS).output().unwrap();
    let said = String::from_utf8_lossy(&ran.stdout);
    assert!(ran.status.success(), "{ran:?}");
    assert!(said.contains("3 passed, 0 failed"), "{said}");
}

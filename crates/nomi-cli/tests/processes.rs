//! Programs whose tasks wait for programs that they started, run by `nomi-rs`
//! (nomi-vm crate doc, "Child processes"). What they start is this binary again
//! ([`acts`]).

#[path = "../../nomi-host/src/processes/acts.rs"]
mod acts;

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::Duration;

#[test]
fn act() {
    acts::act();
}

/// The function of a Nomi program that starts one which takes `steps`, and
/// reads past what the harness says first.
fn starts() -> String {
    let (program, args) = acts::program("act");
    let program = program.replace('\\', "/");
    let header = acts::HEADER.lines();
    let header = "    _ = Reader.read_line(Child.stdout(child))\n".repeat(header.count());
    format!(
        r#"
fn starts(steps: String) -> Child
    child = must process.spawn(Command{{
        program: "{program}",
        args:    {args:?},
        env:     {{"{}" => steps}},
    }})
{header}    child
end
"#,
        acts::ACTS
    )
}

/// `nomi-rs` with a program, which is written to a file of that name.
fn nomi(command: &str, name: &str, program: &str) -> Command {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("processes");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(name);
    std::fs::write(&file, program.to_owned() + &starts()).unwrap();
    let mut run = Command::new(env!("CARGO_BIN_EXE_nomi-rs"));
    run.arg(command).arg(file).current_dir(dir);
    run.env("NOMI_ARTIFACT_CACHE", "off");
    run
}

/// One task waits for a line of a program that sleeps, and one for the end of
/// another. They sleep for longer than it takes to measure that.
const IDLE: &str = r#"import
    std::io.{self, Reader}
    std::process.{self, Child, Command}
    std::tasks.Task
end

fn main()
    reads = starts("sleep 8000;say one")
    defer Child.kill(reads)
    ends = starts("sleep 8000")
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

/// How long a process is measured for.
const MEASURED: Duration = Duration::from_secs(3);

/// The time that a process has of the processors in [`MEASURED`].
#[cfg(unix)]
fn used(id: u32) -> Duration {
    let until_now = || {
        let ps = Command::new("ps")
            .args(["-o", "time=", "-p", &id.to_string()])
            .output();
        let text = String::from_utf8(ps.unwrap().stdout).unwrap();
        let parts = text.trim().split(':').map(|x| x.parse::<f64>().unwrap());
        Duration::from_secs_f64(parts.fold(0.0, |all, x| all * 60.0 + x))
    };
    let before = until_now();
    std::thread::sleep(MEASURED);
    until_now() - before
}

#[cfg(windows)]
fn used(id: u32) -> Duration {
    let wait = MEASURED.as_millis();
    let script = format!(
        "$p = Get-Process -Id {id}; $h = $p.Handle; $a = $p.TotalProcessorTime; \
         [Threading.Thread]::Sleep({wait}); $p.Refresh(); \
         [long]($p.TotalProcessorTime - $a).TotalMilliseconds"
    );
    let ran = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&ran.stdout);
    let used = text.trim().parse();
    Duration::from_millis(used.unwrap_or_else(|_| panic!("{ran:?}")))
}

/// The times are of the processors, so a machine that does other work changes
/// nothing. macOS counts hundredths of a second, Windows sixty-fourths and Linux
/// whole ones.
#[test]
fn a_wait_for_a_program_uses_no_processor() {
    let mut run = nomi("run", "idle.nomi", IDLE)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(run.stdout.take().unwrap()).lines();
    assert_eq!(lines.next().unwrap().unwrap(), "waiting");
    std::thread::sleep(Duration::from_millis(500));
    let used = used(run.id());
    let rest: Vec<String> = lines.map(Result::unwrap).collect();
    assert_eq!(rest, ["read True", "ended True"]);
    assert!(run.wait().unwrap().success());
    assert!(used <= Duration::from_millis(32), "{used:?}");
}

/// A virtual clock stands still while a task waits for a program, and such a
/// wait is no deadlock. One that is canceled or timed out kills the program and
/// leaves the output to the next read. `KILLED` is how one that is killed ends.
const WAITS: &str = r#"import
    std::duration.Duration
    std::instant.Monotonic
    std::io.{Reader, Writer}
    std::process.{self, Child, Command, Status}
    std::tasks.Task
    std::testing.Clock
    std::timer
end

group "under a virtual clock"
    clock Clock.Virtual

    test "a sleep beside a wait for a program does not pass"
        child = starts("sleep 300;say one;sleep 300;exit 3")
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
    child = starts("read;say one")
    defer Child.kill(child)
    stdout = Child.stdout(child)
    read = Task.with_timeout(Duration.milliseconds(50), fn -> Reader.read_line(stdout))
    assert Result.err?(read)
    must Writer.write_text(Child.stdin(child), "go\n")
    must Writer.flush(Child.stdin(child))
    assert Reader.read_line(stdout) == Ok(Some("one"))
end

test "a wait that is timed out kills the program"
    child = starts("sleep 30000")
    defer Child.kill(child)
    wait = Task.with_timeout(Duration.milliseconds(50), fn -> Child.wait(child))
    assert Result.err?(wait)
    assert Child.wait(child) == Ok(KILLED)
end
"#;

#[test]
fn a_wait_for_a_program_is_parked_and_can_be_given_up() {
    let killed = match cfg!(windows) {
        true => "Status.Exited{code: 1}",
        false => "Status.Signaled{signal: 9}",
    };
    let program = WAITS.replace("KILLED", killed);
    let ran: Output = nomi("test", "waits_test.nomi", &program).output().unwrap();
    let said = String::from_utf8_lossy(&ran.stdout);
    assert!(ran.status.success(), "{ran:?}");
    assert!(said.contains("3 passed, 0 failed"), "{said}");
}

//! Programs whose tasks wait for sockets, run by `nomi-rs`: what the scheduler
//! and the poller must agree on (`rust/PARKING.md`). Everything is on loopback.

use std::io::Write;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::Duration;

/// A certificate for this machine and its key, which nobody trusts.
const OWN: &str = include_str!("../../nomi-vm/tests/parking/own.pem");

/// Runs a command on a program, which is written to a file of that name beside
/// that certificate.
fn nomi(command: &str, name: &str, program: &str) -> Output {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("sockets");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(name);
    std::fs::write(&file, program).unwrap();
    std::fs::write(dir.join("own.pem"), OWN).unwrap();
    let mut run = Command::new(env!("CARGO_BIN_EXE_nomi-rs"));
    run.arg(command).arg(file).current_dir(dir);
    run.env("NOMI_ARTIFACT_CACHE", "off").output().unwrap()
}

/// Each case waits for a line that comes from outside the program after half a
/// second. In the first every task waits, which is no deadlock. In the others a
/// sleep of an hour is the only timer, and a virtual clock that went to it
/// would show it in the time that passed. In the last the line goes through a
/// server and a client of each kind, which wait for each other beside a
/// connection of HTTP that is kept.
const VIRTUAL: &str = r#"import
    std::duration.Duration
    std::http.{self, Body, Request, Response}
    std::instant.Monotonic
    std::io.{Reader, Writer}
    std::net.{self, Connection}
    std::tasks.Task
    std::testing.Clock
    std::timer
    std::tls.{self, Certificate, ClientConfig, ServerConfig}
    std::url.Url
    std::websocket.{self, Message, WebSocket}
end

fn late() -> String
    conn = must net.dial("ADDRESS")
    defer Connection.close(conn)
    must Option.to_result(must Reader.read_line(Connection.reader(conn)), "no line")
end

fn handle(request: Request) -> Response
    case request.url.path
        "/late" ->
            Response{body: Body.Text(late())}

        "/socket" ->
            websocket.accept(request, fn ws ->
                _ = WebSocket.send_text(ws, late())
                _ = WebSocket.receive(ws)
            end)

        _ ->
            Response{body: Body.Text("ok")}
    end
end

fn get(url: String) -> String
    must Response.text(must http.get(must Url.parse(url)))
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

    test "a sleep beside HTTP, TLS and WebSockets does not pass"
        since = Monotonic.now()

        concurrent scope
            sleeper = Task.spawn(scope, fn -> timer.sleep(Duration.hours(1)))
            server = must http.listen(http.Server{address: "127.0.0.1:0"})
            serving = Task.spawn(scope, fn -> http.serve(server, handle, scope))
            at = http.Listener.address(server)
            assert get("http://${at}/") == "ok"
            assert get("http://${at}/late") == "late"

            ws = must websocket.connect(must Url.parse("ws://${at}/socket"))
            assert WebSocket.receive(ws) == Ok(Some(Message.Text("late")))
            _ = WebSocket.close(ws)

            certificate = must Certificate.load("own.pem", "own.pem")
            listener = must tls.listen("127.0.0.1:0", ServerConfig{certificates: [certificate]})

            _ = Task.spawn(scope, fn ->
                conn = must net.Listener.accept(listener)
                must Writer.write_text(Connection.writer(conn), "${late()}\n")
                Connection.close(conn)
            end)

            trusting = ClientConfig{insecure_skip_verify: True}
            conn = must tls.dial(net.Listener.address(listener), trusting)
            assert Reader.read_line(Connection.reader(conn)) == Ok(Some("late"))
            Connection.close(conn)

            assert Duration.as_millis(Monotonic.elapsed(since)) == 0
            Task.cancel(serving)
            Task.cancel(sleeper)
        end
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
    assert!(said.contains("3 passed, 0 failed"), "{said}");
}

/// A wait that is canceled or timed out ends, and what comes after it is there
/// for the next one.
const CANCELED: &str = r#"import
    std::duration.Duration
    std::http.{self, Body, Request, Response}
    std::io.{self, Reader, Writer}
    std::net.{self, Connection}
    std::tasks.Task
    std::timer
    std::tls.{self, Certificate, ClientConfig, ServerConfig}
    std::url.Url
    std::websocket.{self, Message, WebSocket}
end

fn main()
    sockets()
    secured()
    served()
end

// A read that is timed out, and one that is canceled, leave what comes after
// them to the next.
fn secured() -> Unit
    short = Duration.milliseconds(50)
    certificate = must Certificate.load("own.pem", "own.pem")
    listener = must tls.listen("127.0.0.1:0", ServerConfig{certificates: [certificate]})

    concurrent scope
        accepts = Task.spawn(scope, fn ->
            conn = must net.Listener.accept(listener)
            must Writer.write_text(Connection.writer(conn), "zero\n")
            conn
        end)

        trusting = ClientConfig{insecure_skip_verify: True}
        conn = must tls.dial(net.Listener.address(listener), trusting)
        reader = Connection.reader(conn)
        io.print("tls ${Reader.read_line(reader) == Ok(Some("zero"))}")
        other = Task.await(accepts)

        read = Task.with_timeout(short, fn -> Reader.read_line(reader))
        io.print("tls read timed out ${Result.err?(read)}")

        concurrent scope
            reads = Task.spawn(scope, fn -> Reader.read_line(reader))
            timer.sleep(short)
            Task.cancel(reads)
        end

        must Writer.write_text(Connection.writer(other), "one\n")
        io.print("then ${Reader.read_line(reader) == Ok(Some("one"))}")
    end
end

fn handle(request: Request) -> Response
    case request.url.path
        "/slow" ->
            timer.sleep(Duration.seconds(20))
            Response{body: Body.Text("late")}

        "/socket" ->
            websocket.accept(request, fn ws ->
                _ = WebSocket.each(ws, fn message -> _ = WebSocket.send(ws, message))
            end)

        _ ->
            Response{body: Body.Text("ok")}
    end
end

fn served() -> Unit
    short = Duration.milliseconds(50)
    server = must http.listen(http.Server{address: "127.0.0.1:0"})
    at = http.Listener.address(server)
    get = fn path: String -> http.get(must Url.parse("http://${at}${path}"))

    concurrent scope
        serving = Task.spawn(scope, fn -> http.serve(server, handle, scope))
        io.print("http ${Result.ok?(get("/"))}")
        slow = Task.with_timeout(short, fn -> get("/slow"))
        io.print("http read timed out ${Result.err?(slow)}")
        io.print("then ${Result.ok?(get("/"))}")

        ws = must websocket.connect(must Url.parse("ws://${at}/socket"))
        read = Task.with_timeout(short, fn -> WebSocket.receive(ws))
        io.print("websocket read timed out ${Result.err?(read)}")

        concurrent scope
            reads = Task.spawn(scope, fn -> WebSocket.receive(ws))
            timer.sleep(short)
            Task.cancel(reads)
        end

        must WebSocket.send_text(ws, "one")
        io.print("then ${WebSocket.receive(ws) == Ok(Some(Message.Text("one")))}")
        _ = WebSocket.close(ws)

        // The server waits for another request of the connection that is kept.
        Task.cancel(serving)
        timer.sleep(short)
        io.print("server closed ${Result.err?(get("/"))}")
    end
end

fn sockets() -> Unit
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
                read ended True\naccept closed True\n\
                tls True\ntls read timed out True\nthen True\n\
                http True\nhttp read timed out True\nthen True\n\
                websocket read timed out True\nthen True\nserver closed True\n";
    assert_eq!(String::from_utf8_lossy(&ran.stdout), want, "{ran:?}");
    assert!(ran.status.success(), "{ran:?}");
}

/// A task's read is canceled and another reads at once, which may be before the
/// first has ended. Then two read at the same time, and one closes the reader
/// while another reads.
const TURNS: &str = r#"import
    std::duration.Duration
    std::io.{self, Reader, Writer}
    std::net.{self, Connection}
    std::tasks.Task
    std::timer
end

fn main()
    listener = must net.listen("127.0.0.1:0")
    conn = must net.dial(net.Listener.address(listener))
    other = must net.Listener.accept(listener)
    reader = Connection.reader(conn)
    writer = Connection.writer(other)
    short = Duration.milliseconds(1)

    came = Iter.all_match?(1..200, fn _ ->
        concurrent scope
            canceled = Task.spawn(scope, fn -> Reader.read_line(reader))
            timer.sleep(short)
            Task.cancel(canceled)
            next = Task.spawn(scope, fn -> Reader.read_line(reader))
            timer.sleep(short)
            must Writer.write_text(writer, "line\n")
            Task.await(next) == Ok(Some("line"))
        end
    end)

    io.print("after a cancel ${came}")

    concurrent scope
        first = Task.spawn(scope, fn -> Reader.read_line(reader))
        second = Task.spawn(scope, fn -> Reader.read_line(reader))
        timer.sleep(Duration.milliseconds(50))
        must Writer.write_text(writer, "line\nline\n")
        both = [Task.await(first), Task.await(second)]
        io.print("two at once ${both == [Ok(Some("line")), Ok(Some("line"))]}")
    end

    concurrent scope
        read = Task.spawn(scope, fn -> Reader.read_line(reader))
        timer.sleep(Duration.milliseconds(50))
        close = Task.spawn(scope, fn -> Reader.close(reader))
        timer.sleep(Duration.milliseconds(50))
        must Writer.write_text(writer, "last\n")
        io.print("read ${Task.await(read) == Ok(Some("last"))}")
        io.print("then closed ${Result.ok?(Task.await(close))}")
        io.print("read closed ${Reader.read_line(reader) == Err(io.Error.Closed)}")
    end
end
"#;

#[test]
fn a_read_waits_for_the_read_before_it() {
    let ran = nomi("run", "turns.nomi", TURNS);
    let want = "after a cancel True\ntwo at once True\nread True\nthen closed True\n\
                read closed True\n";
    assert_eq!(String::from_utf8_lossy(&ran.stdout), want, "{ran:?}");
    assert!(ran.status.success(), "{ran:?}");
}

/// Two tasks write to one writer whose function takes a while. Then a write
/// that is canceled leaves the writer to the next, and a close waits too.
const WRITES: &str = r#"import
    std::duration.Duration
    std::io.{self, Writer}
    std::tasks.Task
    std::timer
end

fn main()
    short = Duration.milliseconds(50)
    writer = Writer.from_fn(
        fn chunk ->
            text = must Bytes.to_string(chunk)
            io.print("${text} begins")
            timer.sleep(short * 2)
            io.print("${text} ends")
            Ok(Unit)
        end,
        close: fn ->
            io.print("closed")
            Ok(Unit)
        end,
        unbuffered: True,
    )

    concurrent scope
        first = Task.spawn(scope, fn -> Writer.write_text(writer, "one"))
        timer.sleep(short)
        second = Task.spawn(scope, fn -> Writer.write_text(writer, "two"))
        both = [Task.await(first), Task.await(second)]
        io.print("two at once ${both == [Ok(Unit), Ok(Unit)]}")
    end

    concurrent scope
        canceled = Task.spawn(scope, fn -> Writer.write_text(writer, "three"))
        timer.sleep(short)
        next = Task.spawn(scope, fn -> Writer.write_text(writer, "four"))
        timer.sleep(short / 2)
        Task.cancel(canceled)
        io.print("after a cancel ${Task.await(next) == Ok(Unit)}")
    end

    concurrent scope
        write = Task.spawn(scope, fn -> Writer.write_text(writer, "five"))
        timer.sleep(short)
        close = Task.spawn(scope, fn -> Writer.close(writer))
        both = [Task.await(write), Task.await(close)]
        io.print("written and closed ${both == [Ok(Unit), Ok(Unit)]}")
        io.print("write closed ${Writer.write_text(writer, "six") == Err(io.Error.Closed)}")
    end
end
"#;

#[test]
fn a_write_waits_for_the_write_before_it() {
    let ran = nomi("run", "writes.nomi", WRITES);
    let want = "one begins\none ends\ntwo begins\ntwo ends\ntwo at once True\n\
                three begins\nfour begins\nfour ends\nafter a cancel True\n\
                five begins\nfive ends\nclosed\nwritten and closed True\nwrite closed True\n";
    assert_eq!(String::from_utf8_lossy(&ran.stdout), want, "{ran:?}");
    assert!(ran.status.success(), "{ran:?}");
}

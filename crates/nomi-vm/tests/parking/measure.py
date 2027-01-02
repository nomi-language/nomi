"""Measures what parked tasks cost: runs a built `parking.nomi` for one kind of
wait and count, and looks at the process while every task waits.

    measure.py <engine> <executable> <kind> <count>

prints one line of JSON. `kind` is one of those `parking.nomi` takes, or
`burst`: `count` requests at once, each of which the server sleeps 200 ms for,
or `websocket`: `count` WebSockets, which the server answers each message of.
For these and for `http`, `echo` and `tls` this is the client.

Everything is on loopback. The peak memory is `ru_maxrss` of the one process,
which is what `/usr/bin/time -l` prints.
"""

import json
import os
import selectors
import signal
import socket
import ssl
import statistics
import subprocess
import sys
import threading
import time

IDLE = 5.0

# What asks for a WebSocket, a message `ping` over it, whose mask is nothing,
# and the answer.
UPGRADE = (
    b"GET /socket HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\n"
    b"Connection: Upgrade\r\nSec-WebSocket-Version: 13\r\n"
    b"Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
)
MESSAGE = b"\x81\x84\0\0\0\0ping"


def cpu(pid):
    """The process's CPU time in seconds."""
    said = subprocess.run(
        ["ps", "-o", "cputime=", "-p", str(pid)], capture_output=True, text=True
    ).stdout.strip()
    total = 0.0
    for part in said.replace("-", ":").split(":"):
        total = total * 60 + float(part)
    return total


def threads(pid):
    said = subprocess.run(["ps", "-M", str(pid)], capture_output=True, text=True)
    return len(said.stdout.splitlines()) - 1


def resident(pid):
    said = subprocess.run(
        ["ps", "-o", "rss=", "-p", str(pid)], capture_output=True, text=True
    )
    return int(said.stdout.strip() or 0) / 1024


def look(pid, row):
    """Looks at the process over a while in which it has nothing to do, once it
    is quiet or has had 10 seconds to get there."""
    began, busy = time.monotonic(), 1.0
    while busy > 0.02 and time.monotonic() - began < 10:
        before = cpu(pid)
        time.sleep(1.0)
        busy = cpu(pid) - before
    row["settled_s"] = round(time.monotonic() - began, 1)
    row["threads"] = threads(pid)
    row["rss_parked_mb"] = round(resident(pid), 1)
    before, began = cpu(pid), time.monotonic()
    time.sleep(IDLE)
    row["idle_cpu_s"] = round(cpu(pid) - before, 2)
    row["idle_for_s"] = round(time.monotonic() - began, 2)
    row["threads"] = max(row["threads"], threads(pid))


def exchange(sockets, request, ends, row, name):
    """Sends `request` on each at once, and waits for all of the answers."""
    chooser = selectors.DefaultSelector()
    held = {}
    began = time.monotonic()
    for sock in sockets:
        held[sock] = b""
        chooser.register(sock, selectors.EVENT_READ)
        sock.send(request)
    times, failed, first = [], 0, None
    while held and time.monotonic() - began < 90:
        for key, _ in chooser.select(1.0):
            sock = key.fileobj
            try:
                came = sock.recv(4096)
            except OSError:
                came = b""
            held[sock] += came
            if came and not held[sock].endswith(ends):
                continue
            failed += not came
            times.append(time.monotonic() - began)
            chooser.unregister(sock)
            del held[sock]
    row[name + "_ms"] = round(1000 * (time.monotonic() - began))
    row[name + "_median_ms"] = round(1000 * statistics.median(times)) if times else None
    row[name + "_ok"] = len(times) - failed
    row[name + "_lost"] = len(held) + failed
    chooser.close()


def connect(address, count, row, tls):
    """Opens so many, a few at a time: the system's queue of them is 128."""
    host, port = address.rsplit(":", 1)
    began = time.monotonic()
    sockets = []
    for at in range(count):
        try:
            sock = socket.create_connection((host, int(port)), timeout=30)
        except OSError as error:
            row["stopped_at"] = f"{at}: {error}"
            break
        sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        if tls:
            sock = tls.wrap_socket(sock)
        sockets.append(sock)
    row["connected_ms"] = round(1000 * (time.monotonic() - began))
    row["connected"] = len(sockets)
    return sockets


def probes(sock, request, ends, row):
    """The time of one request after another while all else is idle."""
    times = []
    for _ in range(20):
        began = time.monotonic()
        sock.send(request)
        got = b""
        while not got.endswith(ends):
            came = sock.recv(4096)
            if not came:
                return
            got += came
        times.append(1e6 * (time.monotonic() - began))
    row["probe_median_us"] = round(statistics.median(times))
    row["probe_max_us"] = round(max(times))


def main():
    engine, path, kind, count = sys.argv[1:]
    count = int(count)
    row = {"engine": engine, "kind": kind, "count": count, "load": os.getloadavg()[0]}
    is_served = kind in ("http", "burst", "echo", "tls", "websocket")
    tls = None
    if kind == "tls":
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        tls.check_hostname, tls.verify_mode = False, ssl.CERT_NONE
    began = time.monotonic()
    run = subprocess.Popen(
        [
            os.path.abspath(path),
            "http" if kind in ("burst", "websocket") else kind,
            str(count),
        ],
        stdout=subprocess.PIPE,
        text=True,
        cwd=os.path.dirname(os.path.abspath(__file__)),
    )
    guard = threading.Timer(240, lambda: os.kill(run.pid, signal.SIGKILL))
    guard.start()
    pings = []
    for line in run.stdout:
        what, _, value = line.strip().partition(" ")
        if what == "ping":
            pings.append(int(value))
        elif what in ("dialing", "started", "closing", "done"):
            row[what + "_ms"] = int(value)
        elif what.startswith(("alone", "beside")):
            row[what] = int(value)
        if what == "started":
            look(run.pid, row)
        if what == "listening":
            sockets = connect(value, count, row, tls)
            path_of = "slow" if kind == "burst" else ""
            request = f"GET /{path_of} HTTP/1.1\r\nHost: x\r\n\r\n".encode()
            ends = b"\r\n\r\nok"
            if kind in ("echo", "tls"):
                request = ends = b"ping\n"
            if kind == "websocket":
                exchange(sockets, UPGRADE, b"\r\n\r\n", row, "upgraded")
                request, ends = MESSAGE, b"\x81\x04ping"
            exchange(sockets, request, ends, row, "answered")
            if kind != "burst":
                look(run.pid, row)
                probes(sockets[0], request, ends, row)
            for sock in sockets:
                sock.close()
            time.sleep(0.5)
            ending = time.monotonic()
            os.kill(run.pid, signal.SIGTERM)
    _, status, usage = os.wait4(run.pid, 0)
    run.returncode = status
    guard.cancel()
    if is_served:
        row["stopped_ms"] = round(1000 * (time.monotonic() - ending))
    if pings:
        row["probe_median_us"] = round(statistics.median(pings))
        row["probe_max_us"] = max(pings)
    row["status"] = status
    row["wall_s"] = round(time.monotonic() - began, 2)
    row["peak_mb"] = round(usage.ru_maxrss / 1e6, 1)
    row["cpu_s"] = round(usage.ru_utime + usage.ru_stime, 2)
    print(json.dumps(row), flush=True)


main()

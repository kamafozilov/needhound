"""Crash the background library, reopen it from a terminal, then close that terminal."""

import fcntl
import os
import pty
import re
import select
import signal
import socket
import struct
import subprocess
import sys
import time
from http.client import HTTPConnection
from pathlib import Path
from tempfile import TemporaryDirectory

BINARY = Path(os.environ.get("NEEDHOUND_TEST_BIN", "target/debug/needhound")).resolve()


def cli(home, *args):
    return subprocess.check_output([BINARY, *args], cwd=home, timeout=30, text=True,
                                   env={"HOME": home, "PATH": home})


def address(text):
    return re.search(r"http://127\.0\.0\.1:(\d+)/", text)


def ready(port):
    connection = HTTPConnection("127.0.0.1", port, timeout=5)
    connection.request("HEAD", "/")
    status = connection.getresponse().status
    connection.close()
    return status == 200


def worker(home):
    os.chdir(home / ".needhound")
    with socket.socket(socket.AF_UNIX) as control:
        control.settimeout(5)
        control.connect("desktop.sock")
        if sys.platform == "darwin":
            local_peerpid = 2
            return struct.unpack("i", control.getsockopt(0, local_peerpid, 4))[0]
        return struct.unpack("3i", control.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12))[0]


def alive(pid):
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False


def until(check, message):
    deadline = time.monotonic() + 10
    while not check():
        assert time.monotonic() < deadline, message
        time.sleep(0.02)


def read(terminal, pattern):
    seen = ""
    while not (match := re.search(pattern, seen)):
        assert select.select([terminal], [], [], 30)[0], f"No {pattern} in {seen!r}"
        seen += os.read(terminal, 4096).decode()
    return match


def older_service(home):
    library = home / ".needhound"
    library.mkdir(mode=0o700)
    os.chdir(library)
    with socket.socket(socket.AF_UNIX) as server, (library / "desktop.lock").open("wb") as lock:
        os.fchmod(lock.fileno(), 0o600)
        fcntl.flock(lock, fcntl.LOCK_EX)
        server.bind("desktop.sock")
        server.listen()
        server.settimeout(5)
        for action in ("start", "stop"):
            with subprocess.Popen([BINARY, action], env={"HOME": home, "PATH": home},
                                  stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True) as command:
                server.accept()[0].close()
                with server.accept()[0] as client:
                    client.settimeout(5)
                    client.sendall(b"NH01" + struct.pack(">H", 12345))
                    if action == "stop":
                        assert client.recv(1) == b"X"
                        client.sendall(b"!")
                        fcntl.flock(lock, fcntl.LOCK_UN)
                out, error = command.communicate(timeout=5)
                if action == "start":
                    assert command.returncode and "needhound stop" in error and not out, (out, error)
                else:
                    assert command.returncode == 0 and "has stopped" in out, (out, error)
    os.chdir(home)
    (library / "desktop.sock").unlink()


def verify(home):
    for name in ("open", "xdg-open"):
        stub = home / name
        stub.write_text('#!/bin/sh\nprintf "%s\\n" "$@" >> "$HOME/opened"\n')
        stub.chmod(0o700)
    control = home / ".needhound" / "desktop.sock"

    older_service(home)
    cli(home, "start", "--no-open")
    crashed = worker(home)
    os.kill(crashed, signal.SIGKILL)
    until(lambda: not alive(crashed), "The crashed process is still running")
    assert control.is_socket(), "The crash left no stale socket to recover from"

    shell, terminal = pty.fork()
    if shell == 0:
        os.chdir(home)
        os.execve("/bin/sh", ["sh", "-i"], {"HOME": str(home), "PATH": str(home), "APP": str(BINARY)})
    os.write(terminal, b'"$APP"; echo "returned $?"\n')
    assert read(terminal, r"returned (\d+)").group(1) == "0"
    # An ordinary foreground program proves that the terminal really hangs up.
    os.write(terminal, b"/bin/sh -c 'echo \"foreground $$\"; exec /bin/sleep 300'\n")
    foreground = int(read(terminal, r"foreground (\d+)").group(1))

    match = address(cli(home, "status"))
    url, port = match.group(), int(match.group(1))
    service = worker(home)
    assert service != crashed
    assert os.getsid(service) == service != os.getsid(shell)
    os.close(terminal)
    os.waitpid(shell, 0)
    until(lambda: not alive(foreground), "The terminal did not hang up")

    assert worker(home) == service and ready(port)
    assert url in cli(home, "start", "--no-open")
    assert worker(home) == service
    assert (home / "opened").read_text().splitlines() == [url]
    assert "stopped" in cli(home, "stop")
    until(lambda: not alive(service), "The service survived stop")
    assert not control.exists()
    try:
        ready(port)
        raise AssertionError("The address still answers after stop")
    except ConnectionRefusedError:
        pass
    print("Terminal: crash recovery, one service, hangup survival, reopen and stop passed")


if __name__ == "__main__":
    with TemporaryDirectory() as directory:
        home = Path(directory).resolve()
        try:
            verify(home)
        finally:
            os.chdir("/")
            cli(home, "stop")

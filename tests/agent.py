"""Check the real CLI and stdio bridge with a synthetic review, without a browser."""

import json
import select
import subprocess
from contextlib import contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory

from browser import BINARY, mcp


@contextmanager
def process(home, *args, text=True):
    proc = subprocess.Popen(
        args, cwd=home, env={"HOME": home, "TMPDIR": home, "PATH": BINARY.parent},
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=text, bufsize=-1 if text else 0,
    )
    try:
        yield proc
    finally:
        if proc.poll() is None:
            proc.terminate()
        proc.wait(timeout=5)


def verify(server, home):
    def expect(prefix):
        while select.select([server.stdout], [], [], 5)[0]:
            line = server.stdout.readline().decode().strip()
            if line.startswith(prefix):
                return line.removeprefix(prefix)
            assert server.poll() is None
        raise TimeoutError(prefix)

    def approve(command, response):
        server.stdin.write((command + "\n").encode())
        expect(response)

    with process(home, BINARY, "mcp", "--report", expect("channel ")) as bridge:
        assert int(expect("paired ")) == bridge.pid
        rpc = mcp(bridge)

        def call(idx, tool="read_context", **args):
            return rpc(idx, "tools/call", name=tool, arguments=args)["result"]

        assert call(2)["isError"]
        approve("release", "released")
        context = json.loads(call(3)["content"][0]["text"])
        assert set(context) == {"project_id", "draft"} and context["draft"] == "Edited\nContext"
        result = {"kind": "insufficient_evidence", "reason": "No measurements"}
        assert call(4, "submit_result", review_id="absent", result=result)["isError"]
        approve("return", "return allowed")
        packet = json.loads(call(5)["content"][0]["text"])
        review = packet.pop("review_id")
        assert packet == {**context, "evidence_ids": []}
        for idx in [6, 7]:
            reply = call(idx, "submit_result", review_id=review, result=result)
            assert json.loads(reply["content"][0]["text"]) == {"accepted": True}
        server.stdin.write(b"end\n")
        channel = expect("channel ")
        assert call(8)["isError"]
    with process(home, BINARY, "context", channel) as cli:
        assert int(expect("paired ")) == cli.pid
        assert not select.select([cli.stdout], [], [], 0.3)[0]
        approve("release", "released")
        assert cli.wait(timeout=5) == 0
        assert json.load(cli.stdout) == context
        server.stdin.write(b"end\n")
    assert server.wait(timeout=5) == 0
    print("Agent: checked PIDs, separate approvals, one result, revocation and CLI parity passed")


if __name__ == "__main__":
    artifacts = subprocess.check_output(
        ["cargo", "+stable", "test", "--locked", "--bin", "needhound", "--no-run", "--message-format=json"],
        text=True,
    )
    [fixture] = [a["executable"] for a in map(json.loads, artifacts.splitlines()) if a.get("executable")]
    with TemporaryDirectory() as tmp:
        home = Path(tmp).resolve()
        with process(home, fixture, "--ignored", "--exact", "agent::tests::serve_fixture",
                     "--nocapture", text=False) as server:
            verify(server, home)

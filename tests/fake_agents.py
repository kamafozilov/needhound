"""Stand-ins for the programs claude and codex. They print what the real ones print, and nothing leaves the computer.

install(home) puts both into home/bin. Each one reads its orders from a file in home/agents and writes every call
to home/agents/calls. Copied from Claude Code 2.1.354 and Codex CLI 0.179.0, both signed out:

  signed    null, "plan", "api_key", "provider", or "broken" for an error that names an account
  entry     null, or {"command", "args"} with "scope", "http", "off" when they differ from what NeedHound adds
  fail      {"add": "message"} makes that command fail and change nothing
  slow      {"add": 2} makes that command wait so many seconds first
"""

import json
import shutil
import sys
from pathlib import Path

EMAIL = "dana@private.example"
SECRET = "sk-private"


def install(home, *names):
    """Add the programs and forget what they knew. Without names, both."""
    for part in ("bin", "agents"):
        shutil.rmtree(home / part, ignore_errors=True)
        (home / part).mkdir()
    for name in names or ("claude", "codex"):
        program = home / "bin" / name
        program.write_text(f"#!{sys.executable} -I\n" + Path(__file__).read_text())
        program.chmod(0o755)
        change(home, name, signed="plan", entry=None, fail={}, slow={})


def order(home, name):
    return json.loads((home / "agents" / f"{name}.json").read_text())


def change(home, name, **orders):
    path = home / "agents" / f"{name}.json"
    known = json.loads(path.read_text()) if path.exists() else {}
    part = path.with_suffix(".part")
    part.write_text(json.dumps(known | orders))
    part.rename(path)


def calls(home):
    """Each call since the last question, as (program, arguments, working folder)."""
    path = home / "agents/calls"
    if not path.exists():
        return []
    lines = [tuple(json.loads(line)) for line in path.read_text().splitlines()]
    path.unlink()
    return lines


def claude(args, known):
    if args == ["--version"]:
        return 0, "2.1.354 (Claude Code)", ""
    if args == ["auth", "status"]:
        if known["signed"] == "broken":
            return 1, "", f"The account {EMAIL} has a problem"
        method = {"plan": "claude.ai", "api_key": "api_key", "provider": "third_party"}.get(known["signed"], "none")
        person = {"email": EMAIL, "orgName": "Private Example", "subscriptionType": "max"} if known["signed"] else {}
        return int(not known["signed"]), json.dumps({"loggedIn": bool(known["signed"]), "authMethod": method, **person}, indent=2), ""
    if args == ["mcp", "get", "needhound"]:
        if not (entry := known["entry"]):
            return 1, "", 'No MCP server named "needhound". Run `claude mcp add` to add one.'
        scope = entry.get("scope", "User config (available in all your projects)")
        kind = (f"  Type: http\n  URL: {entry['http']}" if entry.get("http") else
                f"  Type: stdio\n  Command: {entry['command']}\n  Args: {' '.join(entry['args'])}")
        return 0, (f"needhound:\n  Scope: {scope}\n  Status: - Not checked (folder not trusted; run `claude` here)\n"
                   f"{kind}\n\nTo remove this server, run: claude mcp remove needhound -s user"), ""
    if args[:6] == ["mcp", "add", "--scope", "user", "needhound", "--"]:
        if known["entry"]:
            return 1, "", "MCP server needhound already exists in user config"
        known["entry"] = {"command": args[6], "args": args[7:]}
        return 0, f"Added stdio MCP server needhound with command: {' '.join(args[6:])} to user config", ""
    if args == ["mcp", "remove", "--scope", "user", "needhound"]:
        if not known["entry"]:
            return 1, "", 'No MCP server named "needhound" in user scope'
        known["entry"] = None
        return 0, "Removed MCP server needhound from user config", ""
    return 1, "", f"error: unknown command '{' '.join(args)}'"


def codex(args, known):
    if args == ["--version"]:
        return 0, "codex-cli 0.179.0", ""
    if args == ["login", "status"]:
        return {None: (1, "", "Not logged in"), "plan": (0, "", "Logged in using ChatGPT"),
                "api_key": (0, "", f"API key configured - {SECRET}***end\nAuthentication is checked when you send a request."),
                "provider": (0, "", "Logged in using Amazon Bedrock API key"),
                "broken": (1, "", f"Error checking login status: {EMAIL}")}[known["signed"]]
    if args == ["mcp", "get", "needhound", "--json"]:
        if not (entry := known["entry"]):
            return 1, "", "Error: No MCP server named 'needhound' found."
        transport = ({"type": "streamable_http", "url": entry["http"]} if entry.get("http") else
                     {"type": "stdio", "command": entry["command"], "args": entry["args"], "env": None, "cwd": None})
        return 0, json.dumps({"name": "needhound", "enabled": not entry.get("off"), "transport": transport}, indent=2), ""
    if args[:4] == ["mcp", "add", "needhound", "--"]:
        known["entry"] = {"command": args[4], "args": args[5:]}
        return 0, "Added global MCP server 'needhound'.", ""
    if args == ["mcp", "remove", "needhound"]:
        gone, known["entry"] = known["entry"], None
        return 0, "Removed global MCP server 'needhound'." if gone else "No MCP server named 'needhound' found.", ""
    return 2, "", f"error: unrecognized subcommand '{' '.join(args)}'"


def main():
    import os
    import time

    name, args, home = Path(sys.argv[0]).name, sys.argv[1:], Path(sys.argv[0]).resolve().parent.parent
    with open(home / "agents/calls", "a") as log:
        log.write(json.dumps([name, args, os.getcwd()]) + "\n")
    known = order(home, name)
    word = args[1] if args[:1] == ["mcp"] else "status" if len(args) > 1 else "version"
    time.sleep(known["slow"].get(word, 0))
    if message := known["fail"].get(word):
        code, output, error = 1, "", message
    else:
        before = json.dumps(known)
        code, output, error = {"claude": claude, "codex": codex}[name](args, known)
        if json.dumps(known) != before:
            change(home, name, entry=known["entry"])
    print(output, end="\n" if output else "")
    print(error, end="\n" if error else "", file=sys.stderr)
    sys.exit(code)


if __name__ == "__main__":
    main()

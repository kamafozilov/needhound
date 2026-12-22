"""Build the archive for this computer, Linux x86-64 or macOS arm64: python3 packaging/build.py

It writes needhound-VERSION-SYSTEM.tar.gz and its SHA-256 file to target/. Nothing is signed or uploaded.
"""

import gzip
import hashlib
import io
import json
import os
import platform
import subprocess
import tarfile
from pathlib import Path

SYSTEMS = {
    ("Linux", "x86_64"): ("x86_64-unknown-linux-gnu", "linux-x86_64"),
    ("Darwin", "arm64"): ("aarch64-apple-darwin", "macos-arm64"),
}


def run(tool, *args, env=None):
    return subprocess.check_output([tool, "+stable", *args], text=True, env=env).strip()


def notices(packages):
    yield "Locked dependencies, including build and test tools. Bundled SQLite is public domain."
    for package in sorted(packages, key=lambda p: p["id"]):
        if package["name"] == "needhound":
            continue
        yield f'{package["name"]} {package["version"]} ({package["license"]})'
        directory = Path(package["manifest_path"]).parent
        files = sorted(p for p in directory.rglob("*") if p.name.lower().startswith(
            ("license", "copying", "copyright", "notice")))
        if not files:
            raise ValueError(f"No notices for {package['name']}")
        for path in files:
            yield str(path.relative_to(directory)) + "\n" + path.read_text()


if (platform.system(), platform.machine()) not in SYSTEMS:
    raise SystemExit("Build on Linux x86-64 or macOS arm64")
triple, system = SYSTEMS[platform.system(), platform.machine()]
if f"host: {triple}" not in run("rustc", "-vV").splitlines():
    raise SystemExit(f"Use a Rust toolchain for {triple}")
metadata = json.loads(run("cargo", "metadata", "--locked", "--format-version=1",
                          "--filter-platform", triple))
target = Path(metadata["target_directory"])
registry = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")).resolve()
maps = [f"{Path.cwd()}=.", f"{registry}=/cargo"]
if any(c.isspace() for path in maps for c in path):
    raise SystemExit("Use build and Cargo paths without whitespace")
flags = " ".join(f"--remap-path-prefix={path}" for path in maps)
cflags = " ".join(f"-ffile-prefix-map={path}" for path in maps)
build = run("cargo", "build", "--release", "--locked", "--message-format=json-render-diagnostics",
            env={**os.environ, "RUSTFLAGS": flags, "CFLAGS": cflags})
[binary] = [Path(item["executable"]) for item in map(json.loads, build.splitlines())
            if item.get("executable")]
if binary != target / "release/needhound":
    raise SystemExit("Use the native target")
version = next(p["version"] for p in metadata["packages"] if p["name"] == "needhound")
if subprocess.check_output([binary, "--version"], text=True).strip() != f"needhound {version}":
    raise SystemExit("Unexpected binary version")
name = f"needhound-{version}-{system}"
archive = target / f"{name}.tar.gz"
rust = Path(run("rustc", "--print", "sysroot")) / "share/doc/rust"
files = {
    "needhound": binary.read_bytes(),
    "manage.sh": Path("packaging/manage.sh").read_bytes(),
    "INSTALL.md": Path("docs/install.md").read_bytes(),
    "LICENSE": Path("LICENSE").read_bytes(),
    **{path.name: path.read_bytes() for path in sorted(Path("web").glob("*/*.txt"))},
    "third-party.txt": "\n\n".join(notices(metadata["packages"])).encode(),
    "COPYRIGHT-library.html": (rust / "COPYRIGHT-library.html").read_bytes(),
}
if any(os.fsencode(p) in files["needhound"] for p in [Path.cwd(), registry, Path.home(), target]):
    raise SystemExit("Unexpected build path in executable")
with archive.open("wb") as out, gzip.GzipFile(filename="", fileobj=out, mode="wb", mtime=0) as stream:
    with tarfile.open(mode="w", fileobj=stream) as tar:
        for filename, data in files.items():
            info = tarfile.TarInfo(f"{name}/{filename}")
            info.size = len(data)
            info.mode = 0o755 if filename == "needhound" else 0o644
            tar.addfile(info, io.BytesIO(data))

digest = hashlib.sha256(archive.read_bytes()).hexdigest()
archive.with_suffix(".gz.sha256").write_text(f"{digest}  {archive.name}\n")
print(f"{archive}  {digest}")

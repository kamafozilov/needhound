import json, subprocess, sys, time
from pathlib import Path
shots = Path(sys.argv[1]); shots.mkdir(parents=True, exist_ok=True)
h = str(shots.parent / "helper")
subprocess.check_call(["/usr/bin/swiftc", "tests/macos_desktop.swift", "-o", h])
d = lambda *a: subprocess.run([h, *a], capture_output=True, text=True).stdout.strip()
subprocess.check_call(["/usr/bin/open", "https://127.0.0.1:1/"]); time.sleep(12)
pick = '''try
    return POSIX path of (choose folder with prompt "Choose a project to review in NeedHound")
on error number -128
    return ""
end try'''
kit = '''use framework "AppKit"
use scripting additions
set picker to current application's NSApplication's sharedApplication()
picker's setActivationPolicy:%d
picker's activateIgnoringOtherApps:true
'''
for name, text in {"plain": pick, "activate": "activate\n" + pick, "accessory": kit % 1 + pick, "regular": kit % 0 + pick,
                   "accessory-delay": kit % 1 + "delay 0.2\npicker's activateIgnoringOtherApps:true\n" + pick,
                   "click": pick}.items():
    p = subprocess.Popen(["/usr/bin/osascript", "-e", text], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, start_new_session=True)
    time.sleep(5)
    print(name, "pid", p.pid, "front", d("front"), [r for r in json.loads(d("windows")) if r[0] == "osascript"], flush=True)
    if name == "click":
        d("click"); time.sleep(1); print(" after click front", d("front"))
    subprocess.run(["/usr/sbin/screencapture", "-x", str(shots / (name + ".png"))])
    d("escape"); time.sleep(2)
    print(" escape closed:", p.poll())
    if p.poll() is None: p.kill()
    print(" ", p.communicate(), flush=True)

import json, subprocess, sys, time
from pathlib import Path
shots = Path(sys.argv[1]); shots.mkdir(parents=True, exist_ok=True)
h = str(shots.parent / "helper"); ax = str(shots.parent / "ax")
subprocess.check_call(["/usr/bin/swiftc", "tests/macos_desktop.swift", "-o", h])
subprocess.check_call(["/usr/bin/swiftc", "tests/ax.swift", "-o", ax])
def sh(*a):
    try: return subprocess.run(a, capture_output=True, text=True, timeout=25).stdout.strip()
    except subprocess.TimeoutExpired: return "TIMEOUT"
subprocess.check_call(["/usr/bin/open", "https://127.0.0.1:1/"]); time.sleep(12)
ask = '''try
    return POSIX path of (choose folder with prompt "Choose a project to review in NeedHound")
on error number -128
    return ""
end try'''
use = '''use framework "AppKit"
use scripting additions
'''
app = "set picker to current application's NSApplication's sharedApplication()\n"
policy = "picker's setActivationPolicy:1\n"
act = "picker's activateIgnoringOtherApps:true\n"
panel = '''set panel to current application's NSOpenPanel's openPanel()
panel's setCanChooseFiles:false
panel's setCanChooseDirectories:true
panel's setMessage:"Choose a project to review in NeedHound"
if (panel's runModal()) as integer is 1 then return (panel's |URL|()'s |path|()) as text
return ""'''
variants = {
    "plain": ask,
    "current": use + app + policy + act + ask,
    "finish": use + app + policy + "picker's finishLaunching()\n" + act + ask,
    "policy-only": use + app + policy + ask,
    "panel": use + app + policy + act + panel,
    "panel-finish": use + app + policy + "picker's finishLaunching()\n" + act + panel,
}
for round in (1, 2):
    for name, text in variants.items():
        p = subprocess.Popen(["/usr/bin/osascript", "-e", text], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, start_new_session=True)
        time.sleep(5)
        rows = [r for r in json.loads(sh(h, "windows")) if r[1] == p.pid]
        print("==", round, name, "FRONT" if sh(h, "front") == str(p.pid) else "behind", rows, flush=True)
        print("   ax", sh(ax, str(p.pid)).replace("\n", " | ")[:300])
        subprocess.run(["/usr/sbin/screencapture", "-x", str(shots / f"{name}-{round}.png")])
        sh(h, "escape"); time.sleep(2)
        print("   escape closed:", p.poll())
        if p.poll() is None: p.kill()
        print("  ", p.communicate(), flush=True)

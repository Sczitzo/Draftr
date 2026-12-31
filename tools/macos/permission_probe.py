"""TEMPORARY: which macOS call notices a permission change while an app is open. Only for GitHub's throwaway Macs."""
import os, plistlib, subprocess, sys, time
from pathlib import Path

if os.environ.get("GITHUB_ACTIONS") != "true" or sys.platform != "darwin":
    raise SystemExit("Only for GitHub's Macs.")
ID = "com.example.permission-probe"
SYSTEM = "/Library/Application Support/com.apple.TCC/TCC.db"
work = Path("probe").resolve()
app = work / "Probe.app"
(app / "Contents/MacOS").mkdir(parents=True)
LOG = work / "log.txt"
(app / "Contents/Info.plist").write_bytes(plistlib.dumps(dict(
    CFBundleIdentifier=ID, CFBundleExecutable="probe", CFBundleName="Probe", CFBundlePackageType="APPL", LSUIElement=True)))
(work / "probe.swift").write_text('''import Cocoa
import ApplicationServices
freopen(CommandLine.arguments[1], "a", stdout)
setvbuf(stdout, nil, _IOLBF, 0)
func tap(_ options: CGEventTapOptions, _ mask: CGEventMask) -> Bool {
    guard let port = CGEvent.tapCreate(tap: .cgSessionEventTap, place: .tailAppendEventTap, options: options,
        eventsOfInterest: mask, callback: { _, _, e, _ in Unmanaged.passUnretained(e) }, userInfo: nil) else { return false }
    CGEvent.tapEnable(tap: port, enable: false)
    CFMachPortInvalidate(port)
    return true
}
func ask() -> Int32 {
    var value: CFTypeRef?
    return AXUIElementCopyAttributeValue(AXUIElementCreateSystemWide(), kAXFocusedApplicationAttribute as CFString, &value).rawValue
}
let keys = CGEventMask(1 << CGEventType.keyDown.rawValue)
let kept = CommandLine.arguments.contains("keep") ? CGEvent.tapCreate(tap: .cgSessionEventTap, place: .headInsertEventTap,
    options: .listenOnly, eventsOfInterest: keys, callback: { _, _, e, _ in Unmanaged.passUnretained(e) }, userInfo: nil) : nil
Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { _ in
    let start = Date()
    let post = CGPreflightPostEventAccess(), listen = CGPreflightListenEventAccess()
    let ms = Int(Date().timeIntervalSince(start) * 1000)
    print(Int(Date().timeIntervalSince1970), "AXIsProcessTrusted", AXIsProcessTrusted(), "| CGPreflightPost", post, "| CGPreflightListen", listen,
          "| active tap", tap(.defaultTap, keys), "| listen tap", tap(.listenOnly, keys), "| AX call", ask(), "| ms", ms)
    fflush(stdout)
}
NSApplication.shared.run()
''')
subprocess.run(["swiftc", "-O", str(work / "probe.swift"), "-o", str(app / "Contents/MacOS/probe")], check=True)
subprocess.run(["codesign", "--force", "--sign", "-", str(app)], check=True)
subprocess.run(["sw_vers"])


def sql(text):
    subprocess.run(["sudo", "sqlite3", SYSTEM, text], check=True)


def allow(value):
    sql(f"DELETE FROM access WHERE service='kTCCServiceAccessibility' AND client='{ID}';")
    sql("INSERT INTO access (service,client,client_type,auth_value,auth_reason,auth_version,"
        "indirect_object_identifier_type,indirect_object_identifier,flags,last_modified) VALUES "
        f"('kTCCServiceAccessibility','{ID}',0,{value},4,1,0,'UNUSED',0,{int(time.time())});")
    subprocess.run(["sudo", "killall", "tccd"])


def step(name, action=None):
    if action:
        action()
    before = len(LOG.read_text().splitlines()) if LOG.exists() else 0
    time.sleep(4)
    lines = LOG.read_text().splitlines()[before:] if LOG.exists() else []
    print(f"== {name}")
    for line in lines[-2:] or ["(nothing written)"]:
        print("  ", line)


def tell():
    subprocess.run(["notifyutil", "-p", "com.apple.tcc.access.changed"])


def reset():
    subprocess.run(["sudo", "tccutil", "reset", "Accessibility", ID], check=True)


def run(*more):
    subprocess.run(["open", "-n", str(app), "--args", str(LOG), *more], check=True)
    time.sleep(3)


if sys.argv[1] == "fresh":
    run()
    step("started without it")
    step("allowed in the list", lambda: allow(2))
    step("macOS told about it", tell)
    step("removed with Apple's tool", reset)
    step("allowed again", lambda: allow(2))
    step("switched off in the list", lambda: allow(0))
else:
    allow(2)
    time.sleep(2)
    run("keep")
    step("NEW START, allowed from the start, with a key listener kept open")
    step("removed with Apple's tool", reset)
    step("allowed again", lambda: allow(2))
    step("switched off in the list", lambda: allow(0))
    step("macOS told about it", tell)
subprocess.run("ps ax -o comm | grep -E 'universalAccessAuthWarn|UserNotificationCenter' | grep -v grep", shell=True)
subprocess.run(["killall", "probe"])

"""TEMPORARY: what a key listener notices, and what makes macOS ask. Only for GitHub's throwaway Macs."""
import os, plistlib, subprocess, sys, time
from pathlib import Path

if os.environ.get("GITHUB_ACTIONS") != "true" or sys.platform != "darwin":
    raise SystemExit("Only for GitHub's Macs.")
SYSTEM = "/Library/Application Support/com.apple.TCC/TCC.db"
WARN = ("universalAccessAuthWarn", "UserNotificationCenter")
work = Path("probe").resolve()
work.mkdir()
(work / "probe.swift").write_text('''import Cocoa
import ApplicationServices
freopen(CommandLine.arguments[1], "a", stdout)
let mode = CommandLine.arguments[2]
let keys = CGEventMask(1 << CGEventType.keyDown.rawValue)
func make(_ options: CGEventTapOptions) -> CFMachPort? {
    CGEvent.tapCreate(tap: .cgSessionEventTap, place: .headInsertEventTap, options: options, eventsOfInterest: keys,
        callback: { _, _, e, _ in Unmanaged.passUnretained(e) }, userInfo: nil)
}
func works(_ options: CGEventTapOptions) -> Bool {
    guard let port = make(options) else { return false }
    CGEvent.tapEnable(tap: port, enable: false)
    CFMachPortInvalidate(port)
    return true
}
var kept: CFMachPort? = nil
if mode == "kept", let port = make(.listenOnly) {
    kept = port
    CFRunLoopAddSource(CFRunLoopGetMain(), CFMachPortCreateRunLoopSource(nil, port, 0), .commonModes)
    CGEvent.tapEnable(tap: port, enable: true)
}
Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { _ in
    switch mode {
    case "active": print("active tap", works(.defaultTap))
    case "listen": print("listen tap", works(.listenOnly))
    case "ax":
        var value: CFTypeRef?
        print("AX call", AXUIElementCopyAttributeValue(AXUIElementCreateSystemWide(), kAXFocusedApplicationAttribute as CFString, &value).rawValue)
    case "kept":
        guard let port = kept else { print("no listener"); break }
        let on = CGEvent.tapIsEnabled(tap: port), valid = CFMachPortIsValid(port)
        if !on { CGEvent.tapEnable(tap: port, enable: true) }
        print("AXIsProcessTrusted", AXIsProcessTrusted(), "| listener on", on, "valid", valid, "| on after a try", CGEvent.tapIsEnabled(tap: port), "| a new one works", works(.listenOnly))
    default: print("AXIsProcessTrusted", AXIsProcessTrusted())
    }
    fflush(stdout)
}
NSApplication.shared.run()
''')
subprocess.run(["swiftc", "-O", str(work / "probe.swift"), "-o", str(work / "probe")], check=True)
(work / "tell.swift").write_text('''import Foundation
DistributedNotificationCenter.default().postNotificationName(.init("com.apple.accessibility.api"), object: nil, userInfo: nil, deliverImmediately: true)
Thread.sleep(forTimeInterval: 0.5)
''')
subprocess.run(["swiftc", str(work / "tell.swift"), "-o", str(work / "tell")], check=True)
subprocess.run(["sw_vers", "-productVersion"])


class Probe:
    def __init__(self, mode):
        self.id, self.log = f"com.example.probe-{mode}", work / f"{mode}.txt"
        self.mode, self.app = mode, work / f"{mode}.app"
        (self.app / "Contents/MacOS").mkdir(parents=True)
        (self.app / "Contents/Info.plist").write_bytes(plistlib.dumps(dict(CFBundleIdentifier=self.id, CFBundleExecutable=mode,
            CFBundleName=mode, CFBundlePackageType="APPL", LSUIElement=True)))
        subprocess.run(["cp", str(work / "probe"), str(self.app / "Contents/MacOS" / mode)], check=True)
        subprocess.run(["codesign", "--force", "--sign", "-", str(self.app)], check=True, capture_output=True)

    def allow(self):
        subprocess.run(["sudo", "sqlite3", SYSTEM, f"DELETE FROM access WHERE client='{self.id}';"
            "INSERT INTO access (service,client,client_type,auth_value,auth_reason,auth_version,"
            "indirect_object_identifier_type,indirect_object_identifier,flags,last_modified) VALUES "
            f"('kTCCServiceAccessibility','{self.id}',0,2,4,1,0,'UNUSED',0,{int(time.time())});"], check=True)
        subprocess.run(["sudo", "killall", "tccd"])

    def start(self):
        subprocess.run(["open", "-n", str(self.app), "--args", str(self.log), self.mode], check=True)

    def look(self, name, wait=4):
        time.sleep(wait)
        print(f"== {self.mode}: {name}")
        for line in (self.log.read_text().splitlines() if self.log.exists() else ["(nothing written)"])[-1:]:
            print("  ", line)

    def stop(self):
        subprocess.run(["killall", self.mode])


def told():
    subprocess.run(["notifyutil", "-p", "com.apple.tcc.access.changed"])


for mode in ("active", "listen", "ax"):
    p = Probe(mode)
    p.start(); p.look("without permission", 6)
    print("   macOS asks:", [n for n in WARN if subprocess.run(["pgrep", "-x", n], capture_output=True).returncode == 0])
    p.stop()
    for n in WARN:
        subprocess.run(["killall", n], capture_output=True)
    time.sleep(1)

k = Probe("kept"); k.allow(); time.sleep(1); k.start(); k.look("allowed from the start", 5)
subprocess.run(["sudo", "tccutil", "reset", "Accessibility", k.id], check=True, capture_output=True); k.look("removed with Apple's tool")
print("   macOS asks:", [n for n in WARN if subprocess.run(["pgrep", "-x", n], capture_output=True).returncode == 0])
k.allow(); told(); k.look("allowed again")
k.stop()

g = Probe("trust"); g.start(); g.look("without permission")
g.allow(); told(); g.look("allowed")
subprocess.run([str(work / "tell")]); g.look("and accessibility told")
g.stop()

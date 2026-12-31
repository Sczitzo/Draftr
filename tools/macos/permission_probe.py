"""TEMPORARY: what a new process and an open app are told about hearing and pressing keys. Only for GitHub's throwaway Macs."""
import os, plistlib, subprocess, sys, time
from pathlib import Path

if os.environ.get("GITHUB_ACTIONS") != "true" or sys.platform != "darwin":
    raise SystemExit("Only for GitHub's Macs.")
SYSTEM = "/Library/Application Support/com.apple.TCC/TCC.db"
AX, LISTEN, POST = "kTCCServiceAccessibility", "kTCCServiceListenEvent", "kTCCServicePostEvent"
ID = "com.example.probe"
work = Path("probe").resolve(); work.mkdir()
(work / "probe.swift").write_text('''import Cocoa
import ApplicationServices
func say(_ which: String) -> String {
    var out: [String] = []
    if which.contains("a") { out.append("ax \\(AXIsProcessTrusted() ? 1 : 0)") }
    if which.contains("h") { out.append("hear \\(CGPreflightListenEventAccess() ? 1 : 0)") }
    if which.contains("p") { out.append("press \\(CGPreflightPostEventAccess() ? 1 : 0)") }
    return out.joined(separator: " ")
}
let args = CommandLine.arguments
if args[1] == "--fresh" { print(say(args[2]), terminator: ""); exit(0) }
freopen(args[1], "a", stdout)
let mode = args[2]
var heard = 0, port: CFMachPort? = nil
var told = 0
CFNotificationCenterAddObserver(CFNotificationCenterGetDarwinNotifyCenter(), nil, { _, _, _, _, _ in told += 1 },
    "com.apple.tcc.access.changed" as CFString, nil, .deliverImmediately)
func fresh(_ which: String) -> String {
    let p = Process(), pipe = Pipe()
    p.executableURL = Bundle.main.executableURL; p.arguments = ["--fresh", which]; p.standardOutput = pipe
    try! p.run(); let d = pipe.fileHandleForReading.readDataToEndOfFile(); p.waitUntilExit()
    return String(decoding: d, as: UTF8.self)
}
Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { _ in
    if mode.hasPrefix("in-") { print("in the app:", say(String(mode.dropFirst(3)))) }
    if mode.hasPrefix("new-") { print("new process:", fresh(String(mode.dropFirst(4))), "| macOS announced", told, "changes") }
    if mode == "press" {
        if port == nil, fresh("ahp") == "ax 1 hear 1 press 1" {
            port = CGEvent.tapCreate(tap: .cgSessionEventTap, place: .headInsertEventTap, options: .listenOnly, eventsOfInterest: CGEventMask(1 << CGEventType.keyDown.rawValue),
                callback: { _, _, e, _ in if e.getIntegerValueField(.keyboardEventKeycode) == 80 { heard += 1 }; return Unmanaged.passUnretained(e) }, userInfo: nil)
            if let port { CFRunLoopAddSource(CFRunLoopGetMain(), CFMachPortCreateRunLoopSource(nil, port, 0), .commonModes); CGEvent.tapEnable(tap: port, enable: true) }
        }
        if port != nil { for down in [true, false] { CGEvent(keyboardEventSource: nil, virtualKey: 80, keyDown: down)?.post(tap: .cghidEventTap) } }
        print("app itself says", say("ahp"), "| listener", port != nil, "| own key presses that arrived", heard)
    }
    fflush(stdout)
}
NSApplication.shared.run()
''')
subprocess.run(["swiftc", "-O", str(work / "probe.swift"), "-o", str(work / "bin")], check=True)
app = work / "Probe.app"; (app / "Contents/MacOS").mkdir(parents=True)
(app / "Contents/Info.plist").write_bytes(plistlib.dumps(dict(CFBundleIdentifier=ID, CFBundleExecutable="probe", CFBundleName="Probe", CFBundlePackageType="APPL", LSUIElement=True)))
subprocess.run(["cp", str(work / "bin"), str(app / "Contents/MacOS/probe")], check=True)
subprocess.run(["codesign", "--force", "--sign", "-", str(app)], check=True, capture_output=True)
rule = next(l.split("=> ")[1] for l in subprocess.run(["codesign", "-d", "-r-", str(app)], capture_output=True, text=True).stdout.splitlines() if "designated" in l)


def blob(text):
    subprocess.run(["csreq", "-r-", "-b", str(work / "r")], input=text.encode(), check=True)
    return (work / "r").read_bytes().hex()


NEW, OLD = blob(rule), blob('cdhash H"111b82c67111116acf8f1c876ee3c3522c506173"')
log = work / "log.txt"


def entries(told=True, **want):
    text = f"DELETE FROM access WHERE client='{ID}';"
    for service, (value, req) in want.items():
        text += ("INSERT INTO access (service,client,client_type,auth_value,auth_reason,auth_version,csreq,indirect_object_identifier_type,"
                 f"indirect_object_identifier,flags,last_modified) VALUES ('{dict(ax=AX, hear=LISTEN, press=POST)[service]}','{ID}',0,{value},4,1,X'{req}',0,'UNUSED',0,{int(time.time())});")
    subprocess.run(["sudo", "sqlite3", SYSTEM, text], check=True); subprocess.run(["sudo", "killall", "tccd"]); time.sleep(1)
    if told:
        subprocess.run(["notifyutil", "-p", "com.apple.tcc.access.changed"])


def start(*how):
    log.unlink(missing_ok=True)
    subprocess.run(["open", "-n", str(app), "--args", str(log), *how], check=True)


def look(name, wait=3):
    time.sleep(wait)
    print(f"== {name}\n   {log.read_text().splitlines()[-1] if log.exists() and log.read_text() else '(nothing)'}")
    seen = [n for n in ("universalAccessAuthWarn", "UserNotificationCenter") if subprocess.run(["pgrep", "-x", n], capture_output=True).returncode == 0]
    if seen:
        print("   macOS asks:", seen)
    for n in seen:
        subprocess.run(["killall", n])


def stop():
    subprocess.run(["killall", "probe"]); time.sleep(0.5)


good, stale, off = (2, NEW), (2, OLD), (0, NEW)
for mode in ("new-a", "new-h", "new-p", "in-a", "in-h", "in-p", "new-ahp"):
    entries(); start(mode); look(f"nothing allowed: {mode}", 2.5); stop()
entries(hear=good); start("new-ahp"); look("only hearing allowed", 2.5); stop()
entries(hear=stale, ax=stale); start("new-ahp"); look("both for the old version", 2.5); stop()
entries(ax=good); start("new-ahp"); look("allowed", 2.5)
subprocess.run(["sudo", "tccutil", "reset", "Accessibility", ID], check=True, capture_output=True); look("taken away by macOS's own tool", 2.5); stop()
entries(); start("press"); look("press: nothing allowed", 2.5); entries(told=False, ax=good); look("press: allowed while open", 4); stop()
entries(ax=good); start("press"); look("press: allowed from the start", 4); stop()

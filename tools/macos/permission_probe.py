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
func answers() -> String { "ax \\(AXIsProcessTrusted() ? 1 : 0) hear \\(CGPreflightListenEventAccess() ? 1 : 0) press \\(CGPreflightPostEventAccess() ? 1 : 0)" }
if CommandLine.arguments.contains("--fresh") { print(answers(), terminator: ""); exit(0) }
freopen(CommandLine.arguments[1], "a", stdout)
func works(_ options: CGEventTapOptions) -> Int {
    guard let port = CGEvent.tapCreate(tap: .cgSessionEventTap, place: .headInsertEventTap, options: options,
        eventsOfInterest: CGEventMask(1 << CGEventType.keyDown.rawValue), callback: { _, _, e, _ in Unmanaged.passUnretained(e) }, userInfo: nil) else { return 0 }
    CGEvent.tapEnable(tap: port, enable: false); CFMachPortInvalidate(port); return 1
}
func fresh() -> String {
    let p = Process(), pipe = Pipe(), t = Date()
    p.executableURL = Bundle.main.executableURL; p.arguments = ["--fresh"]; p.standardOutput = pipe
    try! p.run(); let d = pipe.fileHandleForReading.readDataToEndOfFile(); p.waitUntilExit()
    return String(decoding: d, as: UTF8.self) + " in \\(Int(Date().timeIntervalSince(t) * 1000)) ms"
}
let tap = CommandLine.arguments.contains("tap"), ask = CommandLine.arguments.contains("ask")
if ask { print("request says", CGRequestListenEventAccess()) }
Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { _ in
    print("open app: \\(answers())\\(tap ? " listener \\(works(.listenOnly))" : "") | new process: \\(fresh())"); fflush(stdout)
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
entries(); start(); look("nothing allowed, no listener opened"); entries(ax=good); look("allowed while open"); stop()
entries(ax=good); start("tap"); look("page one allowed"); entries(ax=good, hear=off); look("hearing turned off while open"); entries(ax=good, hear=good); look("and on again")
entries(hear=good); look("page one removed, hearing stays"); entries(); look("both removed"); stop()
entries(ax=good, hear=stale); start("tap"); look("page one right, hearing for the old version"); entries(ax=good, hear=good); look("fixed while open"); stop()
for name, want in dict(nothing={}, page_one=dict(ax=good), off=dict(ax=good, hear=off), old=dict(ax=good, hear=stale)).items():
    entries(**want); start("ask"); look(f"asking for hearing with: {name}")
    print("   request:", log.read_text().splitlines()[0])
    print("   entry now:", subprocess.run(["sudo", "sqlite3", SYSTEM, f"SELECT service, auth_value, auth_reason FROM access WHERE client='{ID}'"], capture_output=True, text=True).stdout.split()); stop()

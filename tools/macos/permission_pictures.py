"""TEMPORARY: what Draftr shows for each macOS permission answer. Only for GitHub's throwaway Macs."""
import base64, json, os, signal, subprocess, sys, time
from pathlib import Path

if os.environ.get("GITHUB_ACTIONS") != "true" or sys.platform != "darwin":
    raise SystemExit("Only for GitHub's Macs.")
sys.path.insert(0, str(Path(__file__).parent))
import try_packaged_app as app

APP_ID = "com.sczitzo.draftr"
USER = Path.home() / "Library/Application Support/com.apple.TCC/TCC.db"
SYSTEM = Path("/Library/Application Support/com.apple.TCC/TCC.db")
MIC, KEYS = "kTCCServiceMicrophone", "kTCCServiceAccessibility"
shots = Path("pictures")
shots.mkdir(exist_ok=True)

WINDOWS = shots / "windows.swift"
WINDOWS.write_text('''import CoreGraphics
let all = CGWindowListCopyWindowInfo([.optionAll, .excludeDesktopElements], kCGNullWindowID) as! [[String: Any]]
for w in all {
    let owner = w["kCGWindowOwnerName"] as? String ?? "?"
    if ["Draftr", "UserNotificationCenter", "universalAccessAuthWarn"].contains(owner) {
        let b = w["kCGWindowBounds"] as? [String: Any] ?? [:]
        print(owner, "layer", w["kCGWindowLayer"] ?? "", "on screen", w["kCGWindowIsOnscreen"] ?? 0, "size", b["Width"] ?? "", b["Height"] ?? "")
    }
}
''')
READER = shots / "windows"
app.run("swiftc", "-O", WINDOWS, "-o", READER, timeout=180)


def sql(db, text):
    done = subprocess.run(["sudo", "sqlite3", str(db), text], capture_output=True, text=True)
    return f"{done.stdout.strip()} {done.stderr.strip()}".strip()


def answer(service, value):
    db = USER if service == MIC else SYSTEM
    sql(db, f"DELETE FROM access WHERE service='{service}' AND client='{APP_ID}';")
    if value is not None:
        sql(db, "INSERT INTO access (service,client,client_type,auth_value,auth_reason,auth_version,"
                "indirect_object_identifier_type,indirect_object_identifier,flags,last_modified) VALUES "
                f"('{service}','{APP_ID}',0,{value},4,1,0,'UNUSED',0,{int(time.time())});")


def reload():
    subprocess.run(["sudo", "killall", "tccd"])
    time.sleep(2)


def dismiss():
    for name in ("UserNotificationCenter", "universalAccessAuthWarn"):
        subprocess.run(["killall", name], capture_output=True)
    time.sleep(3)


def look(name):
    subprocess.run(["screencapture", "-x", str(shots / f"{name}.png")], timeout=60)
    print(f"== {name}: pid {app.running()}")
    print(subprocess.run([str(READER)], capture_output=True, text=True).stdout.rstrip())
    for db, service in ((USER, MIC), (SYSTEM, KEYS)):
        print(f"  {service}: {sql(db, f'''SELECT auth_value,auth_reason FROM access WHERE service='{service}' AND client='{APP_ID}';''') or 'no answer'}")


def waiting_on(name):
    """The main thread's calls, to see what the window waits for."""
    for pid in app.running():
        out = shots / f"{name}.sample.txt"
        subprocess.run(["sudo", "sample", str(pid), "2", "-file", str(out)], capture_output=True, timeout=60)
        text = out.read_text(errors="replace") if out.exists() else ""
        start = text.find("Call graph:")
        block = text[start:].splitlines()[1:]
        ends = [i for i, line in enumerate(block) if "Thread_" in line]
        block = block[:ends[1]] if len(ends) > 1 else block
        print(f"-- main thread, {name}")
        print("\n".join(line[:200] for line in block[:90]))


def start():
    subprocess.run(["open", str(app.APP)])
    time.sleep(12)


def stop():
    for pid in app.running():
        os.kill(pid, signal.SIGTERM)
    for _ in range(40):
        if not app.running():
            return
        time.sleep(0.25)
    print("did not quit")


app.install(sys.argv[2])
app.DATA.mkdir(parents=True, exist_ok=True)
(app.DATA / "settings.json").write_text(json.dumps(dict(
    first_launch_pending=False, privacy_notice_pending=False, speech_setup_declined=True, mode_chosen=True)))

case = sys.argv[1]
if case == "again":
    # What the first check did: a second start while macOS's question from the first one is still open.
    answer(MIC, None); answer(KEYS, None); reload(); start(); look("again-1-not-asked"); stop()
    answer(MIC, 0); reload(); start(); look("again-2-question-still-open"); waiting_on("again-2"); stop()
    dismiss(); start(); look("again-3-question-gone"); waiting_on("again-3")
else:
    mic, keys = {"refused": (0, None), "keys-missing": (2, None), "allowed": (2, 2)}[case]
    answer(MIC, mic); answer(KEYS, keys); reload(); start(); look(f"{case}-1"); waiting_on(case)
    dismiss(); look(f"{case}-2-questions-closed")
    if case == "allowed":
        answer(KEYS, None); reload(); time.sleep(5); look("allowed-3-taken-away")
        dismiss(); look("allowed-4-taken-away-closed")
        answer(KEYS, 2); reload(); time.sleep(5); look("allowed-5-given-back")

for picture in sorted(shots.glob("*.png")):
    small = picture.with_suffix(".jpg")
    subprocess.run(["sips", "-Z", "1100", "-s", "format", "jpeg", "-s", "formatOptions", "60", str(picture), "--out", str(small)],
                   check=True, stdout=subprocess.DEVNULL)
    text = base64.b64encode(small.read_bytes()).decode()
    print(f"PICTURE {picture.stem}")
    for i in range(0, len(text), 4000):
        print(f"DATA {text[i:i + 4000]}")
    print("END")

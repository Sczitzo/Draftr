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
QUESTIONS = ("UserNotificationCenter", "universalAccessAuthWarn")
shots = Path("pictures").resolve()
shots.mkdir(exist_ok=True)


def swift(name, code):
    (shots / f"{name}.swift").write_text(code)
    app.run("swiftc", "-O", shots / f"{name}.swift", "-o", shots / name, timeout=180)
    return str(shots / name)


# The windows a person can see, and what System Settings says to open apps after a change.
SEEN = swift("windows", '''import CoreGraphics
for w in CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as! [[String: Any]] {
    let owner = w["kCGWindowOwnerName"] as? String ?? "?"
    if ["Draftr", "UserNotificationCenter", "universalAccessAuthWarn"].contains(owner) { print(owner, terminator: "; ") }
}
''')
TELL = swift("tell", '''import Foundation
DistributedNotificationCenter.default().postNotificationName(.init("com.apple.accessibility.api"), object: nil, userInfo: nil, deliverImmediately: true)
Thread.sleep(forTimeInterval: 0.5)
''')


def answer(service, value):
    db = USER if service == MIC else SYSTEM
    text = f"DELETE FROM access WHERE service='{service}' AND client='{APP_ID}';"
    if value is not None:
        text += ("INSERT INTO access (service,client,client_type,auth_value,auth_reason,auth_version,"
                 "indirect_object_identifier_type,indirect_object_identifier,flags,last_modified) VALUES "
                 f"('{service}','{APP_ID}',0,{value},4,1,0,'UNUSED',0,{int(time.time())});")
    subprocess.run(["sudo", "sqlite3", str(db), text], check=True)


def answers(mic, keys):
    answer(MIC, mic)
    answer(KEYS, keys)
    subprocess.run(["sudo", "killall", "tccd"])
    time.sleep(1)
    subprocess.run(["notifyutil", "-p", "com.apple.tcc.access.changed"])


def dismiss():
    for name in QUESTIONS:
        subprocess.run(["killall", name], capture_output=True)
    time.sleep(2)


def look(name):
    subprocess.run(["screencapture", "-x", str(shots / f"{name}.png")], timeout=60)
    seen = subprocess.run([SEEN], capture_output=True, text=True).stdout.strip()
    print(f"== {name}: pid {app.running()} on screen: {seen or 'nothing'}")


def start(seconds=9):
    subprocess.run(["open", str(app.APP)])
    time.sleep(seconds)


def stop():
    for pid in app.running():
        os.kill(pid, signal.SIGTERM)
    for _ in range(40):
        if not app.running():
            return
        time.sleep(0.25)
    print("did not quit")


def settings():
    app.DATA.mkdir(parents=True, exist_ok=True)
    path = app.DATA / "settings.json"
    found = json.loads(path.read_text()) if path.exists() else {}
    found.update(first_launch_pending=False, privacy_notice_pending=False, speech_setup_declined=True, mode_chosen=True,
                 last_seen_version="1.31.2", permission_notice_hidden=False)
    path.write_text(json.dumps(found))


crashes = app.crash_files()
app.install(sys.argv[1])
settings()
answers(2, 2); start(); look("1-all-allowed")
for turn in ("a", "b"):
    # Twice, because the listener has to come back before it can be taken away again.
    subprocess.run(["sudo", "tccutil", "reset", "Accessibility", APP_ID], check=True, capture_output=True)
    time.sleep(8); look(f"2{turn}-talk-key-taken-away-while-open")
    answers(2, 2); time.sleep(8); look(f"3{turn}-given-back-while-open")
stop()
settings(); answers(0, None); start(); dismiss(); look("4-microphone-refused"); stop()
settings(); answers(2, None); start(); dismiss(); look("5-talk-key-missing")
answers(2, 2); subprocess.run([TELL]); time.sleep(4); look("6-allowed-while-open"); stop()
# The old version asks, nobody answers, and the new version starts after it.
answers(None, None)
new = app.APP.with_name("Draftr-new.app")
app.APP.rename(new)
old = shots / "old.dmg"
app.download(app.OLD_URL, old, app.OLD_SHA256)
app.install(old); start(); look("7-old-version-asks"); stop()
app.shutil.rmtree(app.APP); new.rename(app.APP)
settings(); answers(None, None); start(); look("8-not-asked-old-question-open"); stop()
settings(); answers(0, None); start(); look("9-refused-old-question-open"); stop()
print("== crashes:", sorted(app.crash_files() - crashes) or "none")

for picture in sorted(shots.glob("*.png")):
    small = picture.with_suffix(".jpg")
    subprocess.run(["sips", "-Z", "1100", "-s", "format", "jpeg", "-s", "formatOptions", "60", str(picture), "--out", str(small)],
                   check=True, stdout=subprocess.DEVNULL)
    text = base64.b64encode(small.read_bytes()).decode()
    print(f"PICTURE {picture.stem}")
    for i in range(0, len(text), 4000):
        print(f"DATA {text[i:i + 4000]}")
    print("END")

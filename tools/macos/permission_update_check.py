"""TEMPORARY: what happens to the talk key permission when a new build replaces the old one. Only for GitHub's throwaway Macs."""
import base64, os, shutil, signal, subprocess, sys, tempfile, time, json
from pathlib import Path

if os.environ.get("GITHUB_ACTIONS") != "true" or sys.platform != "darwin":
    raise SystemExit("Only for GitHub's Macs.")
sys.path.insert(0, str(Path(__file__).parent))
import try_packaged_app as app

APP_ID = "com.sczitzo.draftr"
USER = Path.home() / "Library/Application Support/com.apple.TCC/TCC.db"
SYSTEM = Path("/Library/Application Support/com.apple.TCC/TCC.db")
MIC, KEYS = "kTCCServiceMicrophone", "kTCCServiceAccessibility"
shots = Path("pictures").resolve()
shots.mkdir(exist_ok=True)
sh = lambda *c, **k: subprocess.run([str(x) for x in c], capture_output=True, text=True, **k)


def requirement(path):
    text = sh("codesign", "-d", "-r-", path)
    line = next(l for l in (text.stdout + text.stderr).splitlines() if "designated =>" in l)
    rule = line.split("designated =>", 1)[1].strip()
    out = shots / "rule.bin"
    app.run("csreq", "-r-", "-b", out, input=rule.encode())
    return rule, out.read_bytes().hex()


def answer(service, value, rule):
    db = USER if service == MIC else SYSTEM
    blob = f"X'{rule}'" if rule else "NULL"
    subprocess.run(["sudo", "sqlite3", str(db), f"DELETE FROM access WHERE service='{service}' AND client='{APP_ID}';"
        "INSERT INTO access (service,client,client_type,auth_value,auth_reason,auth_version,csreq,"
        "indirect_object_identifier_type,indirect_object_identifier,flags,last_modified) VALUES "
        f"('{service}','{APP_ID}',0,{value},4,1,{blob},0,'UNUSED',0,{int(time.time())});"], check=True)


def stop():
    for pid in app.running():
        os.kill(pid, signal.SIGTERM)
    for _ in range(40):
        if not app.running():
            return
        time.sleep(0.25)


import try_signing as signing
work = Path(tempfile.mkdtemp())
key, number = signing.make_key(work / "key"); copy, other = signing.make_key(work / "copy")
RULES = {}
for name, k, dmg in (("a", key, sys.argv[1]), ("b", key, sys.argv[2]), ("copycat", copy, sys.argv[2])):
    signing.signed(k, dmg, work / f"{name}.dmg")
    app.install(work / f"{name}.dmg")
    RULES[name] = requirement(app.APP)
    print(name, app.app_version(), signing.installed(work / f"{name}.dmg")[0], RULES[name][0])
app.DATA.mkdir(parents=True, exist_ok=True)
LISTEN, POST = "kTCCServiceListenEvent", "kTCCServicePostEvent"

(shots / "taps.swift").write_text('''import CoreGraphics
var n: UInt32 = 0
CGGetEventTapList(0, nil, &n)
var list = [CGEventTapInformation](repeating: CGEventTapInformation(), count: Int(n))
CGGetEventTapList(n, &list, &n)
let pid = Int32(CommandLine.arguments[1])!
print(list.prefix(Int(n)).filter { $0.tappingProcess == pid && $0.enabled }.count)
''')
TAPS = shots / "taps"
app.run("swiftc", shots / "taps.swift", "-o", TAPS, timeout=180)
asks = lambda: [w for w in ("universalAccessAuthWarn", "UserNotificationCenter") if sh("pgrep", "-x", w).returncode == 0]


def permissions(**want):
    text = f"DELETE FROM access WHERE client='{APP_ID}';"
    for name, (value, rule) in want.items():
        text += ("INSERT INTO access (service,client,client_type,auth_value,auth_reason,auth_version,csreq,indirect_object_identifier_type,"
                 f"indirect_object_identifier,flags,last_modified) VALUES ('{dict(keys=KEYS, hear=LISTEN, press=POST)[name]}','{APP_ID}',0,{value},4,1,X'{rule}',0,'UNUSED',0,{int(time.time())});")
    subprocess.run(["sudo", "sqlite3", str(SYSTEM), text], check=True)
    answer(MIC, 2, None)
    subprocess.run(["sudo", "killall", "tccd"]); time.sleep(1)


def see(name, wait=9):
    time.sleep(wait)
    pid = app.running()
    print(f"== {name}\n   running {len(pid)}, listeners {sh(TAPS, pid[0]).stdout.strip() if pid else '-'}, macOS asks {asks()}")
    subprocess.run(["screencapture", "-x", str(shots / f"{name}.png")], timeout=60)
    for w in asks():
        subprocess.run(["killall", w])


def settings(**more):
    (app.DATA / "settings.json").write_text(json.dumps(dict(dict(first_launch_pending=False, privacy_notice_pending=False,
        speech_setup_declined=True, mode_chosen=True, last_seen_version="1.31.2"), **more)))


go = lambda: subprocess.run(["open", str(app.APP)], check=True)
settings()
yes = (2, RULES["a"][1])
app.install(work / "a.dmg"); permissions(keys=yes, hear=yes); go(); see("1-signed-version-a"); stop()
app.install(work / "b.dmg"); go(); see("2-updated-to-b-same-key"); stop()
go(); see("3-b-opened-again"); stop()
app.install(work / "copycat.dmg"); go(); see("4-copycat-with-the-same-name"); stop()
app.install(Path(sys.argv[2])); go(); see("5-no-key"); stop()
app.install(work / "b.dmg"); go(); see("6-back-to-b"); stop()

for picture in sorted(shots.glob("*.png")):
    small = picture.with_suffix(".jpg")
    subprocess.run(["sips", "-Z", "900", "-s", "format", "jpeg", "-s", "formatOptions", "55", str(picture), "--out", str(small)], check=True, stdout=subprocess.DEVNULL)
    text = base64.b64encode(small.read_bytes()).decode()
    print(f"PICTURE {picture.stem}")
    for i in range(0, len(text), 4000):
        print(f"DATA {text[i:i + 4000]}")
    print("END")

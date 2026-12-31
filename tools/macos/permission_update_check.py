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


def allow(rule):
    answer(MIC, 2, None)
    answer(KEYS, 2, rule)
    subprocess.run(["sudo", "killall", "tccd"])
    time.sleep(1)
    subprocess.run(["notifyutil", "-p", "com.apple.tcc.access.changed"])
    subprocess.run([str(TELL)])


def entry():
    row = sh("sudo", "sqlite3", SYSTEM, f"SELECT auth_value, auth_reason, hex(csreq) FROM access WHERE service='{KEYS}' AND client='{APP_ID}'").stdout.strip()
    value = row.split("|")
    known = {rule: name for name, (_, rule) in RULES.items()}
    print("   macOS's entry:", "none" if len(value) < 3 else f"value {value[0]} reason {value[1]} for {known.get(value[2].lower(), 'something else')}")


def stop():
    for pid in app.running():
        os.kill(pid, signal.SIGTERM)
    for _ in range(40):
        if not app.running():
            return
        time.sleep(0.25)


def start(name, seconds=9):
    since = time.strftime("%Y-%m-%d %H:%M:%S")
    subprocess.run(["open", str(app.APP)])
    time.sleep(seconds)
    look(name)
    log = sh("log", "show", "--start", since, "--style", "compact", "--predicate",
             f'process == "tccd" AND eventMessage CONTAINS "{APP_ID}" AND (eventMessage CONTAINS[c] "requirement" OR eventMessage CONTAINS[c] "match")').stdout
    for line in list(dict.fromkeys(l.split("] ", 1)[-1] for l in log.splitlines() if APP_ID in l))[:3]:
        print("   macOS wrote:", line[:260])


def look(name):
    for w in ("universalAccessAuthWarn", "UserNotificationCenter"):
        if sh("pgrep", "-x", w).returncode == 0:
            print("   macOS asks:", w)
            subprocess.run(["killall", w])
    time.sleep(1)
    subprocess.run(["screencapture", "-x", str(shots / f"{name}.png")], timeout=60)
    print(f"== {name}")
    entry()


(shots / "tell.swift").write_text('''import Foundation
DistributedNotificationCenter.default().postNotificationName(.init("com.apple.accessibility.api"), object: nil, userInfo: nil, deliverImmediately: true)
Thread.sleep(forTimeInterval: 0.5)
''')
TELL = shots / "tell"
app.run("swiftc", shots / "tell.swift", "-o", TELL, timeout=180)
old, new = Path(sys.argv[1]), Path(sys.argv[2])
RULES = {}
for name, dmg in (("the old build", old), ("the new build", new)):
    app.install(dmg)
    RULES[name] = requirement(app.APP)
    print(name, "=>", RULES[name][0][:120])
app.DATA.mkdir(parents=True, exist_ok=True)
(app.DATA / "settings.json").write_text(json.dumps(dict(first_launch_pending=False, privacy_notice_pending=False,
    speech_setup_declined=True, mode_chosen=True, last_seen_version="1.31.2")))

LISTEN, POST = "kTCCServiceListenEvent", "kTCCServicePostEvent"
OLD, NEW = RULES["the old build"][1], RULES["the new build"][1]


def rows():
    print("   all entries:", sh("sudo", "sqlite3", SYSTEM, f"SELECT service, auth_value, auth_reason, length(csreq) FROM access WHERE client='{APP_ID}'").stdout.split())


def case(name, *others):
    for service in (LISTEN, POST):
        subprocess.run(["sudo", "sqlite3", str(SYSTEM), f"DELETE FROM access WHERE service='{service}' AND client='{APP_ID}'"], check=True)
    for service, value, rule in others:
        answer(service, value, rule)
    allow(STATE.get(name, NEW))
    since = time.strftime("%Y-%m-%d %H:%M:%S")
    subprocess.run(["open", str(app.APP)]); time.sleep(8); look(name); rows()
    lines = sh("log", "show", "--start", since, "--info", "--debug", "--style", "compact", "--predicate", 'process == "tccd"').stdout.splitlines()
    ids = {m for l in lines if APP_ID in l for m in re.findall(r"msgID=([0-9.]+)", l)}
    mine = [l for l in lines if APP_ID in l or any(f"msgID={m}" in l for m in ids)]
    mine = [l.split("[com.apple.TCC:", 1)[-1] for l in mine if re.search("Accessibility|ListenEvent|PostEvent|RESULT|requirement", l)]
    print(f"   {len(lines)} lines, {len(mine)} about Draftr")
    for line in list(dict.fromkeys(mine))[:16]:
        print("   log:", line[:300])
    stop()


import re
STATE = {"b-permission-of-the-old-build": OLD}
case("a-right-permission")
case("b-permission-of-the-old-build")
case("c-input-monitoring-off", (LISTEN, 0, NEW))
case("d-input-monitoring-of-the-old-build", (LISTEN, 2, OLD))
case("e-posting-off", (POST, 0, NEW))

for picture in sorted(shots.glob("*.png")):
    small = picture.with_suffix(".jpg")
    subprocess.run(["sips", "-Z", "900", "-s", "format", "jpeg", "-s", "formatOptions", "55", str(picture), "--out", str(small)], check=True, stdout=subprocess.DEVNULL)
    text = base64.b64encode(small.read_bytes()).decode()
    print(f"PICTURE {picture.stem}")
    for i in range(0, len(text), 4000):
        print(f"DATA {text[i:i + 4000]}")
    print("END")

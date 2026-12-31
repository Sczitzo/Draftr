"""TEMPORARY: what Draftr shows for each macOS permission answer. Only for GitHub's throwaway Macs."""
import json, os, subprocess, sys, time
from pathlib import Path

if os.environ.get("GITHUB_ACTIONS") != "true" or sys.platform != "darwin":
    raise SystemExit("Only for GitHub's Macs.")
sys.path.insert(0, str(Path(__file__).parent))
import try_packaged_app as app

APP_ID = "com.sczitzo.draftr"
USER = Path.home() / "Library/Application Support/com.apple.TCC/TCC.db"
SYSTEM = Path("/Library/Application Support/com.apple.TCC/TCC.db")
shots = Path(sys.argv[1])


def sql(db, text):
    done = subprocess.run(["sudo", "sqlite3", str(db), text], capture_output=True, text=True)
    print(f"  {db.parts[1]}: {done.returncode} {done.stdout.strip()} {done.stderr.strip()}")


def answer(service, value, db):
    sql(db, f"DELETE FROM access WHERE service='{service}' AND client='{APP_ID}';")
    if value is not None:
        sql(db, "INSERT INTO access (service,client,client_type,auth_value,auth_reason,auth_version,"
                "indirect_object_identifier_type,indirect_object_identifier,flags,last_modified) VALUES "
                f"('{service}','{APP_ID}',0,{value},4,1,0,'UNUSED',0,{int(time.time())});")


def shoot(name):
    subprocess.run(["screencapture", "-x", str(shots / f"{name}.png")], timeout=60)


settings = app.DATA / "settings.json"
found = json.loads(settings.read_text()) if settings.exists() else {}
print("settings:", {k: found.get(k) for k in ("first_launch_pending", "privacy_notice_pending", "speech_setup_declined")})
found.update(first_launch_pending=False, privacy_notice_pending=False, speech_setup_declined=True, mode_chosen=True)
settings.write_text(json.dumps(found))
for name, mic, keys in [("not-asked", None, None), ("mic-denied", 0, None), ("keys-missing", 2, None), ("all-allowed", 2, 2)]:
    print(name)
    answer("kTCCServiceMicrophone", mic, USER)
    answer("kTCCServiceAccessibility", keys, SYSTEM)
    subprocess.run(["sudo", "killall", "tccd"])
    time.sleep(2)
    app.open_app(f"permissions-{name}", 12, shots)
# Changes while Draftr is open: allowed, then taken away.
subprocess.run(["open", str(app.APP)])
time.sleep(8)
answer("kTCCServiceAccessibility", None, SYSTEM)
subprocess.run(["sudo", "killall", "tccd"])
time.sleep(6)
shoot("permissions-live-taken-away")
answer("kTCCServiceAccessibility", 2, SYSTEM)
subprocess.run(["sudo", "killall", "tccd"])
time.sleep(6)
shoot("permissions-live-given-back")
print("still running:", app.running())

# The pictures go into the log, small.
import base64
for picture in sorted(shots.glob("permissions-*.png")):
    small = picture.with_suffix(".jpg")
    subprocess.run(["sips", "-Z", "1100", "-s", "format", "jpeg", "-s", "formatOptions", "60", str(picture), "--out", str(small)],
                   check=True, stdout=subprocess.DEVNULL)
    text = base64.b64encode(small.read_bytes()).decode()
    print(f"PICTURE {picture.stem}")
    for i in range(0, len(text), 4000):
        print(f"DATA {text[i:i + 4000]}")
    print("END")

"""Exercise signed-off NSIS bytes only on a fresh GitHub-hosted Windows runner."""

from contextlib import closing
import ctypes
from ctypes import wintypes
import hashlib
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import time
import uuid


def require(value, message):
    if not value:
        raise RuntimeError(message)


def wait_for(check, description):
    end = time.monotonic() + 60
    while time.monotonic() < end:
        if check():
            return
        time.sleep(0.25)
    raise TimeoutError(description)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def opened_window(pid):
    found = []
    user = ctypes.windll.user32
    user.IsWindowVisible.argtypes = (wintypes.HWND,)
    user.GetWindowThreadProcessId.argtypes = (wintypes.HWND, ctypes.POINTER(wintypes.DWORD))

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def visit(hwnd, _):
        owner = wintypes.DWORD()
        user.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if owner.value == pid and user.IsWindowVisible(hwnd):
            found.append(hwnd)
        return True

    user.EnumWindows(visit, 0)
    return bool(found)


def install(folder, version, checksum):
    package = Path(folder) / f"ohMyWorkPanel_{version}_x64-setup.exe"
    require(digest(package) == checksum, "installer digest mismatch")
    print("Installing", version, checksum, flush=True)
    subprocess.run([package.resolve(), "/S"], check=True, timeout=300)
    wait_for(EXE.is_file, "missing installed executable")
    # Check the embedded product string as well as the fixed installation path.
    product = subprocess.check_output([
        "pwsh", "-NoProfile", "-Command",
        "(Get-Item -LiteralPath (Join-Path $env:LOCALAPPDATA 'ohMyWorkPanel/ohmyworkpanel.exe')).VersionInfo.ProductVersion",
    ], text=True, timeout=20).strip()
    require(product == version, f"installed {product}, expected {version}")
    return digest(EXE)


def start(version, marker=None):
    # Route background update checks to an unused local endpoint during the test.
    env = {k: os.environ[k] for k in (
        "SystemRoot", "WINDIR", "PATH", "TEMP", "TMP", "APPDATA", "LOCALAPPDATA", "USERPROFILE"
    )}
    env.update(HTTP_PROXY="http://127.0.0.1:1", HTTPS_PROXY="http://127.0.0.1:1")
    app = subprocess.Popen([EXE], cwd=EXE.parent, env=env)

    def ready():
        require(app.poll() is None, "installed app exited during startup")
        if not opened_window(app.pid) or not DATABASE.is_file():
            return False
        try:
            with closing(sqlite3.connect(DATABASE.as_uri() + "?mode=ro", uri=True, timeout=1)) as db:
                if not db.execute("SELECT 1 FROM users WHERE id='seed-user-root'").fetchone():
                    return False
                if version != "2.1.2":
                    step = db.execute("SELECT value FROM app_settings WHERE key='desktop_setup_step'").fetchone()
                    if marker and marker[1] == "2.1.2":
                        require(step is None, "legacy profile re-entered setup")
                    else:
                        require(step == ("admin",), "first-run progress not preserved")
                return True
        except sqlite3.OperationalError:
            return False

    try:
        wait_for(ready, "missing window or initialized database")
        time.sleep(3)
        require(ready(), "startup state was transient")
    finally:
        if app.poll() is None:
            app.terminate()
        app.wait(timeout=20)
    with closing(sqlite3.connect(DATABASE.as_uri() + "?mode=rw", uri=True)) as db:
        require(db.execute("PRAGMA integrity_check").fetchall() == [("ok",)], "database integrity")
        if marker:
            verify_history(db, marker[0])
    print("Window, startup and database OK", version, flush=True)


def seed_history(version):
    key = uuid.uuid4().hex
    with closing(sqlite3.connect(DATABASE.as_uri() + "?mode=rw", uri=True)) as db, db:
        db.execute("PRAGMA foreign_keys=ON")
        db.execute("""INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at)
                      VALUES('release-group',?,?,'release-user','release-agent',1)""", (key, str(Path.cwd())))
        db.executemany("""INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,
                          created_at,auth_user_id) VALUES(?,'release-group',?,?,'#123456','fixture',1,?)""",
                       [("release-user", "user", "Owner", "seed-user-root"), ("release-agent", "agent", "Test", None)])
        db.execute("""INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
                      VALUES('release-input','release-group','release-user',?,'completed',2)""", (key,))
        db.execute("""INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,status,created_at,
                      started_at,completed_at) VALUES('release-run','release-group','release-input',
                      'release-agent','completed',3,4,5)""")
        db.execute("""INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at,parent_run_id)
                      VALUES('release-output','release-group','release-agent',?,'completed',5,'release-run')""", (key,))
        db.execute("UPDATE task_runs SET output_message_id='release-output' WHERE id='release-run'")
        verify_history(db, key)
    return key, version


def verify_history(db, key):
    rows = db.execute("""SELECT g.name, g.workspace_path, u.auth_user_id, a.role_description, i.content,
                                o.content, t.status, t.started_at, t.completed_at
                         FROM groups g JOIN members u ON u.id=g.owner_member_id AND u.group_id=g.id
                         JOIN members a ON a.id=g.admin_member_id AND a.group_id=g.id
                         JOIN task_runs t ON t.agent_member_id=a.id AND t.group_id=g.id
                         JOIN messages i ON i.id=t.root_message_id AND i.sender_member_id=u.id
                         JOIN messages o ON o.id=t.output_message_id AND o.parent_run_id=t.id
                         WHERE g.id='release-group'""").fetchall()
    require(rows == [(key, str(Path.cwd()), "seed-user-root", "fixture", key, key, "completed", 4, 5)],
            "group, members, messages or completed task changed")


def exercise():
    require(os.getenv("GITHUB_ACTIONS") == "true" and os.getenv("ACCEPTANCE_HOST") == "github-hosted",
            "only disposable GitHub-hosted runners are supported")
    require(not EXE.parent.exists() and not DATABASE.parent.exists(), "refuse to touch an existing installation")
    target, source = sys.argv[1:]
    if source == "clean":
        installed = install("target", target, os.environ["INSTALLER_SHA"])
        start(target)
        marker = seed_history(target)
        uninstall = EXE.parent / "uninstall.exe"
        subprocess.run([uninstall, "/S"], check=True, timeout=120)
        wait_for(lambda: not EXE.exists() and not uninstall.exists(), "uninstall incomplete")
        require(DATABASE.is_file(), "uninstall removed user data")
        require(install("target", target, os.environ["INSTALLER_SHA"]) == installed, "reinstall changed binary")
    else:
        previous = install("previous", source, os.environ["PREVIOUS_SHA"])
        start(source)
        marker = seed_history(source)
        require(install("target", target, os.environ["INSTALLER_SHA"]) != previous, "upgrade did not replace binary")
    start(target, marker)
    start(target, marker)
    print("Installation acceptance OK", source, "->", target, "history retained across two launches")


if __name__ == "__main__":
    EXE = Path(os.environ["LOCALAPPDATA"]) / "ohMyWorkPanel" / "ohmyworkpanel.exe"
    DATABASE = Path(os.environ["APPDATA"]) / "com.ohmyworkpanel.app" / "ohmyworkpanel.sqlite3"
    exercise()

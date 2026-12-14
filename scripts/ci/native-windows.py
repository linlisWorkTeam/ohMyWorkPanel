"""Windows desktop lifecycle smoke. Run only in a disposable checkout after the Web build."""

from contextlib import closing
import ctypes as win
from ctypes import wintypes as wt
import json
import os
from pathlib import Path
import shutil
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from queue import Empty, Queue
from threading import Thread
import sqlite3
import subprocess
import sys
import tempfile
import time
import uuid

if sys.platform != "win32":
    raise SystemExit("This probe requires a Windows desktop.")

user = win.WinDLL("user32", use_last_error=True)
user.FindWindowW.argtypes = (wt.LPCWSTR, wt.LPCWSTR)
user.FindWindowW.restype = wt.HWND
user.GetWindowThreadProcessId.argtypes = (wt.HWND, win.POINTER(wt.DWORD))
user.PostMessageW.argtypes = (wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM)
user.IsWindowVisible.argtypes = (wt.HWND,)
user.IsIconic.argtypes = (wt.HWND,)
user.GetForegroundWindow.restype = wt.HWND


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def wait(primary, check, message):
    deadline = time.monotonic() + 30
    while time.monotonic() < deadline:
        code = primary.poll()
        require(code is None, f"primary exited with {code} before {message}")
        found = check()
        if found:
            return found
        time.sleep(0.1)
    raise TimeoutError(message)


def belongs(hwnd, proc):
    pid = wt.DWORD()
    return user.GetWindowThreadProcessId(hwnd, win.byref(pid)) and pid.value == proc.pid


def seed_queue(database, workspace):
    workspace.mkdir()
    with closing(sqlite3.connect(database)) as db, db:
        require(db.execute("SELECT COUNT(*) FROM task_runs").fetchone() == (0,), "expected new test database")
        db.execute("""INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at)
                      VALUES('tray-group','Tray',?,'tray-user',1)""", (str(workspace),))
        db.executemany("""INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
                          VALUES(?,'tray-group',?,?,'#000','',1)""",
                       [('tray-user', 'user', 'Tester'), ('tray-agent', 'agent', 'TrayMock')])
        db.execute("""INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
                      VALUES('tray-agent','mock','ready',1)""")
        db.execute("UPDATE groups SET admin_member_id='tray-agent' WHERE id='tray-group'")
        for seq in range(6):
            mid, run = f"msg-{seq}", f"run-{seq}"
            db.execute("""INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
                          VALUES(?,'tray-group','tray-user',?,'completed',?)""", (mid, mid, seq + 10))
            db.execute("""INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,status,created_at)
                          VALUES(?,'tray-group',?,'tray-agent','queued',?)""", (run, mid, seq + 10))
            db.execute("""INSERT INTO run_events(id,run_id,kind,payload,seq,created_at)
                          VALUES(?,?,'user_dispatch','{}',1,?)""", (f"evt-{seq}", run, seq + 10))


def check_queue(database, primary, hwnd):
    observed = False

    def delivered():
        nonlocal observed
        require(belongs(hwnd, primary) and not user.IsWindowVisible(hwnd), "tray window changed")
        with closing(sqlite3.connect(database.as_uri() + "?mode=ro", uri=True, timeout=1)) as db:
            rows = db.execute("""SELECT t.status,t.started_at,t.completed_at,m.sender_member_id,m.status,m.content,
                                        t.id,t.root_message_id,m.id
                                 FROM task_runs t LEFT JOIN messages m ON m.id=t.output_message_id
                                 WHERE t.group_id='tray-group' ORDER BY t.created_at""").fetchall()
        states = [row[0] for row in rows]
        require(len(rows) == 6 and states.count("running") <= 1, "lost or concurrent runs")
        require(set(states) <= {"queued", "running", "completed"}, f"unexpected statuses {states}")
        if "running" in states and "queued" in states:
            observed = True
        if states != ["completed"] * 6:
            return False
        require(belongs(hwnd, primary) and not user.IsWindowVisible(hwnd), "window restored during delivery")
        require(observed, "no running and waiting tasks observed while hidden")
        require(len({row[8] for row in rows}) == 6, "duplicate replies")
        for seq, row in enumerate(rows):
            require(row[6:8] == (f"run-{seq}", f"msg-{seq}"), "wrong request")
            require(row[3:5] == ("tray-agent", "completed") and row[5], "missing mock reply")
            require(row[1] <= row[2] and (not seq or rows[seq-1][2] <= row[1]), "out-of-order run")
        return True

    wait(primary, delivered, "finish the queue in the tray")
    print("Tray queue OK: observed running and queued work while hidden, verified six serial mock replies")


def seed_flows(database, root):
    # Every CLI profile points at this newly compiled, local fixture.
    exe = root / "tray-flow.exe"
    subprocess.run(["rustc", "--edition=2021", "scripts/ci/tray-flow.rs", "-o", str(exe)], check=True)
    with closing(sqlite3.connect(database)) as db, db:
        for group in ["wave", "origin", "peer"]:
            path = root / group
            path.mkdir()
            runner = path / "tray-flow.exe"
            shutil.copyfile(exe, runner)
            db.execute("""INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at)
                          VALUES(?,?,?,?,1)""", (group, "native-" + group, str(path), group + "-user"))
            roles = ["user", "admin", "worker"] if group == "wave" else ["user", "admin"]
            for role in roles:
                actor = group + "-" + role
                kind = "user" if role == "user" else "agent"
                db.execute("""INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
                              VALUES(?,?,?,?,'#000','',1)""", (actor, group, kind, actor))
                if role == "user":
                    db.execute("UPDATE members SET auth_user_id='seed-user-root' WHERE id=?", (actor,))
                else:
                    db.execute("""INSERT INTO agent_profiles(member_id,adapter,executable_path,runtime_status,updated_at)
                                  VALUES(?,'claude-code',?,'ready',1)""", (actor, str(runner)))
            db.execute("UPDATE groups SET admin_member_id=? WHERE id=?", (group + "-admin", group))


def check_flows(database, root, primary, hwnd):
    def finished():
        require(belongs(hwnd, primary) and not user.IsWindowVisible(hwnd), "tray window changed")
        with closing(sqlite3.connect(database.as_uri() + "?mode=ro", uri=True, timeout=1)) as db:
            return db.execute("""SELECT COUNT(*) FROM messages WHERE group_id='origin' AND status='completed'
                                 AND sender_member_id='origin-admin'
                                 AND content LIKE '%tray-collaboration-finished%'""").fetchone() == (1,)

    wait(primary, finished, "cross-group continuation")
    with closing(sqlite3.connect(database.as_uri() + "?mode=ro", uri=True, timeout=1)) as db:
        events = dict(db.execute("""SELECT kind,COUNT(*) FROM run_events WHERE kind IN
                                    ('collab_sent','collab_request','collab_answer','collab_result') GROUP BY kind"""))
        require(len(events) == 4 and all(n == 1 for n in events.values()), "missing or duplicated collaboration")
        delivered = dict(db.execute("""SELECT group_id,COUNT(*) FROM task_runs WHERE status='completed'
                                       AND group_id IN ('wave','origin','peer') GROUP BY group_id"""))
    require(delivered == {"wave": 5, "origin": 2, "peer": 1}, "incomplete background runs")
    for group, expected in delivered.items():
        require((root / group / "fake-round").read_text() == str(expected), "unexpected fixture call")
    print("Tray collaboration OK: one request, one answer, one continuation")


class StageHandler(BaseHTTPRequestHandler):
    """The private WebView sends receipts. Only the Python test selects the next step."""

    def log_message(self, *args):
        pass

    def do_POST(self):
        origin = self.headers.get("Origin")
        if origin not in ("http://tauri.localhost", "https://tauri.localhost") or self.path != self.server.path:
            return self.send_error(403)
        size = int(self.headers.get("Content-Length", "0"))
        if not 0 < size <= 2048:
            return self.send_error(400)
        command = Queue()
        self.server.receipts.put((self.rfile.read(size).decode("utf-8"), command))
        try:
            action = command.get(timeout=75)
        except Empty:
            return self.send_error(408)
        self.send_response(200)
        self.send_header("Access-Control-Allow-Origin", origin)
        self.send_header("Content-Type", "text/plain")
        self.end_headers()
        self.wfile.write(action.encode("ascii"))


def receipt(server, expected, timeout=30):
    try:
        message, reply = server.receipts.get(timeout=timeout)
    except Empty as error:
        raise RuntimeError(f"missing WebView receipt for {expected}") from error
    kind, _, value = message.partition(":")
    require(kind == expected, f"unexpected WebView receipt: {message}")
    return value, reply


def instrument(root, server, identifier):
    base = f"http://127.0.0.1:{server.server_port}"
    server.path = "/" + uuid.uuid4().hex
    server.receipts = Queue()
    dist = root / "desktop"
    shutil.copytree("dist", dist)
    script = Path("scripts/ci/native-windows-ipc.mjs").read_text(encoding="utf-8")
    script = script.replace("CI_IDENTIFIER", identifier).replace("CI_ENDPOINT", base + server.path)
    (dist / "tray-probe.js").write_text(script, encoding="utf-8")
    index = dist / "index.html"
    html = index.read_text(encoding="utf-8")
    require(html.count("</body>") == 1, "missing desktop entry")
    index.write_text(html.replace("</body>", '<script type="module" src="/tray-probe.js"></script></body>'),
                     encoding="utf-8")
    csp = json.loads(Path("src-tauri/tauri.conf.json").read_text(encoding="utf-8"))["app"]["security"]["csp"]
    require("connect-src " in csp, "missing test connection policy")
    return os.path.relpath(dist, "src-tauri"), csp.replace("connect-src ", "connect-src " + base + " ", 1)


def check_goal(database, root, primary, hwnd, server, ready):
    require(belongs(hwnd, primary) and not user.IsWindowVisible(hwnd), "goal must start in tray")
    ready.put("start")
    goal, resume = receipt(server, "paused-check", timeout=65)
    require(str(uuid.UUID(goal)) == goal, "unexpected goal id")
    print("Tray inbox and Wave OK: native notifications, traces and manual acceptance")
    check_flows(database, root, primary, hwnd)

    def settled():
        require(belongs(hwnd, primary) and not user.IsWindowVisible(hwnd), "goal window changed")
        with closing(sqlite3.connect(database.as_uri() + "?mode=ro", uri=True, timeout=1)) as db:
            rows = db.execute("""SELECT g.status,t.status,m.sender_member_id,m.status,e.payload,r.verdict
                                 FROM goals g JOIN goal_rounds r ON r.goal_id=g.id
                                 JOIN task_runs t ON t.group_id=g.group_id
                                 JOIN run_events e ON e.run_id=t.id AND e.kind='goal_round'
                                 JOIN run_events a ON a.run_id=t.id AND a.kind='goal_auto'
                                 JOIN messages m ON m.id=t.output_message_id
                                 WHERE g.id=?""", (goal,)).fetchall()
        if not rows:
            return False
        require(len(rows) == 1, "duplicate automatic goal attempt")
        state, status, agent, reply, ticket, verdict = rows[0]
        require((state, status, agent, reply, verdict) ==
                ("paused", "completed", "tray-agent", "completed", "no_progress"),
                f"unexpected round: {state}, {status}, {agent}, {reply}, {verdict}")
        require(json.loads(ticket)["goal"] == goal, "automatic task belongs to another goal")
        return True

    wait(primary, settled, "automatic goal settlement in tray")
    # Mock output deliberately contains no formal verdict. Confirm continuation
    # so the recovery test starts with an active goal, not the previous pause.
    resume.put("resume")
    resumed, finish = receipt(server, "resumed", timeout=20)
    finish.put("done")
    require(resumed == goal and belongs(hwnd, primary) and not user.IsWindowVisible(hwnd),
            "could not resume the same goal while hidden")
    print("Tray goal OK: automatic round, inconclusive reply, explicit resume while hidden")
    return goal


def check_recovery(database, primary, goal):
    def paused():
        with closing(sqlite3.connect(database.as_uri() + "?mode=ro", uri=True, timeout=1)) as db:
            state = db.execute("SELECT status FROM goals WHERE id=?", (goal,)).fetchone()
            if state != ("paused",):
                return False
            require(db.execute("SELECT COUNT(*) FROM run_events WHERE kind='goal_auto'").fetchone() == (1,),
                    "unexpected automatic replay on cold start")
            return True

    wait(primary, paused, "goal pause on cold start")
    print("Goal recovery OK: awaiting confirmation after restart")


def exercise(exe, root, identifier, profile, server, queue=False, recover=None):
    env = {k: os.environ[k] for k in (
        "SystemRoot", "WINDIR", "PATH", "TEMP", "TMP", "APPDATA", "LOCALAPPDATA", "USERPROFILE",
    ) if k in os.environ}
    env["PATH"] = str(Path(env["SystemRoot"]) / "System32")
    env["WEBVIEW2_USER_DATA_FOLDER"] = str(root / "webview" / uuid.uuid4().hex)
    database = profile / "ohmyworkpanel.sqlite3"
    (profile / "window-close.txt").write_text("tray", encoding="utf-8")

    def launch():
        return subprocess.Popen([str(exe)], cwd=root, env=env, stdin=subprocess.DEVNULL,
                                stdout=subprocess.DEVNULL, stderr=None)

    def ready():
        if not database.exists():
            return False
        try:
            with closing(sqlite3.connect(database.as_uri() + "?mode=ro", uri=True, timeout=1)) as db:
                step = db.execute("SELECT value FROM app_settings WHERE key='desktop_setup_step'").fetchone()
                return step == ("ready" if recover else "admin",)
        except sqlite3.OperationalError:
            return False

    if queue:
        seed_queue(database, root / "workspace")
        seed_flows(database, root)

    primary = launch()
    try:
        wait(primary, ready, "private desktop database")
        hwnd = wait(primary, lambda: user.FindWindowW(None, identifier), "primary window")
        require(belongs(hwnd, primary), "window identity")
        require(not user.IsWindowVisible(hwnd), "probe must start hidden")
        _, page_ready = receipt(server, "ready")
        if not queue:
            page_ready.put("idle")
        if recover:
            return check_recovery(database, primary, recover)
        for cycle in range(1 if queue else 2):
            second = launch()
            try:
                require(second.wait(timeout=15) == 0, "duplicate launch failed")
            finally:
                if second.poll() is None:
                    second.kill()
                    second.wait()
            wait(primary, lambda: belongs(hwnd, primary) and user.IsWindowVisible(hwnd)
                 and not user.IsIconic(hwnd), "restore original window")
            # Windows may deny a foreground change when the user is in another app.
            time.sleep(0.2)
            print("Original window restored", cycle + 1, "foreground", user.GetForegroundWindow() == hwnd)
            require(ready(), "state changed on duplicate launch")
            require(belongs(hwnd, primary), "window changed before close")
            require(user.PostMessageW(hwnd, 0x0010, 0, 0), "WM_CLOSE failed")
            wait(primary, lambda: belongs(hwnd, primary) and not user.IsWindowVisible(hwnd),
                 "hide to tray without destroying the window")
        # A window can disappear briefly on the way to a process exit.
        try:
            primary.wait(timeout=1)
        except subprocess.TimeoutExpired:
            pass
        require(primary.poll() is None and belongs(hwnd, primary)
                and not user.IsWindowVisible(hwnd) and ready(), "primary did not survive closing")
        if queue:
            check_queue(database, primary, hwnd)
            return check_goal(database, root, primary, hwnd, server, page_ready)
    finally:
        if primary.poll() is None:
            primary.kill()
        primary.wait()


def remove_probe(path):
    # WebView2 can keep its own files open briefly after the parent process exits.
    deadline = time.monotonic() + 15
    while path.exists():
        try:
            shutil.rmtree(path)
        except OSError:
            if time.monotonic() >= deadline:
                raise
            time.sleep(0.25)


def main():
    identifier = "com.ohmyworkpanel.ci" + uuid.uuid4().hex
    profile = Path(os.environ["APPDATA"]).resolve() / identifier
    require(Path("dist/index.html").is_file(), "run pnpm run build first")
    # An absolute drive path is parsed as a file URL. Keep frontendDist relative
    # to src-tauri even when the runner temp folder lives on a different drive.
    Path("output/ci").mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="panel-wake-", dir="output/ci") as folder, ThreadingHTTPServer(
        ("127.0.0.1", 0), StageHandler
    ) as server:
        root = Path(folder).resolve()
        dist, csp = instrument(root, server, identifier)
        config = root / "probe.json"
        config.write_text(json.dumps({
            "identifier": identifier,
            "build": {"beforeBuildCommand": None, "frontendDist": dist},
            "app": {"security": {"csp": csp}, "windows": [{"title": identifier, "visible": False, "skipTaskbar": True,
                                 "width": 1000, "height": 650, "x": -32000, "y": -32000}]},
        }), encoding="utf-8")
        target = Path(os.environ.get("OHMYWORKPANEL_CI_TARGET_DIR", "src-tauri/target/ci-windows-wake")).resolve()
        subprocess.run(["node", "node_modules/@tauri-apps/cli/tauri.js", "build", "--debug",
                        "--no-bundle", "--config", str(config), "--", "--locked"], check=True,
                       env={**os.environ, "CARGO_TARGET_DIR": str(target)})
        exe = target / "debug" / "ohmyworkpanel.exe"
        require(exe.is_file(), "missing probe executable")
        require(identifier.encode() in exe.read_bytes(), "refuse to run a non-probe executable")
        Thread(target=server.serve_forever, daemon=True).start()
        created = []
        try:
            for path in dict.fromkeys([profile, Path(os.environ["LOCALAPPDATA"]).resolve() / identifier]):
                path.mkdir()
                created.append(path)
            exercise(exe, root, identifier, profile, server)
            remove_probe(root / "webview")
            goal = exercise(exe, root, identifier, profile, server, queue=True)
            remove_probe(root / "webview")
            exercise(exe, root, identifier, profile, server, recover=goal)
        finally:
            server.shutdown()
            remove_probe(root / "webview")
            for path in created:
                if path.resolve() == path and path.name == identifier:
                    remove_probe(path)
    print("Windows wake OK: single instance, repeated restores and real tray closes")


if __name__ == "__main__":
    main()

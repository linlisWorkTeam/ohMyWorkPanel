#!/usr/bin/env python3
"""Run a single-user, loopback WorkPanel and its scoped CLI in one namespace."""
import argparse
import fcntl
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid

ROOT = Path(__file__).resolve().parents[1]
URL = "http://127.0.0.1:17462"
HTTP = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def client(token, command):
    action, *args = command
    body = None
    if action == "status" and not args:
        route = ""
    elif action == "create" and len(args) == 2:
        route, body = "/groups", {"name": args[0], "requestId": args[1]}
    elif action in ("probe", "read") and len(args) == 2:
        route = f"/groups/{group_id(args[0])}"
        request = str(uuid.UUID(args[1]))
        if action == "probe":
            route, body = route + "/probe", {"requestId": request}
        else:
            route += "/receipts/" + request
    elif action == "evaluate" and len(args) == 3 and args[1] in ("pass", "fail"):
        route = f"/groups/{group_id(args[0])}/evaluations"
        body = {"fixture": args[1], "requestId": str(uuid.UUID(args[2]))}
    else:
        raise ValueError("status | create NAME UUID | probe/read GROUP UUID | evaluate GROUP pass/fail UUID")
    request = urllib.request.Request(
        URL + "/api/ohmybot" + route, None if body is None else json.dumps(body).encode(),
        headers={"Authorization": "Bearer " + token, "Content-Type": "application/json"})
    with HTTP.open(request, timeout=8) as response:
        return json.load(response)


def group_id(value):
    if not value.startswith("lab:"):
        raise ValueError("lab groups only")
    return "lab:" + str(uuid.UUID(value[4:]))


def run(lab, command):
    os.umask(0o077)
    lab.mkdir(mode=0o700, parents=True, exist_ok=True)
    if lab.stat().st_mode & 0o077 or lab.stat().st_uid != os.getuid():
        raise PermissionError("use a private, owner-only lab directory")
    with (lab / "instance.lock").open("a") as lock, (lab / "service.log").open("a") as log:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        for key in ("dot", "owner"):
            if not (lab / key).exists():
                with (lab / key).open("x") as output:
                    output.write(secrets.token_hex(32) + "\n")
        (lab / "home").mkdir(exist_ok=True)
        env = dict(HOME=str(lab / "home"), PATH="/usr/bin:/bin",
                   OHMYWORKPANEL_ADMIN_PASSWORD_FILE=str(lab / "owner"),
                   OHMYWORKPANEL_BOT_LAB_TOKEN_FILE=str(lab / "dot"),
                   OHMYWORKPANEL_DATA_DIR=str(lab / "data"),
                   OHMYWORKPANEL_WEB_DIST=str(ROOT / "dist"),
                   OHMYWORKPANEL_WIKI_RETRIEVE="0", OHMYWORKPANEL_PORT="17462")
        binary = ROOT / "src-tauri/target/debug/ohmyworkpanel-server"
        offset = (lab / "service.log").stat().st_size
        child = subprocess.Popen([binary], cwd=ROOT, env=env, stdout=log, stderr=log)
        try:
            for _ in range(200):
                if child.poll() is not None:
                    raise RuntimeError("service failed to start; check local service.log")
                if b"Web Server -> http://127.0.0.1:17462" not in (lab/"service.log").read_bytes()[offset:]:
                    time.sleep(0.05)
                    continue
                try:
                    with HTTP.open(URL + "/api/health", timeout=1) as r:
                        if r.status == 200:
                            break
                except OSError:
                    time.sleep(0.05)
            else:
                raise TimeoutError("service not ready")
            token = (lab / "dot").read_text().strip()
            if command == ["shell"]:
                print(json.dumps(client(token, ["status"]), ensure_ascii=False), flush=True)
                for line in sys.stdin:
                    if line.strip() == "quit":
                        return
                    try:
                        action = json.loads(line)
                        if not isinstance(action, list) or not all(isinstance(x, str) for x in action):
                            raise ValueError("expected command array")
                        print(json.dumps(client(token, action), ensure_ascii=False), flush=True)
                    except (OSError, ValueError) as error:
                        print(str(error), file=sys.stderr, flush=True)
            else:
                result = client(token, command)
                if command[0] == "evaluate":
                    for _ in range(120):
                        if result["status"] not in ("running", "queued"):
                            break
                        time.sleep(0.05)
                        result = client(token, ["read", command[1], command[3]])
                print(json.dumps(result, ensure_ascii=False))
        finally:
            child.terminate()
            child.wait(timeout=8)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lab-dir", type=Path, required=True)
    parser.add_argument("command", nargs="+", help="status | create | probe | evaluate | read | shell")
    opts = parser.parse_args()
    run(opts.lab_dir.resolve(), opts.command)

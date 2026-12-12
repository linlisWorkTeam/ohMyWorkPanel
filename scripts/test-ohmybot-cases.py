#!/usr/bin/env python3
"""Offline proofs only: actual WorkPanel HTTP, stdio MCP, synthetic Codex wire events."""
import hashlib
import json
import os
from pathlib import Path
import secrets
import sqlite3
import subprocess
import tempfile
import time
import urllib.error
import urllib.request
import uuid

ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT/"src-tauri/target/debug/ohmyworkpanel-server"
URL = "http://127.0.0.1:17466"
HTTP = urllib.request.build_opener(urllib.request.ProxyHandler({}))
digest = lambda b: hashlib.sha256(b).hexdigest()
uid = lambda: str(uuid.uuid4())


def verify_stdio(reg, env):
    card = b"isolated public fixture"
    hash_ = digest(card)
    (reg/"knowledge").mkdir()
    (reg/"knowledge"/(hash_+".md")).write_bytes(card)
    events = [
        {"method":"initialize", "params":{"protocolVersion":"2025-06-18"}},
        {"method":"tools/list"},
        {"method":"tools/call","params":{"name":"lookup_knowledge","arguments":{"path":"forbidden"}}},
        {"method":"tools/call","params":{"name":"lookup_knowledge","arguments":{}}},
    ]
    wire = "".join(json.dumps(dict(e,id=i,jsonrpc="2.0"))+"\n" for i,e in enumerate(events))
    for key in ("",hash_):
        sid = uuid.uuid4().hex
        target = reg/("mcp-"+sid)
        target.mkdir()
        (target/"card.hash").write_text(key)
        result = subprocess.run([BIN,"--dk-lookup",sid],env=env,input=wire,text=True,
            check=True,capture_output=True,timeout=6)
        responses = [json.loads(x) for x in result.stdout.splitlines()]
        assert len(responses)==4 and responses[0]["result"]["protocolVersion"]=="2025-06-18"
        assert [t["name"] for t in responses[1]["result"]["tools"]]==["lookup_knowledge"]
        assert "error" in responses[2]
        assert responses[3]["result"]["content"][0]["text"]==(card.decode() if key else "No matching knowledge available.")
        assert (target/"calls").read_text().splitlines()==[key or "empty"]
    print("PASS stdio MCP: one tool; rejected paths; A miss, B hash-checked hit; audit counts")


def verify_http(reg,env):
    token=(reg.parent/"dot").read_text()
    def call(path,body=None,expected=200):
        r=urllib.request.Request(URL+"/api/ohmybot"+path,json.dumps(body).encode() if body else None,
            headers={"Authorization":"Bearer "+token,"Content-Type":"application/json"})
        try:
            with HTTP.open(r,timeout=3) as response:
                assert expected==response.status
                return json.load(response)
        except urllib.error.HTTPError as e:
            assert expected==e.code,(expected,e.code)
    group=call("/groups",{"name":"offline","requestId":uid()})["groupId"]
    route="/groups/"+group
    ws=reg/"workspaces"/"safe"
    ws.mkdir(parents=True)
    source=b"one tiny public file"
    (ws/"src.txt").write_bytes(source)
    spec=dict(schema="dk-eval-v1",groupId=group,pairId=uid(),taskId="heading",arm="A",
        commit="a"*40,prompt="answer only",model="gpt-6.3-astra",runtime="codex-json-fixture",
        workspaceId="safe",sourcePath="src.txt",sourceSha256=digest(source))
    def stage(changes):
        raw=dict(spec,requestId=uid(),**changes)
        payload=json.dumps(raw).encode()
        case=digest(payload)
        (reg/(case+".json")).write_bytes(payload)
        return dict(requestId=raw["requestId"],caseDigest=case)
    for changes in [
        {"model":"different"},{"runtime":"codex-native"},{"workspaceId":"../another"},
        {"sourceSha256":"b"*64},{"knowledgeSha256":"c"*64},{"command":"not-a-setting"},
        {"arm":"B"},{"groupId":"unrelated"},{"sourcePath":"../src.txt"}]:
        call(route+"/cases",stage(changes),400)
    conn=sqlite3.connect(f"file:{reg.parent}/data/ohmybot-lab.sqlite3?mode=ro",uri=True)
    assert conn.execute("SELECT COUNT(*) FROM task_runs").fetchone()==(0,)
    print("PASS nine invalid/unauthorized or changed cases rejected before enqueue")
    for label,extra,end in [
        ("missing",{},{"type":"turn.completed"}),
        ("good",{"model":spec["model"]},{"type":"turn.completed","usage":{"input_tokens":19,"output_tokens":5,"cached_input_tokens":8}}),
        ("mismatch",{"model":"different"},{"type":"turn.completed"}),
        ("aborted",{},{"type":"turn.failed"}),
    ]:
        request=stage({})
        events=[dict(type="thread.started",thread_id=uid(),**extra),
                {"type":"item.completed","item":{"type":"agent_message","text":"answer"}},end]
        (reg/(request["caseDigest"]+".jsonl")).write_text("".join(json.dumps(e)+"\n" for e in events))
        run=call(route+"/cases",request)
        for _ in range(150):
            rec=call(route+"/receipts/"+request["requestId"])
            if rec["status"] not in ("running","queued"):
                break
            time.sleep(.03)
        assert rec["runId"]==run["runId"] and rec["startedAt"]<=rec["completedAt"]
        assert rec["status"]==("completed" if label in ("missing","good") else "failed"),rec
        if label=="missing":
            assert rec["usage"] is None and rec["observedModel"] is None
        if label=="good":
            assert rec["usage"]==dict(inputTokens=19,outputTokens=5,cachedInputTokens=8,costUsd=None)
            assert rec["observedModel"]==spec["model"] and not rec["knowledgeRequested"]
        assert call(route+"/cases",request)["runId"]==rec["runId"]
    assert conn.execute("SELECT COUNT(*) FROM task_runs").fetchone()==(4,)
    print("PASS synthetic turns: absent usage=null, observed split, model mismatch & aborted failed, no duplicate")
    conn.close()


def main():
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as temp:
        lab=Path(temp)
        reg=lab/"cases"
        reg.mkdir()
        for key in ("owner","dot"):
            (lab/key).write_text(secrets.token_hex(32))
        env=dict(HOME=temp,PATH="/usr/bin:/bin",OHMYWORKPANEL_EVAL_DIR=str(reg),
            OHMYWORKPANEL_BOT_LAB_TOKEN_FILE=str(lab/"dot"),OHMYWORKPANEL_ADMIN_PASSWORD_FILE=str(lab/"owner"),
            OHMYWORKPANEL_WEB_DIST=str(ROOT/"dist"),OHMYWORKPANEL_DATA_DIR=str(lab/"data"),OHMYWORKPANEL_PORT="17466")
        verify_stdio(reg,env)
        with (lab/"log").open("w") as log:
            proc=subprocess.Popen([BIN],cwd=ROOT,env=env,stdout=log,stderr=log)
            try:
                for _ in range(100):
                    if "Web Server -> "+URL in (lab/"log").read_text():break
                    time.sleep(.08)
                else:raise AssertionError("did not start")
                verify_http(reg,env)
            finally:
                proc.terminate()
                proc.wait(timeout=5)


if __name__=="__main__":
    main()

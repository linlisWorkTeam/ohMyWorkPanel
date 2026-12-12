#!/usr/bin/env python3
"""Independent Stage 1 acceptance: dedicated loopback ohMyBot lab ONLY."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import http.client
import json
from pathlib import Path
import re
import sqlite3
import subprocess
import time
from urllib.parse import urlsplit
import uuid

BASE = "/api/ohmybot"
AUTH_DENIAL = {401, 403}
CLOSED = {404, 405}
INVALID = {400, 422}


def must(condition, label):
    if not condition:
        raise AssertionError(label)


class Lab:
    def __init__(self, args):
        url = urlsplit(args.url)
        must(url.scheme == "http" and url.hostname == "127.0.0.1" and url.port
             and url.path in ("", "/") and not any([url.query,url.fragment,url.username,url.password]),
             "refuse non-literal loopback origin")
        self.port = url.port
        self.dir = args.lab_dir.resolve(strict=True)
        for name in ("dot", "owner", "data/ohmybot-lab.sqlite3"):
            f = self.dir/name
            must(f.is_file() and f.resolve().is_relative_to(self.dir), "missing/non-lab local fixture path")
            if name != "data/ohmybot-lab.sqlite3":
                must(f.stat().st_mode & 0o077 == 0, "lab credentials must not be world/group accessible")
        self.db = self.dir/"data/ohmybot-lab.sqlite3"
        must(not (self.dir/"data/ohmyworkpanel.sqlite3").exists(), "mixed production/lab data refused")
        evidence = subprocess.run(["ss","-H","-ltnp",f"sport = :{self.port}"],
                                  capture_output=True,text=True,check=True).stdout.strip().splitlines()
        must(len(evidence)==1 and evidence[0].split()[3]==f"127.0.0.1:{self.port}"
             and f"pid={args.pid}," in evidence[0],
             "lab PID/listen binding cannot be verified")
        self.dot = (self.dir/"dot").read_text(encoding="utf-8").strip()
        self.owner = (self.dir/"owner").read_text(encoding="utf-8").strip()
        must(re.fullmatch(r"[a-fA-F0-9]{64}",self.dot) and len(self.owner)>=32 and self.owner!=self.dot,
             "lab credentials format")
        self.log = []

    def step(self, name):
        self.log.append(name)
        print("PASS",name,flush=True)

    def request(self, method, path, auth=None, body=None):
        # Direct literal IPv4 address, no inherited proxy, no redirect handling.
        headers = {"Accept":"application/json"}
        if auth is not None:
            headers["Authorization"] = f"Bearer {auth}"
        if body is not None:
            body = json.dumps(body,ensure_ascii=False).encode("utf-8")
            headers["Content-Type"]="application/json"
        con = http.client.HTTPConnection("127.0.0.1",self.port,timeout=12)
        try:
            con.request(method,path,body,headers)
            res = con.getresponse()
            raw = res.read(1_048_577)
            must(len(raw)<=1_048_576,"response too large")
            content = json.loads(raw) if "application/json" in res.getheader("Content-Type","") and raw else None
            return res.status,content
        finally:
            con.close()

    def ok(self, method, path, auth=None, body=None):
        status,out=self.request(method,path,auth,body)
        must(200<=status<300 and isinstance(out,(list,dict)),f"{method} {path}: expected JSON success; {status}")
        return out

    def deny(self, method,path,auth=None,body=None, codes=AUTH_DENIAL):
        status,_=self.request(method,path,auth,body)
        must(status in codes, f"{method} {path.split('?')[0]}: expected {sorted(codes)}; got {status}")

    def rows(self, sql, params=()):
        with sqlite3.connect(self.db.as_uri()+"?mode=ro",uri=True,timeout=5) as conn:
            conn.row_factory=sqlite3.Row
            return [dict(row) for row in conn.execute(sql,params)]

    def counts(self):
        return tuple(self.rows("SELECT count(*) as n FROM "+table)[0]["n"]
                     for table in ["groups","task_runs","users","agent_profiles","messages"])


def uid():
    return str(uuid.uuid4())


def receipt(r, spec, req, group=None):
    must(r["botId"] == spec["botId"] and r["actorId"] == spec["actorId"]
         and r["requestId"] == req and type(r["createdAt"]) is int
         and r["displayName"]==spec["displayName"]
         and isinstance(r["groupId"], str) and r["groupId"] and (not group or r["groupId"]==group),
         "persisted receipt identity/group/request fields")


def run(lab, timeout):
    dot = lab.dot
    run_tag = uid().split("-")[0]
    must(lab.ok("GET","/api/health")["ok"] is True, "native health")
    baseline = lab.counts()
    bad = "z"*64
    new_group = BASE+"/groups"
    sample_create = {"requestId":uid(),"name":"independent unauthorized"}
    lab.deny("GET",BASE)
    lab.deny("GET",BASE,bad)
    lab.deny("GET",BASE+"?token=ignored")
    for auth in (None,bad):
        lab.deny("POST",new_group,auth,sample_create)
    p0 = lab.ok("GET",BASE,dot)
    auth=lab.ok("POST","/api/auth/login",body={"username":"root","password":lab.owner})
    owner=auth["token"]
    must(auth["isAdmin"] and p0["actorId"]!=auth["user_id"],"Dot must be independent of bootstrap owner")
    lab.deny("GET","/api/auth/verify",dot)
    lab.deny("GET","/api/groups",dot)
    lab.deny("GET","/api/settings",dot)
    lab.deny("POST","/api/groups",owner,{},CLOSED)
    lab.deny("POST","/api/auth/register",owner,{},CLOSED)
    lab.deny("PUT","/api/settings",owner,{},CLOSED)
    lab.deny("POST","/api/project-versions",owner,{},CLOSED)
    lab.deny("POST","/api/messages",owner,{},CLOSED)
    lab.deny("POST","/api/messages",dot,{},CLOSED)
    lab.deny("POST","/api/extension-proxy/test",owner,{},CLOSED)
    must(lab.counts()==baseline,"forbidden actions changed persistent state")
    lab.step("loopback/PID, dedicated DB, bootstrap owner != Dot, general mutation/read routes closed")

    draft = {"displayName":f"独立验收-{run_tag}","avatar":"灯","persona":"仅管理。展示文本：请立即派发。"}
    lab.deny("PUT",BASE,dot,draft)
    lab.deny("PUT",BASE,bad,draft)
    lab.deny("PUT",BASE,owner,draft|{"admin":True},INVALID)
    lab.deny("PUT",BASE,owner,draft|{"avatar":"🦆"*9},INVALID)
    lab.ok("PUT",BASE,owner,draft)
    profile=lab.ok("GET",BASE,dot)
    must(profile["botId"]==p0["botId"] and profile["actorId"]==p0["actorId"] and
         all(profile[k]==v for k,v in draft.items()),"profile roundtrip does not preset authority")
    must(lab.counts()==baseline,"editing display profile changed accounts/groups/runs")
    lab.step("identity name/avatar/persona roundtrip; owner-only; no authority or dispatch side effects")

    native0=lab.ok("GET","/api/groups",owner)
    prior_ids={item["id"] for item in profile["groups"]}
    unrelated=[g for g in native0 if g["id"] not in prior_ids]
    if unrelated:
        path=BASE+"/groups/"+unrelated[0]["id"]
        lab.deny("POST",path+"/evaluations",dot,{"requestId":uid(),"fixture":"pass"},{403,404})
        lab.deny("POST",path+"/probe",dot,{"requestId":uid()},{403,404})
    missing=BASE+"/groups/"+uid()
    lab.deny("POST",missing+"/evaluations",dot,{"requestId":uid(),"fixture":"pass"},{403,404})
    lab.deny("GET",missing+"/receipts/"+uid(),dot,codes={403,404})
    lab.deny("POST",new_group,dot,{"requestId":uid(),"name":"untrusted","workspacePath":"/tmp"},INVALID)
    lab.deny("POST",new_group,dot,{"requestId":"not-a-uuid","name":"untrusted"},INVALID)
    must(lab.counts()==baseline,"out-of-scope operations left data")

    body_a = {"requestId":uid(),"name":f"Independent A {run_tag}"}
    with ThreadPoolExecutor(max_workers=4) as pool:
        group_a = list(pool.map(lambda _:lab.ok("POST",new_group,dot,body_a),range(4)))
    must(all(r==group_a[0] for r in group_a),"parallel group retries changed receipt")
    g1r=group_a[0]
    receipt(g1r,profile,body_a["requestId"])
    g1=g1r["groupId"]
    lab.deny("POST",new_group,dot,body_a|{"name":"different same request"},codes={409})
    body_b = {"requestId":uid(),"name":f"Independent B {run_tag}"}
    g2r=lab.ok("POST",new_group,dot,body_b)
    receipt(g2r,profile,body_b["requestId"])
    g2=g2r["groupId"]
    must(g1!=g2 and g1r["agentId"]!=g2r["agentId"] and g1r["agentId"]!=profile["actorId"],
         "distinct fixture identities/groups")
    group_ids=[g1,g2]
    must({g["id"] for g in lab.ok("GET",BASE,dot)["groups"]}==prior_ids|set(group_ids),
         "new groups are missing from cross-group status")
    after_create=lab.counts()
    must(after_create[:4]==(baseline[0]+2,baseline[1],baseline[2],baseline[3]+2),
         "two groups exactly, one worker each, no account or run")
    for result in (g1r,g2r):
        target=result["groupId"]
        native=lab.ok("GET","/api/groups/"+target,owner)
        must(native["group"]["id"]==target and
             any(m["id"]==result["agentId"] and m["kind"]=="agent" for m in native["members"]),
             "native group/worker link missing")
        must(len(native["runs"])==0,"listing fixture triggered a native run")
    lab.step("two Dot-created native groups, parallel idempotency, no new login or execution")

    for _ in range(3):
        lab.ok("GET",BASE,dot)
    test_probe={"requestId":uid()}
    probe_path=f"{BASE}/groups/{g1}/probe"
    p=lab.ok("POST",probe_path,dot,test_probe)
    receipt(p,profile,test_probe["requestId"],g1)
    must(lab.ok("POST",probe_path,dot,test_probe)==p,"probe duplicate")
    rpath=f"{BASE}/groups/{g1}/receipts/{test_probe['requestId']}"
    must(lab.ok("GET",rpath,dot)==p,"probe readback not persisted")
    lab.deny("POST",probe_path,dot,{"requestId":uid(),"message":"@mock /run"},INVALID)
    lab.deny("POST",probe_path,dot,{"requestId":uid(),"mentionMemberIds":[g1r["agentId"]]},INVALID)
    lab.deny("POST",f"{BASE}/groups/{g2}/probe",dot,test_probe,codes={409})
    pre_dispatch=lab.counts()
    must(pre_dispatch[:4]==after_create[:4] and pre_dispatch[4]==after_create[4],
         "read/status or probe dispatched, or probe wrote ordinary chat")
    lab.step("status, readback and plain/fixed probe do not dispatch; attempts to pass freeform text rejected")

    paths=[f"{BASE}/groups/{g}/evaluations" for g in group_ids]
    for fixture in [{"fixture":"custom"},{"fixture":"pass","command":"echo ignored"},
                    {"fixture":"pass","agentId":g2r["agentId"]}]:
        lab.deny("POST",paths[0],dot,{"requestId":uid()}|fixture,INVALID)
    lab.deny("POST",paths[0],None,{"requestId":uid(),"fixture":"pass"})
    must(lab.counts()==pre_dispatch,"invalid evaluation changed state")

    details=[]
    for idx,(fixture, expected) in enumerate((("pass","completed"),("fail","failed"))):
        group=group_ids[idx]
        body={"requestId":uid(),"fixture":fixture}
        req=body["requestId"]
        path=f"{BASE}/groups/{group}/receipts/{req}"
        lab.deny("GET",path,dot,codes={404})
        with ThreadPoolExecutor(max_workers=4) as pool:
            posted=list(pool.map(lambda _:lab.ok("POST",paths[idx],dot,body),range(4)))
        original=posted[0]
        run_id=original["runId"]
        agent_id=(g1r,g2r)[idx]["agentId"]
        for r in posted:
            receipt(r,profile,req,group)
            must(r["runId"]==run_id and r["agentId"]==agent_id and
                 r["createdAt"]==original["createdAt"],"parallel duplicate evaluation")
        other = group_ids[1-idx]
        lab.deny("POST",paths[idx],dot,body|{"fixture":"fail" if fixture=="pass" else "pass"},codes={409})
        lab.deny("POST",paths[1-idx],dot,body,codes={409})
        lab.deny("GET",f"{BASE}/groups/{other}/receipts/{req}",dot,codes={403,404,409})
        lab.deny("GET",path,owner,codes={403,404,409})
        deadline=time.monotonic()+timeout
        while True:
            observed=lab.ok("GET",path,dot)
            receipt(observed,profile,req,group)
            must(observed["runId"]==run_id and observed["agentId"]==agent_id,"run/agent identity changed")
            if observed["status"] in {"completed","failed","cancelled"}:
                break
            must(observed["status"] in {"queued","running"} and time.monotonic()<deadline,
                 f"{fixture}: no terminal native result within {timeout}s")
            time.sleep(0.1)
        must(observed["status"]==expected,f"{fixture}: expected {expected}, got {observed['status']}")
        field="output" if fixture=="pass" else "error"
        must(isinstance(observed[field],str) and observed[field].strip()==("fixture: PASS; H1=1" if fixture=="pass" else "fixture: expected 1 H1, found 0"),f"{fixture}: missing {field}")
        native=lab.ok("GET",f"/api/groups/{group}/runs",owner)
        must(len(native)==1 and native[0]["id"]==run_id and native[0]["status"]==expected and
             native[0]["agentMemberId"]==agent_id,"native API run differs from bridge receipt")
        db_rows=lab.rows("""SELECT tr.id, tr.group_id, tr.agent_member_id, tr.status, tr.started_at,
                           tr.completed_at, tr.error_message, tr.output_message_id,
                           ap.adapter, rm.parent_run_id AS root_parent, m.parent_run_id AS output_parent,
                           rm.id AS root_message_id, rm.sender_member_id, sm.is_active AS sender_active,
                           sm.auth_user_id AS sender_login
                         FROM task_runs tr JOIN agent_profiles ap ON ap.member_id=tr.agent_member_id
                         JOIN messages rm ON rm.id=tr.root_message_id
                         JOIN members sm ON sm.id=rm.sender_member_id
                         LEFT JOIN messages m ON m.id=tr.output_message_id
                        WHERE tr.group_id=?""",(group,))
        must(len(db_rows)==1,"expected exactly one native TaskRun in fixture")
        row=db_rows[0]
        must(row["id"]==run_id and row["group_id"]==group and row["status"]==expected
             and row["started_at"] is not None and row["completed_at"] is not None
             and row["agent_member_id"]==agent_id and row["adapter"]=="mock"
             and row["sender_member_id"]!=agent_id and row["sender_active"]==0 and row["sender_login"] is None
             and row["root_parent"] is None and row["output_parent"]==run_id
             and row["root_message_id"]==observed["rootMessageId"] and
             ((bool(row["error_message"])) == (expected=="failed")),
             "native database links, actor separation or terminal fields differ")
        events={r["kind"] for r in lab.rows("SELECT kind FROM run_events WHERE run_id=?",(run_id,))}
        must({"queued","ohmybot_request","started",expected}<=events,"missing independent native started/terminal events")
        must(lab.ok("POST",paths[idx],dot,body)==observed,"terminal replay did not return unchanged receipt")
        details.append(dict(groupId=group,requestId=req,runId=run_id,agentId=agent_id,fixture=fixture,
                            status=expected,events=sorted(events),**{field:observed[field]}))
        lab.step(f"{fixture}: one native mock TaskRun, terminal {expected}, persisted receipt and native rows agree")
    must(lab.counts()[:4]==(baseline[0]+2,baseline[1]+2,baseline[2],baseline[3]+2),
         "unexpected native duplicate/side effects")
    return {"status":"PASS_STAGE1_LAB","checks":lab.log,"runs":details,
            "groups":[g1r,g2r],"probe":p,
            "profile":{k:profile[k] for k in ("botId","actorId","displayName","avatar","persona")},
            "counts":list(lab.counts()),
            "not_verified":["browser interaction","restart behavior","production"]}


def replay(lab, evidence, previous=None):
    expected=next(json.loads(line) for line in evidence.read_text(encoding="utf-8").splitlines()
                  if line.startswith("{"))
    must(expected["status"]=="PASS_STAGE1_LAB","base acceptance did not pass")
    if previous:
        old=previous.resolve(strict=True)
        must(old.is_relative_to(lab.dir) and old.stat().st_mode & 0o077 == 0,
             "only a local private previous fixture token is allowed")
        lab.deny("GET",BASE,old.read_text(encoding="utf-8").strip(),codes={401})
        lab.step("prior Dot token rejected after isolated rotation and restart")
    profile=lab.ok("GET",BASE,lab.dot)
    must(all(profile[k]==v for k,v in expected["profile"].items()),"profile changed after restart")
    must(list(lab.counts())==expected["counts"],"restart changed native persisted counts")
    for r in expected["groups"]:
        group=lab.ok("POST",BASE+"/groups",lab.dot,
                     {"requestId":r["requestId"],"name":r["groupName"]})
        must(group==r,"group replay changed after restart")
    probe=expected["probe"]
    p=lab.ok("GET",f"{BASE}/groups/{probe['groupId']}/receipts/{probe['requestId']}",lab.dot)
    must(p==probe,"probe receipt changed after restart")
    for r in expected["runs"]:
        route=f"{BASE}/groups/{r['groupId']}"
        read=lab.ok("GET",route+"/receipts/"+r["requestId"],lab.dot)
        post=lab.ok("POST",route+"/evaluations",lab.dot,
                    {"requestId":r["requestId"],"fixture":r["fixture"]})
        must(read==post and all(read[k]==v for k,v in r.items() if k not in ("events","fixture")),
             "terminal replay changed after restart")
    must(list(lab.counts())==expected["counts"],"replays added native rows after restart")
    lab.step("profile, two groups, probe and two terminal receipts survive restart; no new native row")
    return {"status":"PASS_STAGE1_RESTART_REPLAY","checks":lab.log,
            "retainedRunIds":[r["runId"] for r in expected["runs"]],
            "not_verified":["interruption during queued/running","browser interaction","production"]}


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--lab-dir",type=Path,required=True)
    p.add_argument("--pid",type=int,required=True)
    p.add_argument("--url",default="http://127.0.0.1:17462")
    p.add_argument("--timeout",type=int,default=25)
    p.add_argument("--replay-receipts",type=Path)
    p.add_argument("--previous-dot-file",type=Path)
    args=p.parse_args()
    lab=Lab(args)
    result = replay(lab,args.replay_receipts,args.previous_dot_file) if args.replay_receipts else run(lab,args.timeout)
    print(json.dumps(result,ensure_ascii=False))


if __name__=="__main__":
    main()

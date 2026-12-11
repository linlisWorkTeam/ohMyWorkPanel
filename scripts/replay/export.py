#!/usr/bin/env python3
"""Export one WorkPanel group's durable history from a read-only SQLite snapshot."""
import argparse
import json
import os
from pathlib import Path
import sqlite3
import sys
import time

THEMES = ("atlas", "cyberpunk", "industrial", "forge", "moss", "noir", "minimal")
FORMAT = "ohmyworkpanel.replay"


def columns(db, table):
    return {row["name"] for row in db.execute(f"PRAGMA table_info({table})")}


def web_review_events(db, group_id, events):
    """Older Web hosts log human review outside run_events. Recover only exact audit rows."""
    if not columns(db, "logs"):
        return []
    recorded = {(event["runId"], event["kind"]) for event in events}
    recovered = []
    for row in db.execute(
        """SELECT run.id AS runId, run.review_status AS decision, log.id, log.created_at
           FROM task_runs run JOIN logs log
             ON log.message = 'run ' || run.id || ' human review: ' || run.review_status
           WHERE run.group_id=? AND run.review_status IN ('approved','rejected')
             AND log.source='run' AND log.level='info' AND log.created_at >= run.created_at
           ORDER BY log.created_at, log.rowid""", (group_id,)
    ):
        kind = "review_" + row["decision"]
        key = (row["runId"], kind)
        if key in recorded:
            continue
        recorded.add(key)
        recovered.append({
            "id": "web-audit:" + row["id"], "runId": row["runId"], "kind": kind,
            "payload": json.dumps({"decision": row["decision"], "reviewer": "human",
                                   "source": "workpanel-web-audit"}, separators=(",", ":")),
            "createdAt": row["created_at"], "seq": None,
        })
    return recovered


def dataset(db, group_id, viewer, theme, layout="workbench", light=False):
    group = db.execute(
        "SELECT id, name, owner_member_id FROM groups WHERE id=?", (group_id,)
    ).fetchone()
    if group is None:
        raise ValueError("群 ID 不存在。先用 --list 查看。")
    members = [dict(row) for row in db.execute(
        """SELECT m.id, m.kind, m.display_name AS displayName, m.avatar_color AS avatarColor,
                  m.role_description AS roleDescription, p.adapter
           FROM members m LEFT JOIN agent_profiles p ON p.member_id=m.id
           WHERE m.group_id=? ORDER BY m.created_at, m.rowid""", (group_id,)
    )]
    viewer = viewer or group["owner_member_id"]
    if viewer and not any(row["id"] == viewer for row in members):
        raise ValueError("所选观看者不属于这个群。")

    messages = [dict(row) for row in db.execute(
        """SELECT id, sender_member_id AS senderMemberId, parent_run_id AS parentRunId,
                  content, status, created_at AS createdAt
           FROM messages WHERE group_id=? ORDER BY created_at, rowid""", (group_id,)
    )]
    run_columns = columns(db, "task_runs")
    phase = "phase" if "phase" in run_columns else "NULL"
    phase_time = "phase_updated_at" if "phase_updated_at" in run_columns else "NULL"
    runs = [dict(row) for row in db.execute(
        f"""SELECT id, root_message_id AS rootMessageId, agent_member_id AS agentMemberId,
                   parent_run_id AS parentRunId, depth, status, output_message_id AS outputMessageId,
                   error_message AS errorMessage, review_status AS reviewStatus,
                   reviewer_member_id AS reviewerMemberId, created_at AS createdAt,
                   started_at AS startedAt, completed_at AS completedAt, {phase} AS phase,
                   {phase_time} AS phaseUpdatedAt
            FROM task_runs WHERE group_id=? ORDER BY created_at, rowid""", (group_id,)
    )]
    event_columns = columns(db, "run_events")
    seq = "e.seq" if "seq" in event_columns else "NULL"
    events = [dict(row) for row in db.execute(
        f"""SELECT e.id, e.run_id AS runId, e.kind, e.payload, e.created_at AS createdAt, {seq} AS seq
            FROM run_events e JOIN task_runs r ON r.id=e.run_id
            WHERE r.group_id=? ORDER BY e.created_at, e.rowid""", (group_id,)
    )]
    events.extend(web_review_events(db, group_id, events))
    events.sort(key=lambda event: event["createdAt"])
    attachments = [dict(row) for row in db.execute(
        """SELECT a.id, a.message_id AS messageId, a.file_name AS fileName,
                  a.mime_type AS mimeType, a.file_size AS size, a.created_at AS createdAt
           FROM message_attachments a JOIN messages m ON m.id=a.message_id
           WHERE m.group_id=? ORDER BY a.created_at, a.rowid""", (group_id,)
    )] if columns(db, "message_attachments") else []
    return {
        "format": FORMAT, "version": 1, "provenance": "workpanel-export",
        "exportedAt": time.time_ns() // 1_000_000, "theme": theme, "layout": layout, "light": light,
        "group": {"id": group["id"], "name": group["name"]},
        "viewerMemberId": viewer, "members": members, "messages": messages,
        "runs": runs, "runEvents": events, "attachments": attachments,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--db", required=True, type=Path, help="WorkPanel SQLite 路径")
    parser.add_argument("--list", action="store_true", help="只列出群 ID 和名称")
    parser.add_argument("--group", help="精确群 ID")
    parser.add_argument("--viewer", help="观看者成员 ID，默认群主")
    parser.add_argument("--layout", choices=("workbench", "classic"), default="workbench")
    parser.add_argument("--light", action="store_true", help="使用工作台浅色模式")
    parser.add_argument("--theme", choices=THEMES, default="cyberpunk")
    parser.add_argument("--out", type=Path, help="输出路径，后缀 .wpreplay.json；不会覆盖")
    args = parser.parse_args()
    if not args.list and not (args.group and args.out):
        parser.error("指定 --list，或同时传入 --group 和 --out")
    try:
        uri = args.db.resolve(strict=True).as_uri() + "?mode=ro"
        conn = sqlite3.connect(uri, uri=True, timeout=5)
        try:
            conn.row_factory = sqlite3.Row
            conn.execute("PRAGMA query_only=ON")
            conn.execute("BEGIN")
            if args.list:
                for row in conn.execute("SELECT id, name FROM groups ORDER BY created_at, id"):
                    print(row["id"], json.dumps(row["name"], ensure_ascii=False), sep="\t")
                return 0
            replay = dataset(conn, args.group, args.viewer, args.theme, args.layout, args.light)
        finally:
            conn.close()
        # Private by default; refuse existing files and symlinks.
        fd = os.open(args.out, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as out:
            json.dump(replay, out, ensure_ascii=False, separators=(",", ":"))
            out.write("\n")
        print(f'导出：{len(replay["messages"])} 条消息、{len(replay["runs"])} 次运行、{len(replay["runEvents"])} 个事件。')
        return 0
    except (sqlite3.Error, OSError, ValueError) as error:
        print(f"导出失败：{error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())

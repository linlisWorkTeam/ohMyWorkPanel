"""Exercise exporter against current native schema (including hot-window overflow)."""
import json
from pathlib import Path
import re
import sqlite3
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
COMMAND = [sys.executable, str(ROOT / "scripts/replay/export.py")]


class ExportTest(unittest.TestCase):
    def test_full_scoped_snapshot(self):
        with tempfile.TemporaryDirectory() as tmp:
            file = Path(tmp) / "active.sqlite3"
            out = Path(tmp) / "group.wpreplay.json"
            with sqlite3.connect(file) as conn:
                conn.execute("PRAGMA journal_mode=WAL")
                source = (ROOT / "src-tauri/src/db.rs").read_text()
                tables = ("groups", "members", "agent_profiles", "messages",
                          "task_runs", "run_events", "message_attachments", "users")
                for table in tables:
                    statement = re.search(rf"CREATE TABLE IF NOT EXISTS {table} \([\s\S]+?\n        \);", source)
                    self.assertIsNotNone(statement, table)
                    conn.execute(statement.group(0))
                conn.execute("ALTER TABLE run_events ADD COLUMN seq INTEGER")
                conn.execute("ALTER TABLE task_runs ADD COLUMN phase TEXT")
                conn.execute("ALTER TABLE task_runs ADD COLUMN phase_updated_at INTEGER")
                for group in ("selected", "elsewhere"):
                    conn.execute("INSERT INTO groups VALUES (?,?,?,?,?,?,?,?)", (group, group, "/secret/path", group, None, 1, "private-config", None))
                    conn.execute("INSERT INTO members VALUES (?,?,?,?,?,?,?,?)", (group, group, "agent", group, "#456789", "owner", 0, 1))
                conn.execute("INSERT INTO agent_profiles VALUES (?,?,?,?,?)", ("selected", "mock", "/secret/cli", "ready", 1))
                conn.execute("INSERT INTO users VALUES (?,?,?,?)", ("secret", "secret-user", "secret-hash", 1))
                for i in range(125):
                    mid, rid = f"m{i}", f"r{i}"
                    conn.execute("INSERT INTO messages VALUES (?,?,?,?,?,?,?)", (mid, "selected", "selected", rid, f"reply-{i}", "completed", 100+i))
                    conn.execute("INSERT INTO task_runs VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                                 (rid, "selected", mid, "selected", None, 0, "completed", mid, None, None, None, 100+i, 100+i, 100+i, "completed", 100+i))
                    conn.execute("INSERT INTO run_events VALUES (?,?,?,?,?,?)", (f"e{i}", rid, "delta", '{"delta":"first"}', 100+i, 1))
                conn.execute("INSERT INTO messages VALUES (?,?,?,?,?,?,?)", ("foreign", "elsewhere", "elsewhere", None, "foreign-body", "completed", 101))
                conn.execute("INSERT INTO message_attachments VALUES (?,?,?,?,?,?,?)", ("attachment", "m0", "a.txt", "text/plain", b"no binary", 9, 123))
                logger = (ROOT / "src-tauri/src/operations/logger.rs").read_text()
                table = re.search(r"CREATE TABLE IF NOT EXISTS logs \([\s\S]+?\);", logger)
                self.assertIsNotNone(table)
                conn.execute(table.group(0))
                conn.execute("UPDATE task_runs SET status='changes_requested',review_status='rejected' WHERE id='r1'")
                conn.execute("UPDATE task_runs SET review_status='approved' WHERE id='r2'")
                for log_id, message, at in (
                    ("keep", "run r1 human review: rejected", 110),
                    ("dup", "run r2 human review: approved", 111),
                    ("skip", "not a WorkPanel review record", 112),
                ):
                    conn.execute("INSERT INTO logs VALUES (?,?,?,?,?,?)", (log_id, "info", "run", message, "other-log-private", at))
                conn.execute("INSERT INTO run_events VALUES (?,?,?,?,?,?)", ("desktop-review", "r2", "review_approved", "{}", 111, 2))
                conn.commit()
                before = file.read_bytes()
                args = [*COMMAND, "--db", str(file), "--group", "selected", "--out", str(out)]
                listed = subprocess.check_output([*COMMAND, "--db", str(file), "--list"], text=True)
                self.assertIn('selected\t"selected"', listed)
                subprocess.run(args, check=True, capture_output=True)
                raw = out.read_text()
                replay = json.loads(raw)
                self.assertEqual(file.read_bytes(), before)
                self.assertEqual(replay["provenance"], "workpanel-export")
                self.assertEqual(replay["members"][0]["adapter"], "mock")
                for key in ("messages", "runs"):
                    self.assertEqual(len(replay[key]), 125)
                self.assertEqual(len(replay["runEvents"]), 127)
                web = [event for event in replay["runEvents"] if event["id"].startswith("web-audit:")]
                self.assertEqual(len(web), 1)
                self.assertEqual((web[0]["runId"], web[0]["kind"], web[0]["createdAt"]), ("r1", "review_rejected", 110))
                self.assertEqual(json.loads(web[0]["payload"])["source"], "workpanel-web-audit")
                self.assertEqual(replay["messages"][0]["id"], "m0")
                self.assertEqual(replay["attachments"][0]["fileName"], "a.txt")
                for blocked in ("foreign-body", "secret/path", "secret/cli", "secret-hash", "no binary", "private-config", "other-log-private"):
                    self.assertNotIn(blocked, raw)
                self.assertNotEqual(subprocess.run(args, capture_output=True).returncode, 0)
                self.assertEqual(out.read_text(), raw)


if __name__ == "__main__":
    unittest.main()

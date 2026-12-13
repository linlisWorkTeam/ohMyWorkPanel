// Isolated Web fixtures must not launch any CLI installed on the host.
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";

export function seedProjects(dir, ids) {
  const db = new DatabaseSync(join(dir, "data", "ohmyworkpanel.sqlite3"));
  try {
    db.exec("PRAGMA busy_timeout=5000");
    for (const id of ids) {
      db.prepare(`INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at,group_kind)
        VALUES(?,?,?,?,?,1,'project')`).run(id, id, dir, id + "-owner", id + "-agent");
      db.prepare(`INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
        VALUES(?,?,'user','Owner','','',1,'seed-user-root')`).run(id + "-owner", id);
      db.prepare(`INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
        VALUES(?,?,'agent','Offline','','',1)`).run(id + "-agent", id);
      db.prepare(`INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
        VALUES(?,'mock','ready',1)`).run(id + "-agent");
    }
  } finally {
    db.close();
  }
}

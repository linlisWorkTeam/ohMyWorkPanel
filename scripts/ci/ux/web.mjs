import { scenario } from "./fixture.mjs";

// Keep the invite flow separate. An admin-only request by a guest must be
// noticed even if the UI subsequently swallows the error.
export function webFixture(kind) {
  const cloud = kind === "cloud";
  const { main, invoke } = scenario();
  const member = main.members.find(m => m.id === "peer");
  member.authUserId = "demo-peer";
  const auth = cloud ? { username: "root", user_id: "seed-user-root", isAdmin: true } : { username: "zhou", user_id: member.authUserId, isAdmin: false };
  const calls = [];
  let accepted = false;
  let setup = cloud;
  function respond(method, path) {
    const operation = method + " " + path;
    calls.push(operation);
    if (cloud && operation === "GET /api/auth/setup" && calls.length === 1) return { httpStatus: 503 };
    if (cloud && operation === "POST /api/auth/setup" && setup) {
      setup = false;
      return { required: false };
    }
    if (cloud) {
      switch (operation) {
        case "GET /api/settings": return invoke("get_runtime_settings");
        case "GET /api/agent-models": return { adapters: {} };
        case "GET /api/preset-roles": return invoke("get_preset_roles_command");
        case "GET /api/metrics/alerts": return invoke("monitor_alerts");
      }
    }
    switch (operation) {
      case "GET /api/auth/setup": return { required: setup };
      case "POST /api/auth/login": return { ...auth, token: "synthetic-ux-session" };
      case "GET /api/auth/verify": return { ...auth, sub: auth.user_id };
      case "GET /api/invites/ux-demo": return { valid: !accepted, groupName: main.group.name,
        displayName: member.displayName, expiresAt: 0 };
      case "POST /api/invites/ux-demo/accept":
        if (accepted) throw new Error("Duplicate invite acceptance");
        accepted = true;
        return member;
      case "GET /api/groups": return [main.group];
      case "GET /api/groups/main": return main;
      case "GET /api/group-profiles": return [{ groupId: "main", name: main.group.name, canEdit: cloud, canManage: cloud }];
      case "GET /api/groups/main/version-board": return { ...invoke("get_version_board"), canManage: cloud };
      case "GET /api/presence": return { onlineUserIds: [member.authUserId] };
      case "GET /api/groups/main/runs/active":
      case "GET /api/groups/main/goals":
      case "GET /api/groups/main/account-profiles":
      case "GET /api/groups/main/worker-profiles":
      case "GET /api/groups/main/waiting-requests":
      case "GET /api/notifications": return [];
      default: throw new Error("Unexpected Web operation: " + operation);
    }
  }
  return { calls, respond, main };
}

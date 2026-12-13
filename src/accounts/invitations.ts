import type { api } from "../api-web";

export function normalizeCode(value: string): string | null {
  const token = value.trim();
  return /^[A-Za-z0-9_-]+$/.test(token) ? token : null;
}

export function inviteLifetime(expiresAt: number) {
  return expiresAt === 0
    ? "仅可使用一次，长期有效"
    : "链接有效期至 " + new Date(expiresAt).toLocaleString("zh-CN");
}

/** Registration already binds the account. For login, publish the session only after acceptance. */
export async function joinInvitation(
  client: Pick<typeof api, "login" | "register" | "acceptInvite">,
  mode: "login" | "register", token: string, username: string, password: string,
) {
  if (mode === "register") return client.register(username.trim(), password, token);
  const auth = await client.login(username.trim(), password);
  await client.acceptInvite(token, auth.token);
  return auth;
}

export function invalidInviteNotice(reason?: string | null) {
  if (reason?.includes("已归档")) return "群已归档，请先恢复群。恢复后可重新打开尚未撤销的邀请。";
  return (reason || "邀请无效").replace(/。$/, "") + "。请联系群管理员重新发送邀请。";
}

// A link may have become unavailable while its landing page was open.
// Registration and acceptance still validate membership atomically on the server.
export async function joinCurrentInvitation(
  client: Pick<typeof api, "login" | "register" | "acceptInvite" | "getInvitePreview">,
  mode: "login" | "register", token: string, username: string, password: string,
) {
  const preview = await client.getInvitePreview(token);
  if (!preview.valid) return { blocked: preview };
  try {
    return { auth: await joinInvitation(client, mode, token, username, password) };
  } catch (reason) {
    const latest = await client.getInvitePreview(token).catch(() => null);
    if (latest && !latest.valid) return { blocked: latest };
    throw reason;
  }
}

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

import type { api } from "../api";

type Login = typeof api.login;
export type CloudAuth = Awaited<ReturnType<Login>>;

const endpoint = "/api/auth/setup";
const passwordRule = "请设置至少 16 个 UTF-8 字节的非空白密码。";

export async function cloudSetupRequired(): Promise<boolean> {
  const response = await fetch(endpoint, { cache: "no-store", redirect: "error" });
  if (response.ok) {
    const data = await response.json();
    if (typeof data?.required === "boolean") return data.required;
  }
  throw new Error("无法检查云端管理员状态。");
}

/** Never forward a setup secret to another URL or render raw server errors. */
export async function claimCloudAdmin(
  code: string, password: string, confirmation: string, login: Login,
): Promise<{ auth: CloudAuth } | { message: string }> {
  code = code.trim();
  if (!code) throw new Error("请输入服务器上的设置码。");
  if (!password.trim() || new TextEncoder().encode(password).length < 16) throw new Error(passwordRule);
  if (password !== confirmation) throw new Error("两次输入的密码不一致。");

  const response = await fetch(endpoint, {
    method: "POST",
    cache: "no-store",
    redirect: "error",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ code, password }),
  }).catch(() => null);
  if (response?.status === 409) return { message: "管理员已设置，请使用已有账号登录。" };
  if (response?.status === 403) throw new Error("设置码无效。请重新读取服务器上的 web-setup-code 文件。");
  if (response?.status === 400) throw new Error(passwordRule);
  const state = response?.ok ? await response.json().catch(() => null) : null;
  if (state?.required !== false) throw new Error("暂时无法确认设置结果，请检查网络并刷新页面。");
  try {
    return { auth: await login("root", password) };
  } catch {
    return { message: "管理员已创建，请使用 root 和刚设置的密码登录。" };
  }
}

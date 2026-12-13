import { renderToStaticMarkup as render } from "react-dom/server";
import { afterEach, expect, it, vi } from "vitest";
import { webAccounts } from "../api-web";

const avatar = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAAAAACPAi4CAAAAG0lEQVR4nO3BgQAAAADDoPlT3+AEVQEAAAB8AxBAAAFGOA0dAAAAAElFTkSuQmCC";
const profile = { nickname: "新昵称", avatar };
const cleared = { nickname: "", avatar: null };
afterEach(() => vi.unstubAllGlobals());

it("reads and updates self only and scopes all visible profiles by group", async () => {
  const entries = [{ memberId: "guest", ...profile }];
  const fetch = vi.fn().mockResolvedValueOnce(Response.json(profile))
    .mockResolvedValueOnce(Response.json(cleared)).mockResolvedValueOnce(Response.json(entries));
  vi.stubGlobal("fetch", fetch);
  expect(await webAccounts.profile()).toEqual(profile);
  expect(await webAccounts.saveProfile({ ...cleared, ...{ userId: "someone-else" } })).toEqual(cleared);
  expect(await webAccounts.profiles("one/two")).toEqual(entries);
  expect(fetch.mock.calls.map(([url, init]) => [url, init.method ?? "GET", init.body, init.cache])).toEqual([
    ["/api/account/profile", "GET", undefined, "no-store"],
    ["/api/account/profile", "PUT", JSON.stringify(cleared), "no-store"],
    ["/api/groups/one%2Ftwo/account-profiles", "GET", undefined, "no-store"],
  ]);
});

it("validates Unicode length and rejects control characters, remote and oversized images before saving", async () => {
  const fetch = vi.fn().mockResolvedValue(Response.json(profile));
  vi.stubGlobal("fetch", fetch);
  for (const nickname of ["🚀".repeat(33), "昵称\n", "昵称\u0080"]) {
    await expect(webAccounts.saveProfile({ nickname, avatar })).rejects.toThrow();
  }
  for (const image of ["https://example.test/avatar.png", "data:image/jpeg;base64,AA==", avatar + "AAAA".repeat(11000)]) {
    await expect(webAccounts.saveProfile({ nickname: "", avatar: image })).rejects.toThrow();
  }
  expect(fetch).not.toHaveBeenCalled();
  const nickname = "🚀".repeat(32);
  await webAccounts.saveProfile({ nickname: " " + nickname + " ", avatar });
  expect(JSON.parse(fetch.mock.calls[0][1].body)).toEqual({ nickname, avatar });
});

it("offers preview, cancellation, explicit save and reset", async () => {
  const { ProfileForm } = await import("./ProfileDialog");
  const html = render(<ProfileForm initial={profile} client={webAccounts} close={() => {}} saved={() => {}} />);
  for (const text of ["上传头像", "昵称", "清除头像", "恢复默认", "取消", "保存资料", "头像预览", avatar]) {
    expect(html).toContain(text);
  }
  expect(html).toContain('accept="image/png,image/jpeg,image/webp"');
});

it("rejects unsupported or mislabeled files and crops local images at the center", async () => {
  const { prepareAvatar } = await import("./profile");
  const bitmap = { width: 201, height: 101, close: vi.fn() };
  const decode = vi.fn(async () => bitmap);
  const drawImage = vi.fn();
  const canvas = { width: 0, height: 0, getContext: () => ({ drawImage }), toDataURL: vi.fn(() => avatar) };
  vi.stubGlobal("createImageBitmap", decode);
  vi.stubGlobal("document", { createElement: () => canvas });
  for (const type of ["image/png", "image/gif", "image/jpeg", "image/webp"]) {
    await expect(prepareAvatar(new Blob(["<svg/>"], { type }))).rejects.toThrow();
  }
  await expect(prepareAvatar(new Blob([new Uint8Array(5 * 1024 * 1024 + 1)], { type: "image/png" }))).rejects.toThrow();
  expect(decode).not.toHaveBeenCalled();
  const bytes = Uint8Array.from(atob(avatar.split(",")[1]), c => c.charCodeAt(0));
  expect(await prepareAvatar(new Blob([bytes], { type: "image/png" }))).toBe(avatar);
  expect(drawImage).toHaveBeenCalledWith(bitmap, 50, 0, 101, 101, 0, 0, 64, 64);
  expect([canvas.width, canvas.height]).toEqual([64, 64]);
  expect(bitmap.close).toHaveBeenCalledOnce();
  for (const [type, header] of [["image/jpeg", "\xff\xd8\xff"], ["image/webp", "RIFF1234WEBP"]]) {
    const input = new Blob([Uint8Array.from(header, c => c.charCodeAt(0))], { type });
    expect(await prepareAvatar(input)).toBe(avatar);
  }
  decode.mockRejectedValueOnce(new Error("invalid bitmap"));
  await expect(prepareAvatar(new Blob([bytes], { type: "image/png" }))).rejects.toThrow();
  expect(drawImage).toHaveBeenCalledTimes(3);
});

it("never renders a remote URL returned instead of a local avatar", async () => {
  const bad = { ...profile, avatar: "https://example.test/avatar.png" };
  vi.stubGlobal("fetch", vi.fn().mockResolvedValueOnce(Response.json(bad))
    .mockResolvedValueOnce(Response.json([{ memberId: "id", ...bad }])));
  await expect(webAccounts.profile()).rejects.toThrow();
  await expect(webAccounts.profiles("g")).rejects.toThrow();
});

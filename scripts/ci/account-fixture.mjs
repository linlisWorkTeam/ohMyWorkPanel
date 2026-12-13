// Account checks require separate logins. Browser sign-in rotates the API
// session, so callers must use the new token after opening the page.
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";

export const secret = () => randomBytes(32).toString("hex");
export const button = (scope, name) => scope.getByRole("button", { name, exact: true });

export function accounts({ api, login, token, shared }) {
  const path = "/api/groups/" + shared.id;
  async function provision(username) {
    const password = secret();
    const member = await api(path + "/members", {
      token, body: {
        groupId: shared.id, kind: "user", displayName: username, roleDescription: "CI",
        loginUsername: username, loginPassword: password,
      },
    });
    return { username, password, id: member.id, ...(await login(username, password)) };
  }
  return provision;
}

export function accountPages({ browser, origin, errors, marker, groupId, onRequest }) {
  const loginPath = "/api/auth/login";
  async function open(person, legacy, archived = false) {
    const page = await browser.newPage({ serviceWorkers: "block", viewport: { width: 1800, height: 980 } });
    if (onRequest) page.on("request", onRequest);
    page.setDefaultTimeout(15000);
    page.on("pageerror", e => errors.push(e.name));
    await page.route("**/*", route => new URL(route.request().url()).origin === origin
      ? route.continue() : route.abort());
    await page.goto(origin + (legacy ? "/?design=legacy" : "/"));
    await page.locator('.auth-form input[autocomplete="username"]').fill(person.username);
    await page.locator('.auth-form input[type="password"]').fill(person.password)
      .catch(() => { throw Error("Could not enter temporary password"); });
    const [response] = await Promise.all([
      page.waitForResponse(origin + loginPath),
      page.locator('.auth-form button[type="submit"]').click(),
    ]);
    assert.equal(response.status(), 200);
    person.token = (await response.json()).token;
    if (groupId) {
      if (archived) await button(page, "已归档").click();
      await page.locator('[data-group-id="' + groupId + '"]').first().click();
    }
    await page.getByText(marker, { exact: true }).first().waitFor();
    return page;
  }
  return open;
}

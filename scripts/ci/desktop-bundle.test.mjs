import { test } from "vitest"
import assert from "node:assert/strict"
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { captureDesktop } from "./desktop-bundle.mjs"

test("reloads and lazy requests keep the desktop bundle after a Web rebuild", () => {
  const dir = mkdtempSync(join(tmpdir(), "panel-desktop-build-"))
  const write = (name, value) => writeFileSync(join(dir, name), value)
  try {
    mkdirSync(join(dir, "assets"))
    write("index.html", '<script type="module" src="/assets/main.js"></script><link href="/assets/theme.css">')
    write("assets/main.js", 'invoke("desktop_startup")')
    assert.throws(() => captureDesktop(dir), /theme.css/)
    write("assets/theme.css", "body{}")
    write("assets/lazy.js", "desktop")
    const snapshot = captureDesktop(dir)
    write("assets/main.js", 'fetch("/api/auth/login")')
    write("assets/lazy.js", "web")
    assert.throws(() => captureDesktop(dir), /Expected a desktop bundle/)
    write("index.html", "web")
    assert.match(snapshot.get("index.html").body.toString(), /main.js/)
    assert.match(snapshot.get("assets/main.js").body.toString(), /desktop_startup/)
    assert.equal(snapshot.get("assets/lazy.js").body.toString(), "desktop")
    assert.equal(snapshot.has("../package.json"), false)
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})

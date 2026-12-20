// The Web build can replace dist while the browser reloads or requests lazy chunks.
import { readFileSync, readdirSync } from "node:fs"
import { extname, join } from "node:path"

const mime = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".svg": "image/svg+xml",
}

export function captureDesktop(dir = "dist") {
  return captureBundle(dir, false)
}

export function captureWeb(dir) {
  return captureBundle(dir, true)
}

function captureBundle(dir, web) {
  const bundle = new Map()
  function add(name) {
    const body = readFileSync(join(dir, name))
    bundle.set(name, { body, contentType: mime[extname(name)] ?? "application/octet-stream" })
  }
  add("index.html")
  const html = bundle.get("index.html").body.toString()
  const entry = html.match(/<script\b[^>]*\bsrc=["']\/?(assets\/[\w.-]+\.js)["']/)?.[1]
  for (const file of readdirSync(join(dir, "assets"), { withFileTypes: true })) {
    if (file.isFile() && /^[\w.-]+$/.test(file.name)) add("assets/" + file.name)
  }
  const body = bundle.get(entry)?.body
  if (web && (!body?.includes("/api/auth/login") || body.includes("desktop_startup"))) {
    throw new Error("Expected a Web bundle in " + dir)
  }
  if (!web && !body?.includes("desktop_startup")) {
    throw new Error("Expected a desktop bundle in " + dir + ". Run pnpm run build before desktop-startup.mjs.")
  }
  for (const [, name] of html.matchAll(/(?:src|href)=["']\/?(assets\/[\w.-]+)["']/g)) {
    if (!bundle.has(name)) throw new Error("Incomplete " + (web ? "Web" : "desktop") + " bundle: " + name)
  }
  return bundle
}

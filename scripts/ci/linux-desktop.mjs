import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, copyFileSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

// Only check the ELF header here. An ET_DYN file can also be a shared
// library, so the actual unpacked executable must pass a separate launch test.
export function isLinuxX64(bytes) {
  if (!Buffer.isBuffer(bytes) || bytes.length < 64) return false;
  if (bytes.readUInt32BE(0) !== 0x7f454c46) return false;
  if (bytes[4] !== 2 || bytes[5] !== 1 || bytes[6] !== 1) return false;
  const type = bytes.readUInt16LE(16);
  return (type === 2 || type === 3) && bytes.readUInt16LE(18) === 62 && bytes.readUInt32LE(20) === 1;
}

function digest(path) {
  return createHash("sha256").update(readFileSync(path)).digest("hex");
}

export function packageDesktop(dir, binary) {
  const exe = "ohmyworkpanel";
  const filename = "ohmyworkpanel-desktop-linux-x64.tar.gz";
  const output = resolve("output/artifacts/desktop");
  const archive = join(output, filename);
  const stage = join(dir, "package");
  const extracted = join(dir, "extracted");
  assert.ok(isLinuxX64(readFileSync(binary)), "expected an x64 Linux desktop executable");
  assert.ok(statSync(binary).mode & 0o100, "build did not produce an executable");
  mkdirSync(output, { recursive: true });
  mkdirSync(stage);
  mkdirSync(extracted);
  copyFileSync(binary, join(stage, exe));
  chmodSync(join(stage, exe), 0o755);
  const epoch = execFileSync("git", ["show", "-s", "--format=%ct", "HEAD"], { encoding: "utf8" }).trim();
  assert.match(epoch, /^\d+$/);
  execFileSync("tar", ["--mtime=@" + epoch, "--owner=0", "--group=0", "--numeric-owner", "-czf", archive, "-C", stage, exe]);
  writeFileSync(join(output, "SHA256SUMS"), digest(archive) + "  " + filename + "\n");
  execFileSync("sha256sum", ["--check", "SHA256SUMS"], { cwd: output, stdio: "inherit" });
  execFileSync("tar", ["-xzf", archive, "-C", extracted]);
  const result = join(extracted, exe);
  assert.equal(digest(result), digest(binary), "unpacked binary differs from build");
  assert.ok(statSync(result).mode & 0o100, "archive lost the execute bit");
  return result;
}

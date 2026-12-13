import { test } from "vitest";
import assert from "node:assert/strict";
import { isLinuxX64 } from "./linux-desktop.mjs";

test("accept ELF64 x86-64 EXEC and DYN headers and reject foreign or truncated inputs", () => {
  const header = Buffer.alloc(64);
  header.set([0x7f, 0x45, 0x4c, 0x46, 2, 1, 1]);
  header.writeUInt16LE(2, 16);
  header.writeUInt16LE(62, 18);
  header.writeUInt32LE(1, 20);
  assert.equal(isLinuxX64(header), true);
  header.writeUInt16LE(3, 16);
  assert.equal(isLinuxX64(header), true);
  for (let length = 0; length < header.length; length++) {
    assert.equal(isLinuxX64(header.subarray(0, length)), false);
  }
  for (const [offset, value] of [[0, 0], [4, 1], [5, 2], [6, 0], [16, 1], [17, 1], [18, 183], [19, 1], [20, 0], [23, 1]]) {
    const invalid = Buffer.from(header);
    invalid[offset] = value;
    assert.equal(isLinuxX64(invalid), false, "incorrect ELF field at " + offset);
  }
});

import type { Member } from "../types";

export type WritePermission<Value, Input> = (member: Member, input: Input) => Promise<Value>;
export type ReadPermission<Value> = (groupId: string, memberId: string) => Promise<Value>;

// Each write consumes one read. A cancelled or obsolete editor must not apply a late result.
export function permissionSession<Value extends object, Input>(member: Member, read: ReadPermission<Value>, contract: {
  validate: (value: Value, member: Member) => Value;
  prepare: (next: Value, expected: Value) => Input;
  matches: (saved: Value, requested: Value) => boolean;
  conflict: string;
}) {
  let revision = 0;
  let snapshot: Value | undefined;
  function cancel() {
    ++revision;
    snapshot = undefined;
  }
  async function open() {
    cancel();
    const request = revision;
    try {
      const result = await read(member.groupId, member.id);
      if (request !== revision) return null;
      snapshot = contract.validate(result, member);
      return { ...snapshot };
    } catch (error) {
      if (request !== revision) return null;
      throw error;
    }
  }
  async function save(input: Value, update: WritePermission<Value, Input>) {
    if (!snapshot) throw new Error("请先读取成员权限。");
    const expected = snapshot;
    snapshot = undefined;
    const request = revision;
    const next = contract.validate(input, member);
    try {
      const response = await update(member, contract.prepare(next, expected));
      if (request !== revision) return false;
      const saved = contract.validate(response, member);
      if (!contract.matches(saved, next)) throw new Error("无法确认成员权限。");
      return true;
    } catch (error) {
      if (request !== revision) return false;
      if ((error instanceof Error ? error.message : error) === contract.conflict) return "conflict" as const;
      throw error;
    }
  }
  return { open, cancel, save };
}

import { useState } from "react";
import { ButtonGroup, UiButton } from "../components/ui";
import type { Group, Member } from "../types";
import { canRemoveWorker } from "./retirement";

export type RemoveMember = (member: Member, purge?: boolean) => void | Promise<string | undefined>;

export function WorkerRemoval({ group, member, onRemove }: {
  group: Group;
  member: Member;
  onRemove: RemoveMember;
}) {
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  if (!canRemoveWorker(group, member)) return null;
  const submit = async (purge: boolean) => {
    setBusy(true);
    setError(undefined);
    try {
      const message = await onRemove(member, purge);
      if (message) setError(message);
    } finally {
      setBusy(false);
    }
  };
  return <>
    <ButtonGroup align="start">
      {member.isActive && <UiButton disabled={busy} onClick={() => submit(false)}>移出群</UiButton>}
      <UiButton disabled={busy} variant="danger" onClick={() => submit(true)}>从名册清除</UiButton>
    </ButtonGroup>
    {error && <p role="alert">{error}</p>}
  </>;
}

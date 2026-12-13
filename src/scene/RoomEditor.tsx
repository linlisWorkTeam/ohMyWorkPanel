import { useState } from "react";
import { createPortal } from "react-dom";
import { api } from "../api";
import { ButtonGroup, UiButton } from "../components/ui/ButtonGroup";
import { FormField } from "../components/ui/FormField";
import { Modal } from "../components/ui/Modal";
import type { GroupState } from "../types";
import { PixelScene } from "./PixelScene";
import type { SceneAgent } from "./sceneModel";
import { accessories, canDecorate, layouts, roomDraft, seated, themes, tones, type Costume, type SceneRoom } from "./room";
import "./room.css";

export type RoomAccess = {
  viewerId?: string | null;
  onRefresh?: () => Promise<void> | void;
};
type Props = RoomAccess & { state: GroupState; agents: SceneAgent[] };

function Choice<K extends string>({ label, options, value, change }: {
  label: string; options: Record<K, string>; value: K; change: (value: K) => void;
}) {
  return <FormField label={label}>
    <select value={value} onChange={event => change(event.target.value as K)}>
      {(Object.keys(options) as K[]).map(key => <option key={key} value={key}>{options[key]}</option>)}
    </select>
  </FormField>;
}

export function RoomEditor({ state, viewerId, onRefresh, agents }: Props) {
  const [draft, edit] = useState<SceneRoom | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const { group, scene } = state;
  if (!onRefresh || !canDecorate(group, viewerId)) return null;
  const close = () => { if (!busy) edit(null); };
  const names = new Map(agents.map(a => [a.id, a.name]));
  const stale = draft && (draft.revision !== (scene?.revision ?? "") ||
    draft.actors.length !== names.size || draft.actors.some(a => !names.has(a.memberId)));
  const open = () => {
    edit(roomDraft(agents, scene));
    setError("");
  };
  const save = async () => {
    if (!draft || busy || stale) return;
    setBusy(true);
    setError("");
    try {
      await api.updateGroupScene(group.id, draft);
      await onRefresh();
      edit(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      await Promise.resolve().then(onRefresh).catch(() => undefined);
    } finally {
      setBusy(false);
    }
  };
  const change = (index: number, patch: Partial<Costume>) => {
    if (!draft) return;
    edit({ ...draft, actors: draft.actors.map((a, i) => i === index ? { ...a, ...patch } : a) });
  };
  const move = (from: number, to: number) => {
    if (!draft) return;
    const actors = draft.actors.slice();
    [actors[to], actors[from]] = [actors[from], actors[to]];
    edit({ ...draft, actors });
  };
  return <>
    <UiButton className="room-open" onClick={open}>布置场景</UiButton>
    {draft && createPortal(<Modal title="布置场景" onClose={close}>
      <div className="room-editor">
        <div className="room-preview">
          <PixelScene room={draft} agents={seated(agents, draft)} />
        </div>
        <fieldset disabled={busy || !!stale}>
          <legend>保存后全群可见，座次不影响任务顺序。</legend>
          <div className="room-options">
            <Choice label="房间主题" options={themes} value={draft.theme} change={theme => edit({ ...draft, theme })} />
            <Choice label="场景布局" options={layouts} value={draft.layout} change={layout => edit({ ...draft, layout })} />
          </div>
          {draft.actors.map((actor, i) => (
            <section key={actor.memberId} aria-label={names.get(actor.memberId)}>
              <strong>{i + 1} · {names.get(actor.memberId)}</strong>
              <ButtonGroup>
                <UiButton disabled={i === 0} onClick={() => move(i, i - 1)}>前移</UiButton>
                <UiButton disabled={i === draft.actors.length - 1} onClick={() => move(i, i + 1)}>后移</UiButton>
              </ButtonGroup>
              <div className="room-options">
                <Choice label="角色配色" options={tones} value={actor.tone} change={tone => change(i, { tone })} />
                <Choice label="头饰" options={accessories} value={actor.accessory} change={accessory => change(i, { accessory })} />
              </div>
            </section>
          ))}
        </fieldset>
        {(error || stale) && <p role="alert">{error || "场景或成员已更新，请关闭后重新布置。"}</p>}
        <ButtonGroup>
          <UiButton disabled={busy || !!stale} onClick={() => edit({ ...roomDraft(agents), revision: draft.revision })}>恢复默认</UiButton>
          <UiButton disabled={busy} onClick={close}>取消</UiButton>
          <UiButton variant="primary" disabled={busy || !!stale} onClick={() => void save()}>保存场景</UiButton>
        </ButtonGroup>
      </div>
    </Modal>, document.body)}
  </>;
}

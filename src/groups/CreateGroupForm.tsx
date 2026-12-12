import { useState, type FormEvent } from "react";
import { api, requiresAuth } from "../api";
import { Badge, ButtonGroup, FormField, UiButton } from "../components/ui";
import type { GroupState, PresetRole } from "../types";
import { ServerPathPicker } from "./ServerPathPicker";
import "./createGroupForm.css";

interface Props {
  ownerName: string;
  canCreateProject: boolean;
  roles: PresetRole[];
  onCreated: (state: GroupState) => void;
}

export function CreateGroupForm({ ownerName, canCreateProject, roles, onCreated }: Props) {
  const [kind, setKind] = useState<"project" | "chat">(canCreateProject ? "project" : "chat");
  const [workspace, setWorkspace] = useState("");
  const [selected, setSelected] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const project = kind === "project";
  // Keep click order even if the server returns an updated catalog in a different order.
  const team = selected.filter(name => roles.some(role => role.name === name));
  const incomplete = project && (!canCreateProject || !workspace || !team.length);

  function selectWorkspace(path: string) {
    setError("");
    setWorkspace(path);
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy || incomplete) return;
    const data = new FormData(event.currentTarget);
    const name = String(data.get("name") ?? "").trim();
    const owner = String(data.get("ownerName") ?? "").trim();
    if (!name || !owner) return setError("请填写群名称和群主名称。");
    setBusy(true);
    setError("");
    try {
      const state = await api.createGroup({
        name, ownerName: owner, groupKind: kind, workspacePath: project ? workspace : "",
        presetRoles: project ? team : undefined,
      });
      onCreated(state);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
      setBusy(false);
    }
  }

  return <form className="group-create" onSubmit={submit}>
    <fieldset disabled={busy}>
      <FormField label="群类型">
        <select value={kind} onChange={event => {
          setKind(event.target.value as "project" | "chat");
          selectWorkspace("");
          setSelected([]);
        }}>
          {canCreateProject && <option value="project">项目群</option>}
          <option value="chat">聊天群</option>
        </select>
      </FormField>
      <FormField label="群名称"><input name="name" required placeholder={project ? "官网改版" : "日常闲聊"} /></FormField>
      <FormField label="群主名称"><input name="ownerName" required defaultValue={ownerName} /></FormField>
      {project ? <>
        <section>
          <strong>{requiresAuth ? "服务器工作目录" : "本地工作目录"}</strong>
          <ServerPathPicker value={workspace} onChange={selectWorkspace} onBrowse={() => selectWorkspace("")} onError={setError} />
          {workspace && <p role="status">已选择 <code>{workspace}</code></p>}
        </section>
        <section>
          <div className="group-create-team">
            <strong>项目团队</strong>
            <UiButton type="button" size="sm" disabled={!roles.length}
              onClick={() => setSelected(roles.map(role => role.name))}>应用全员模板</UiButton>
          </div>
          {!roles.length && <p>暂无可用的 CLI Agent，请先检查运行环境。</p>}
          {roles.map(({ name, roleDescription }) => {
            const checked = team.includes(name);
            return <UiButton type="button" key={name} className="group-create-role" aria-pressed={checked}
              aria-label={name} onClick={() => setSelected(checked ? team.filter(n => n !== name) : [...team, name])}>
              <span>{name}{roleDescription && <small>{roleDescription}</small>}</span>
              {checked && <Badge tone="success">{team[0] === name ? "群管理员" : "已选择"}</Badge>}
            </UiButton>;
          })}
          {team.length > 0 && <FormField label="群管理员" hint="默认由第一位选中的 Agent 担任。更换管理员会将其排到首位。">
            <select value={team[0]} onChange={event => {
              const admin = event.target.value;
              setSelected([admin, ...team.filter(n => n !== admin)]);
            }}>
              {team.map(name => <option key={name} value={name}>{name}</option>)}
            </select>
          </FormField>}
        </section>
        <p>{incomplete ? "请选择工作目录和至少一位 CLI Agent。" : "创建后，团队将等待你发送第一条需求。"}</p>
      </> : <p>聊天群无需工作目录，创建后可添加聊天机器人。</p>}
      {error && <p role="alert">{error}</p>}
      <ButtonGroup align="stretch">
        <UiButton type="submit" variant="primary" disabled={busy || incomplete}>
          {busy ? "创建中…" : project ? "创建项目群" : "创建聊天群"}
        </UiButton>
      </ButtonGroup>
    </fieldset>
  </form>;
}

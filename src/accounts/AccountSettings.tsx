import { useEffect, useRef, useState, type FormEvent } from "react";
import { createPortal } from "react-dom";
import { webAccounts } from "../api";
import { Badge, ButtonGroup, FormField, Modal, PageSection, UiButton } from "../components/ui";
import { performAccountAction, type AccountAction, type AccountClient, type AccountSummary } from "./accountActions";
import { ProfileDialog } from "./ProfileDialog";
import { AccountRuns } from "./AccountRuns";
import "./accountSettings.css";

type Open = (action: AccountAction) => void;

export function AccountSettings({ isAdmin }: { isAdmin: boolean }) {
  if (!webAccounts) return null;
  return <WebAccountSettings key={isAdmin ? "admin" : "member"} client={webAccounts} isAdmin={isAdmin} />;
}

function WebAccountSettings({ client, isAdmin }: { client: AccountClient; isAdmin: boolean }) {
  const [action, setAction] = useState<AccountAction>();
  const [panel, setPanel] = useState<"profile" | "history">();
  const [notice, setNotice] = useState("");
  const [revision, setRevision] = useState(0);

  function open(next: AccountAction) {
    if (action || panel) return;
    setNotice("");
    setAction(next);
  }

  return (
    <div className="account-settings">
      <PageSection title="我的账号" aria-label="我的账号">
        <ButtonGroup align="start">
          <UiButton type="button" onClick={() => { setNotice(""); setPanel("profile"); }}>编辑资料</UiButton>
          <UiButton type="button" onClick={() => { setNotice(""); setPanel("history"); }}>任务历史</UiButton>
          <UiButton type="button" onClick={() => open({ kind: "change" })}>修改密码</UiButton>
          <UiButton type="button" onClick={() => open({ kind: "close" })}>注销账号</UiButton>
        </ButtonGroup>
      </PageSection>
      {notice && <p role="status">{notice}</p>}
      {isAdmin && (
        <AccountDirectory client={client} open={open} revision={revision} refresh={() => setRevision(n => n + 1)} />
      )}
      {panel === "history" && createPortal(
        <AccountRuns client={client} close={() => setPanel(undefined)} />, document.body,
      )}
      {panel === "profile" && createPortal(
        <ProfileDialog client={client} close={() => setPanel(undefined)} saved={() => {
          setPanel(undefined);
          setNotice("资料已保存。");
        }} />, document.body,
      )}
      {action && createPortal(
        <AccountDialog client={client} action={action} close={() => setAction(undefined)}
          complete={message => {
            setNotice(message);
            setAction(undefined);
            if ("account" in action) setRevision(n => n + 1);
          }} />, document.body,
      )}
    </div>
  );
}

function AccountDirectory({ client, open, revision, refresh }: {
  client: AccountClient; open: Open; revision: number; refresh: () => void;
}) {
  const [accounts, setAccounts] = useState<AccountSummary[]>([]);
  const [loading, setLoading] = useState(true);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let active = true;
    setLoading(true);
    setFailed(false);
    void client.list().then(result => {
      if (active) setAccounts(result);
    }).catch(() => {
      if (!active) return;
      setAccounts([]);
      setFailed(true);
    }).finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [client, revision]);

  return (
    <PageSection title="账号管理" aria-label="账号管理" aria-busy={loading}>
      <div className="account-line">
        <span>{loading ? "正在读取账号…" : "刷新以查看最新在线状态。"}</span>
        <UiButton type="button" disabled={loading} onClick={refresh}>刷新账号</UiButton>
      </div>
      {failed && <p role="alert">无法读取账号列表，请刷新重试。</p>}
      <div className="account-list">
        {!loading && accounts.map(account => <AccountRow key={account.id} account={account} open={open} />)}
      </div>
    </PageSection>
  );
}

export function AccountRow({ account, open }: { account: AccountSummary; open: Open }) {
  return (
    <article className="account-line" aria-label={account.username}>
      <div className="account-info">
        <strong>{account.username}</strong>
        {account.isSelf && <Badge>本人</Badge>}
        {account.disabled && <Badge tone="warning">已禁用</Badge>}
        {account.isAdmin && <Badge tone="accent">平台管理员</Badge>}
        <Badge tone={account.online ? "success" : "neutral"}>{account.online ? "在线" : "离线"}</Badge>
      </div>
      {!account.isSelf && (
        <ButtonGroup>
          <UiButton type="button" onClick={() => open({ kind: "reset", account })}>重置密码</UiButton>
          <UiButton type="button" onClick={() => open({ kind: "logout", account })}>强制登出</UiButton>
          {account.disabled ? (
            <UiButton type="button" onClick={() => open({ kind: "enable", account })}>启用账号</UiButton>
          ) : (
            <UiButton type="button" onClick={() => open({ kind: "disable", account })}>禁用账号</UiButton>
          )}
          <UiButton type="button" onClick={() => open({ kind: "delete", account })}>删除账号</UiButton>
        </ButtonGroup>
      )}
    </article>
  );
}

const labels = {
  close: ["注销账号", "确认注销"],
  delete: ["删除账号", "确认删除"],
  change: ["修改密码", "确认修改"],
  reset: ["重置密码", "确认重置"],
  logout: ["强制登出", "确认登出"],
  disable: ["禁用账号", "确认禁用"],
  enable: ["启用账号", "确认启用"],
};

export function AccountDialog({ client, action, close, complete }: {
  client: AccountClient; action: AccountAction; close: () => void; complete: (message: string) => void;
}) {
  const [busy, setBusy] = useState(false);
  const submitting = useRef(false);
  const [error, setError] = useState("");
  const [title, confirm] = labels[action.kind];
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting.current) return;
    submitting.current = true;
    const form = event.currentTarget;
    setError("");
    setBusy(true);
    try {
      const message = await performAccountAction(client, action, new FormData(form));
      form.reset();
      complete(message);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : "操作失败，请重试。");
    } finally {
      submitting.current = false;
      setBusy(false);
    }
  }

  return (
    <Modal title={title} onClose={() => { if (!busy) close(); }}>
      <form className="account-dialog" method="post" onSubmit={submit}>
        {action.kind === "close" || action.kind === "delete" ? (
          <>
            <p>{action.kind === "close" ? "确认永久注销自己的账号？" : <>确认永久删除 <strong>{action.account.username}</strong>？</>}此操作不可恢复，将立即撤销登录会话，原用户名不能再次注册。</p>
            <p>所有群里由该账号发起的等待任务都会取消，运行中的任务继续执行。保留历史消息和执行记录，原成员姓名会标记为已删除。</p>
            {action.kind === "close" ? (
              <FormField label="当前密码">
                <input name="currentPassword" type="password" required autoComplete="current-password" disabled={busy} />
              </FormField>
            ) : (
              <FormField label="确认用户名" hint="请输入要删除的账号的完整用户名。">
                <input name="username" required autoComplete="off" autoCapitalize="none" spellCheck={false} disabled={busy} />
              </FormField>
            )}
          </>
        ) : action.kind === "disable" ? (
          <>
            <p>确认禁用 <strong>{action.account.username}</strong>？禁用后将立即撤销登录会话，账号无法访问工作台或加入新群。</p>
            <p>所有群里由该账号发起的等待任务都会取消，运行中的任务继续执行。保留历史消息、执行记录和群成员关系。</p>
            <p>重新启用后需重新登录，已取消的任务不会恢复。</p>
          </>
        ) : action.kind === "enable" ? (
          <p>确认启用 <strong>{action.account.username}</strong>？对方需要重新登录，只能访问仍有权限的群。原会话和已取消的等待任务不会恢复。</p>
        ) : action.kind === "logout" ? (
          <p>确认强制登出 <strong>{action.account.username}</strong>？即使账号离线，现有会话也会失效，对方需要重新登录。</p>
        ) : (
          <>
            {action.kind === "change" ? (
              <FormField label="当前密码">
                <input name="currentPassword" type="password" required autoComplete="current-password" disabled={busy} />
              </FormField>
            ) : (
              <p>为 <strong>{action.account.username}</strong> 设置新密码。此操作会保留对方当前的登录会话。</p>
            )}
            <FormField label="新密码" hint="至少 16 个 UTF-8 字节，例如 16 个英文字母或 6 个常用汉字。">
              <input name="newPassword" type="password" required autoComplete="new-password" disabled={busy} />
            </FormField>
            <FormField label="确认新密码">
              <input name="confirmation" type="password" required autoComplete="new-password" disabled={busy} />
            </FormField>
          </>
        )}
        {error && <div role="alert">{error}</div>}
        <ButtonGroup>
          <UiButton type="button" disabled={busy} onClick={close}>取消</UiButton>
          <UiButton type="submit" variant={["logout", "disable", "delete", "close"].includes(action.kind) ? "danger" : "primary"} disabled={busy}>
            {busy ? "处理中…" : confirm}
          </UiButton>
        </ButtonGroup>
      </form>
    </Modal>
  );
}

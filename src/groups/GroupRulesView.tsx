import { lazy, Suspense } from "react";
import { UiButton } from "../components/ui";
import type { Group, Member } from "../types";
import { useGroupRules } from "./groupRules";

const GroupRulesForm = lazy(() => import("./GroupRulesForm").catch(() => ({
  default: () => <p role="alert">无法加载规则编辑器，请刷新页面。</p>,
})));

export type GroupRulesProps = {
  group: Group;
  members: Member[];
  onSaved: (groupId: string, announcement: string) => void;
};

export function GroupRulesView(props: GroupRulesProps) {
  return <CurrentRules key={JSON.stringify([props.group.id, !!props.group.archived])} {...props} />;
}

function CurrentRules(props: GroupRulesProps) {
  const { rules, error, retry } = useGroupRules(props.group.id);
  const loading = <p role="status">正在读取群规则…</p>;
  return (
    <section className="group-rules" aria-label="群规则">
      {rules ? (
        <Suspense fallback={loading}>
          <GroupRulesForm {...props} initial={rules} />
        </Suspense>
      ) : error ? (
        <div role="alert">{error} <UiButton onClick={retry}>重新加载</UiButton></div>
      ) : loading}
    </section>
  );
}

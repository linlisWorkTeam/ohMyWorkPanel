import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { ObservabilityPage } from "./ObservabilityPage";
import { LogsPanel } from "./LogsPanel";

it("keeps group experience accessible without mounting global log controls for non-admins", () => {
  const view = (isAdmin: boolean) => renderToStaticMarkup(
    <ObservabilityPage groupId="group" members={[]} ownerId="owner" isAdmin={isAdmin} onError={() => {}} />,
  );
  const guest = view(false);
  expect(guest).toContain("经验");
  expect(guest).not.toMatch(/日志|清空|全部级别|指标|全局任务监控|运维/);
  expect(view(true)).toContain("全部级别");
  expect(renderToStaticMarkup(<LogsPanel isAdmin={false} onError={() => {}} />)).toBe("");
});

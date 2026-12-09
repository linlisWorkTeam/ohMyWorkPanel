import type { Group } from "../types";

const RSI_GROUP_ID = "seed-group-ohmyworkpanel";

export function isRsiGroupId(id: string | null | undefined): boolean {
  return id === RSI_GROUP_ID;
}

export function workbenchGroupSelection(groups: Group[], preferredId?: string | null) {
  // Older servers can still include RSI in bootstrap responses.
  const visible = groups.filter((group) => !isRsiGroupId(group.id));
  return {
    groups: visible,
    selected: visible.find((group) => group.id === preferredId) ?? visible[0],
  };
}

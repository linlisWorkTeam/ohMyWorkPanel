import { expect, it } from "vitest";

import type { Group } from "../types";
import { workbenchGroupSelection } from "./workbenchGroups";

const business: Group = {
  id: "business",
  name: "ohMyWorkPanel",
  workspacePath: "/work",
  ownerMemberId: "owner",
  adminMemberId: null,
  createdAt: 1,
};
const seed = { ...business, id: "seed-group-ohmyworkpanel", archived: true };
const archived = { ...business, id: "other", isSystem: true, archived: true };

it("reconnect replaces a stale RSI selection with a visible business group", () => {
  expect(workbenchGroupSelection([seed, business, archived], seed.id)).toEqual({
    groups: [business, archived],
    selected: business,
  });
});

it("reconnect clears a stale RSI selection when there are no business groups", () => {
  expect(workbenchGroupSelection([seed], seed.id)).toEqual({ groups: [], selected: undefined });
});

it("reconnect retains the selected visible group, including archived groups", () => {
  expect(workbenchGroupSelection([business, archived], archived.id).selected).toEqual(archived);
});

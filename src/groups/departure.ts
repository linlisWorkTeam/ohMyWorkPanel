import type { AccountClient } from "../accounts/accountActions";
import { clearComposerDraft, composerDraftKey } from "../hooks/useComposerDraft";

function discardWorkspace(groupId: string, viewerId: string, reset: () => void) {
  // Unmount first, so the old composer's pending debounce cannot rewrite the draft.
  reset();
  clearComposerDraft(composerDraftKey(groupId, true, viewerId));
}

function channelFor(viewerId: string) {
  try {
    return new BroadcastChannel("ohmyworkpanel.membership." + viewerId);
  } catch {
    return null;
  }
}

export function watchDepartures(viewerId: string, reset: () => void) {
  const channel = channelFor(viewerId);
  if (!channel) return;
  channel.onmessage = ({ data }) => {
    if (typeof data === "string" && data) discardWorkspace(data, viewerId, reset);
  };
  return () => {
    channel.onmessage = null;
    channel.close();
  };
}

export async function leaveGroup(client: AccountClient, groupId: string, viewerId: string, reset: () => void) {
  await client.leave(groupId);
  // Announce before remounting so the replacement workspace cannot receive its own event.
  const channel = channelFor(viewerId);
  try {
    channel?.postMessage(groupId);
  } catch {
    // Cross-tab delivery is optional. Local cleanup must still run after server success.
  } finally {
    channel?.close();
    discardWorkspace(groupId, viewerId, reset);
  }
}

import type { CampaignExport, ContentCampaign, CreateCampaignInput } from "./types";

// Keep the old client contract without exposing a route or invoking the desktop plugin.
const disabled = () => Promise.reject(new Error("项目宣传功能已停用。"));
export const disabledCampaigns: {
  createMarketingCampaign(input: CreateCampaignInput): Promise<ContentCampaign>;
  listMarketingCampaigns(groupId: string): Promise<ContentCampaign[]>;
  getMarketingCampaign(campaignId: string): Promise<ContentCampaign>;
  reviseMarketingCampaign(campaignId: string, actorMemberId: string, feedback: string): Promise<ContentCampaign>;
  approveMarketingCampaign(campaignId: string, actorMemberId: string): Promise<ContentCampaign>;
  exportMarketingCampaign(campaignId: string): Promise<CampaignExport>;
} = {
  createMarketingCampaign: disabled,
  listMarketingCampaigns: disabled,
  getMarketingCampaign: disabled,
  reviseMarketingCampaign: disabled,
  approveMarketingCampaign: disabled,
  exportMarketingCampaign: disabled,
};

// A reply's reference is inserted before the original command. Ordinary paths,
// examples in prose and non-command prefixes are still regular messages.
export function isRetiredCommand(content: string) {
  let text = content.trimStart();
  const reply = /^\[引用消息 ([^\s[\]]{1,128})\]\r?\n/.exec(text);
  if (reply && new TextEncoder().encode(reply[1]).length <= 128) {
    text = text.slice(reply[0].length).trimStart();
  }
  return /^\/market(?:\s|$)/.test(text);
}

export const rejectRetiredCommand = () => Promise.reject(new Error("该命令已停用。"));

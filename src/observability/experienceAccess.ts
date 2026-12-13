import type { SaveExperienceInput } from "../types";

// Keep old callers compatible without letting any client bypass the group request.
const requireRequest = () => Promise.reject(new Error("请在“项目知识”中向本群管理员 Agent 发送维护请求。"));
export const disabledExperienceWrites: {
  saveExperience(input: SaveExperienceInput): Promise<string>;
  deleteExperience(id: string): Promise<boolean>;
} = { saveExperience: requireRequest, deleteExperience: requireRequest };

import { normalizedModel, supportsCliModel } from "./modelChoice";
import { isBuiltinAgent } from "../agents/adaptersCatalog";

export type AddMemberInput = {
  groupId: string;
  kind: "user" | "agent" | "chatbot";
  displayName: string;
  roleDescription: string;
  avatarColor?: string;
  adapter?: string;
  executablePath?: string;
  chatbotProvider?: "opencode-go" | "deepseek" | "custom";
  apiKey?: string;
  apiUrl?: string;
  model?: string;
  loginUsername?: string;
  loginPassword?: string;
  existingAuthUserId?: string;
  invite?: boolean;
  // Keep old callers type-compatible but reject remote credentials before IPC or HTTP.
  connecterBaseUrl?: string;
  connecterEnv?: string;
  connecterGroupRef?: string;
  connecterTargetSubjectId?: string;
  connecterBearer?: string;
};

export function memberInput(input: AddMemberInput, transport: "desktop" | "web" = "desktop"): AddMemberInput {
  if (Object.keys(input).some(key => key.toLowerCase().startsWith("connecter"))) {
    throw new Error("远程成员接入已停用。");
  }
  const { groupId, kind, displayName, roleDescription, avatarColor, adapter } = input;
  const model = normalizedModel(input.model ?? null) ?? undefined;
  const base = { groupId, kind, displayName, roleDescription, avatarColor };
  if (kind === "agent") {
    if (!isBuiltinAgent(adapter)) throw new Error("仅支持内置本地 Agent。");
    if (model && !supportsCliModel(adapter)) throw new Error("该工具不能指定模型。");
    if (transport === "web" || adapter === "mock") {
      if (input.executablePath?.trim()) throw new Error("此处不能指定可执行文件路径。");
      return { ...base, adapter, model };
    }
    return { ...base, adapter, executablePath: input.executablePath, model };
  }
  if (adapter !== undefined) throw new Error("仅 Agent 成员可以指定适配器。");
  if (kind === "chatbot") {
    const { chatbotProvider, apiKey, apiUrl } = input;
    if (!apiKey?.trim() || !["opencode-go", "deepseek", "custom"].includes(chatbotProvider ?? "")) {
      throw new Error("请为聊天机器人选择服务商并填写 API Key。");
    }
    return { ...base, chatbotProvider, apiKey, apiUrl, model };
  }
  if (kind !== "user") throw new Error("不支持此成员类型。");
  const { loginUsername, loginPassword, existingAuthUserId, invite } = input;
  return { ...base, loginUsername, loginPassword, existingAuthUserId, invite };
}

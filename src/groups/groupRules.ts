import { useEffect, useState } from "react";
import { api } from "../api";
import type { GroupRules, GroupRulesInput, ReviewRule } from "../types";

type Load = { groupId: string; rules?: GroupRules; error?: string };

export function useGroupRules(groupId?: string) {
  const [loaded, setLoaded] = useState<Load>();
  const [revision, reload] = useState(0);
  useEffect(() => {
    if (!groupId) return;
    let current = true;
    api.getGroupRules(groupId).then(rules => {
      if (rules.groupId !== groupId) throw new Error("群已变更，请重新加载规则。");
      if (current) setLoaded({ groupId, rules });
    }).catch(() => {
      if (current) setLoaded({ groupId, error: "无法读取本群规则。" });
    });
    return () => { current = false; };
  }, [groupId, revision]);
  const retry = () => {
    setLoaded(undefined);
    reload(value => value + 1);
  };
  return { ...(loaded?.groupId === groupId ? loaded : undefined), retry };
}

function normalizeRule({ mode, reviewerMemberId, agentMemberId, keyword }: ReviewRule): ReviewRule {
  return {
    mode, reviewerMemberId,
    ...(mode === "agent" ? { agentMemberId } : {}),
    ...(mode === "keyword" ? { keyword: keyword?.trim() } : {}),
  };
}

export function ruleInput(groupId: string, announcement: string, reviews: ReviewRule[], conflicts: string): GroupRulesInput {
  return {
    groupId, announcement,
    reviewRules: reviews.map(normalizeRule),
    conflictKeywords: conflicts.split("\n").map(line => line.trim()).filter(Boolean),
  };
}

export function ruleProblem(input: GroupRulesInput, eligible: Set<string>): string | null {
  const seen = new Set<string>();
  for (const [index, rule] of input.reviewRules.entries()) {
    const label = `审查规则 ${index + 1}`;
    if (rule.mode === "agent" && !eligible.has(rule.agentMemberId ?? "")) return label + " 需要选择可用的执行者。";
    if (rule.mode === "keyword" && !rule.keyword) return label + " 需要填写指令关键词。";
    if (!eligible.has(rule.reviewerMemberId)) return label + " 需要选择可用的审查人。";
    const key = JSON.stringify([rule.mode, rule.agentMemberId, rule.keyword?.toLowerCase()]);
    if (seen.has(key)) return label + " 的触发条件与前面的规则重复。";
    seen.add(key);
  }
  const keywords = input.conflictKeywords.map(keyword => keyword.toLowerCase());
  if (new Set(keywords).size !== keywords.length) return "冲突关键词不能重复。";
  return null;
}

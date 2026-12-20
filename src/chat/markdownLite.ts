/** Tiny Markdown → safe HTML for chat bubbles (no external deps). */

import { escapeHtml, highlightCode } from "./codeHighlight";
import { findMentions } from "./mentions";
import type { Member } from "../types";

function plain(text: string, members: Member[]) {
  if (!members.length || !text.includes("@")) return escapeHtml(text);
  let html = "";
  let cursor = 0;
  for (const { start, end } of findMentions(text, members)) {
    html += escapeHtml(text.slice(cursor, start));
    html += `<span class="mention">${escapeHtml(text.slice(start, end))}</span>`;
    cursor = end;
  }
  return html + escapeHtml(text.slice(cursor));
}

const inlineTokens = /`([^`\n]+)`|\*\*([^*\n]+)\*\*|(?<!\S)\*([^*\n]+)\*(?!\w)|\[([^[\]\n]+)\]\(([^)\n]+)\)|(?<!\S)(https?:\/\/[^\s<>"）。，]+[^\s<>"）。，.!?])/g;

// A disclosure label must stay plain text. Use the same inline tokens as the
// expanded message, without nesting a clickable link inside the summary.
export function markdownExcerpt(text: string, limit = 160, lines = 3): string {
  const sample = text.slice(0, Math.max(1024, limit * 4));
  const parts = sample.split(/\r?\n/).map(line => line.trim()).filter(Boolean);
  const excerpt = parts.slice(0, lines).map(line => {
    if (line.startsWith("```")) return "代码片段";
    return line.replace(/^#{1,4}\s+/, "").replace(/^[-*]\s+/, "• ")
      .replace(inlineTokens, (token, code, strong, emphasis, label) => code ?? strong ?? emphasis ?? label ?? token);
  }).join("\n");
  const chars = Array.from(excerpt);
  const truncated = chars.length > limit || parts.length > lines || sample.length < text.length;
  return chars.slice(0, limit).join("") + (truncated ? "…" : "");
}

// Match only original text. No replacement runs over previously emitted tags.
function inlineFormat(raw: string, members: Member[]): string {
  let html = "";
  let cursor = 0;
  for (const match of raw.matchAll(inlineTokens)) {
    const [token, code, strong, emphasis, label, target, bare] = match;
    const url = target ?? bare;
    html += plain(raw.slice(cursor, match.index), members);
    if (code) html += `<code>${escapeHtml(code)}</code>`;
    else if (strong) html += `<strong>${plain(strong, members)}</strong>`;
    else if (emphasis) html += `<em>${plain(emphasis, members)}</em>`;
    else if (/^https?:\/\/[^\s"<>]+$/i.test(url) && URL.canParse(url)) {
      html += `<a href="${escapeHtml(url)}" target="_blank" rel="noreferrer noopener">${escapeHtml(label ?? url)}</a>`;
    } else if (/^(?:file:|[A-Za-z]:[\\/]|\.{0,2}\/|\\\\)/i.test(url)) {
      html += `<span class="fileRef">${escapeHtml(label)} · 本地路径，请复制后在对应设备打开 <code>${escapeHtml(url)}</code></span>`;
    } else html += escapeHtml(token);
    cursor = match.index + token.length;
  }
  return html + plain(raw.slice(cursor), members);
}

/** Convert a Markdown-ish string to sanitized HTML. */
export function markdownToHtml(source: string, members: Member[] = []): string {
  const normalized = source.replace(/\r\n/g, "\n");
  const parts: string[] = [];
  const fence = /```([a-zA-Z0-9_-]*)\n([\s\S]*?)```/g;
  let last = 0;
  let match: RegExpExecArray | null;
  while ((match = fence.exec(normalized))) {
    parts.push(renderBlocks(normalized.slice(last, match.index), members));
    const lang = match[1] ? ` data-lang="${escapeHtml(match[1])}"` : "";
    parts.push(`<pre class="md-code"${lang}><code>${highlightCode(match[2].replace(/\n$/, ""), match[1])}</code></pre>`);
    last = match.index + match[0].length;
  }
  parts.push(renderBlocks(normalized.slice(last), members));
  return parts.join("");
}

function renderBlocks(chunk: string, members: Member[]): string {
  if (!chunk.trim()) return "";
  const lines = chunk.split("\n");
  const out: string[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    if (!line.trim()) {
      i += 1;
      continue;
    }
    const heading = /^(#{1,4})\s+(.+)$/.exec(line);
    if (heading) {
      const level = heading[1].length;
      out.push(`<h${level}>${inlineFormat(heading[2], members)}</h${level}>`);
      i += 1;
      continue;
    }
    if (/^[-*]\s+/.test(line)) {
      const items: string[] = [];
      while (i < lines.length && /^[-*]\s+/.test(lines[i])) {
        items.push(`<li>${inlineFormat(lines[i].replace(/^[-*]\s+/, ""), members)}</li>`);
        i += 1;
      }
      out.push(`<ul>${items.join("")}</ul>`);
      continue;
    }
    if (/^\d+\.\s+/.test(line)) {
      const items: string[] = [];
      while (i < lines.length && /^\d+\.\s+/.test(lines[i])) {
        items.push(`<li>${inlineFormat(lines[i].replace(/^\d+\.\s+/, ""), members)}</li>`);
        i += 1;
      }
      out.push(`<ol>${items.join("")}</ol>`);
      continue;
    }
    const para: string[] = [line];
    i += 1;
    while (i < lines.length && lines[i].trim() && !/^(#{1,4}\s+|[-*]\s+|\d+\.\s+)/.test(lines[i])) {
      para.push(lines[i]);
      i += 1;
    }
    out.push(`<p>${inlineFormat(para.join("\n"), members).replace(/\n/g, "<br/>")}</p>`);
  }
  return out.join("");
}

import type { LogPage, LogSearch } from "./logSearch";

// Keep the applied query fixed. Each chunk is checked by the server against
// the same snapshot and current admin session. Discard incomplete downloads.
export async function collectLogs(query: LogSearch, read: (q: LogSearch) => Promise<LogPage>) {
  if (!query.snapshot) throw new Error("请重新查询日志。");
  const chunks: BlobPart[] = ["["];
  let offset = 0;
  let total: number | undefined;
  do {
    const page = await read({ ...query, limit: 500, offset });
    total ??= page.total;
    if (page.expired || query.snapshot !== page.snapshot || page.total !== total ||
      page.entries.length !== Math.min(500, total - offset)) {
      throw new Error("日志已变化，请重新查询。");
    }
    if (offset) chunks.push(",");
    chunks.push(JSON.stringify(page.entries).slice(1, -1));
    offset += page.entries.length;
  } while (offset < total);
  chunks.push("]");
  return { blob: new Blob(chunks, { type: "application/json;charset=utf-8" }), total };
}

export async function downloadLogs(query: LogSearch, read: (q: LogSearch) => Promise<LogPage>,
  current: () => boolean) {
  const { blob, total } = await collectLogs(query, read);
  if (!current()) throw new Error("会话已变更。");
  const url = URL.createObjectURL(blob);
  try {
    const link = document.createElement("a");
    link.href = url;
    link.download = "workpanel-logs.json";
    document.body.appendChild(link);
    try {
      link.click();
    } finally {
      link.remove();
    }
  } finally {
    setTimeout(() => URL.revokeObjectURL(url), 60_000);
  }
  return total;
}

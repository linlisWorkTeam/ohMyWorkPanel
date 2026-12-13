/** Offline, bounded highlighting. Never treat user code as markup. */
export function escapeHtml(raw: string): string {
  return raw.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

const cLike = new Set(["js", "jsx", "javascript", "ts", "tsx", "typescript", "rust", "rs",
  "c", "cpp", "cs", "java", "go", "kotlin", "swift"]);
const script = new Set(["sh", "shell", "bash", "zsh", "python", "py", "powershell", "ps1", "yaml", "yml"]);
const words = new Set(("async await break catch class const continue def do else enum export extends false finally fn for " +
  "from func function if impl import in interface let match mod mut new null None package private pub public raise " +
  "return self static struct switch throw trait true try type use var void while yield and as case default echo elif " +
  "except False fi then True with select distinct where update set values insert into join on order by group limit").split(" "));

export function highlightCode(text: string, language: string): string {
  const lang = language.toLowerCase();
  const isScript = script.has(lang);
  if ((!cLike.has(lang) && !isScript && lang !== "json" && lang !== "sql") || text.length > 65_536) {
    return escapeHtml(text);
  }
  const out: string[] = [];
  let last = 0;
  const comment = isScript ? "#" : lang === "sql" ? "--" : lang === "json" ? "" : "//";
  const tokens = /"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|\x60(?:\\.|[^\x60\\\n])*\x60|\/\/|--|#|[A-Za-z_$][\w$]*|\b\d+(?:\.\d+)?\b/g;
  let token: RegExpExecArray | null;
  while ((token = tokens.exec(text))) {
    const word = token[0];
    let kind: string;
    if (word === comment) {
      const end = text.indexOf("\n", token.index);
      tokens.lastIndex = end < 0 ? text.length : end;
      kind = "comment";
    } else if (/^["'\x60]/.test(word)) {
      kind = "string";
    } else if (/^\d/.test(word)) {
      kind = "number";
    } else if (lang === "json" ? /^(true|false|null)$/.test(word) : words.has(lang === "sql" ? word.toLowerCase() : word)) {
      kind = "keyword";
    } else {
      continue;
    }
    out.push(escapeHtml(text.slice(last, token.index)));
    last = tokens.lastIndex;
    out.push(`<span class="md-${kind}">${escapeHtml(text.slice(token.index, last))}</span>`);
  }
  out.push(escapeHtml(text.slice(last)));
  return out.join("");
}

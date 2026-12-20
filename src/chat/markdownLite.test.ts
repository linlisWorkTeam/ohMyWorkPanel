import { describe, expect, it } from "vitest";
import { markdownExcerpt, markdownToHtml } from "./markdownLite";

it("condenses the opening lines while preserving the original code and link label as text", () => {
  const source = "# **复核结论**\r\n\r\n- `x ** 2`\n* [公开说明](https://example.org)\n更多记录";
  expect(markdownExcerpt(source)).toBe("复核结论\n• x ** 2\n• 公开说明…");
  expect(markdownExcerpt("甲😀乙", 2)).toBe("甲😀…");
  expect(markdownExcerpt("普通消息")).toBe("普通消息");
  expect(markdownExcerpt("```sh\necho ok\n```\n复核")).toContain("代码片段");
});

describe("markdownLite", () => {
  it("renders headings, bold, code, and lists", () => {
    const html = markdownToHtml("# Title\n\nHello **world** and `x`\n\n- a\n- b");
    expect(html).toContain("<h1>");
    expect(html).toContain("<strong>world</strong>");
    expect(html).toContain("<code>x</code>");
    expect(html).toContain("<ul>");
    expect(html).toContain("<li>");
  });

  it("escapes raw HTML", () => {
    const html = markdownToHtml("a <script>alert(1)</script>");
    expect(html).not.toContain("<script>");
    expect(html).toContain("&lt;script&gt;");
  });

  it("renders fenced code blocks", () => {
    const html = markdownToHtml("```js\nconst a = 1;\n```");
    expect(html).toContain('<pre class="md-code"');
    expect(html).toContain('<span class="md-keyword">const</span>');
    expect(html.replace(/<[^>]*>/g, "")).toBe("const a = 1;");
  });
});

it("preserves code as text and keeps markup out of generated attributes", () => {
  const result = markdownToHtml("```python\nif x == 42: # <img>\n  print('**ok**')\n```");
  expect(result).toContain('<span class="md-comment"># &lt;img&gt;</span>');
  expect(result).toContain('<span class="md-number">42</span>');
  expect(result).not.toMatch(/<img|<strong>/);
  expect(markdownToHtml("```unknown\nconst x = 2\n```")).not.toContain("md-keyword");
  expect(markdownToHtml("[unsafe](javascript:alert(1))")).not.toContain("<a ");
  expect(markdownToHtml("[safe](https://example.org/a?b=2&c=3)")).toContain('href="https://example.org/a?b=2&amp;c=3"');
  expect(markdownToHtml("`[link](https://example.org)`")).not.toContain("<a ");
});

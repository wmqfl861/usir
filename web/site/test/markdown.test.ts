// @vitest-environment node
// SPDX-License-Identifier: AGPL-3.0-only
// The part of Markdown the text pages are written in (tools/markdown.ts): what each
// piece turns into, that anything outside it is an error, and that no input at all can
// put a script, a style, a picture from elsewhere or a link off the website into a page.

import { describe, expect, it } from "vitest";
import { joinLines, MarkdownError, markdown } from "../tools/markdown.ts";
import type { Picture } from "../tools/pictures.ts";

/** The HTML of a page with this body. */
const body = (text: string) => markdown(`# Title\n\n${text}\n`, "test.md").body.text;

/** The message a page with this text is refused with. */
function refusal(text: string): string {
  try {
    markdown(text, "test.md");
  } catch (e) {
    expect(e).toBeInstanceOf(MarkdownError);
    return (e as Error).message;
  }
  throw new Error("not refused");
}

const refusalOf = (text: string) => refusal(`# Title\n\n${text}\n`);

describe("a page", () => {
  it("has its title, its body and whether it is a draft", () => {
    const page = markdown("---\ndraft: true\n---\n\n# 隐私说明\n\n正文。\n", "p.md");
    expect(page).toMatchObject({ title: "隐私说明", draft: true, headings: [], links: [] });
    expect(page.body.text).toBe("<p>正文。</p>");
    expect(markdown("# T\n\nx\n", "p.md").draft).toBe(false);
    expect(markdown("---\ndraft: false\n---\n# T\nx", "p.md").draft).toBe(false);
  });

  it("starts with its title and has more than that", () => {
    expect(refusal("Text first.\n\n# Title\n")).toBe("test.md:1: a page starts with its # title");
    expect(refusal("")).toBe("test.md:1: a page starts with its # title");
    expect(refusal("#Title\n\nx")).toMatch(/starts with its # title/);
    expect(refusal("# Title\n\n")).toBe("test.md:1: a page has more than its title");
    expect(refusalOf("# Again")).toBe("test.md:3: a page has one # title, its first line");
  });

  it("knows no other front matter", () => {
    expect(refusal("---\ntitle: x\n---\n# T\nx")).toBe(
      'test.md:2: front matter has only "draft: true" or "draft: false"',
    );
    expect(refusal("---\ndraft: yes\n---\n# T\nx")).toMatch(/:2: front matter has only/);
    expect(refusal("---\ndraft: true\n# T\nx")).toBe(
      "test.md:1: front matter without its closing ---",
    );
  });

  it("has nothing that is still to be decided, unless it is a draft", () => {
    for (const gap of ["从（待定：日期）起生效。", "In force from (To be decided: the date)."]) {
      const refused = "still to be decided, so the page is a draft";
      expect(refusalOf(gap)).toBe(`test.md:3: ${refused}`);
      expect(refusal(`---\ndraft: false\n---\n# T\n\n| a |\n| --- |\n| ${gap} |\n`)).toBe(
        `test.md:8: ${refused}`,
      );
      expect(markdown(`---\ndraft: true\n---\n# T\n\n${gap}\n`, "p.md").draft).toBe(true);
    }
    expect(body("待定的事，to be decided.")).toBe("<p>待定的事，to be decided.</p>");
  });

  it("is a draft by itself as long as a fact in it is still to be decided", () => {
    const facts = { who: "（待定：谁）", mail: "a@example.org", place: "(to be decided: where)" };
    const page = (text: string) => markdown(`# T\n\n${text}\n`, "p.md", {}, facts);
    expect(page("写信到 {{mail}}。")).toMatchObject({ draft: false, facts: ["mail"] });
    expect(page("由{{who}}负责，写信到 {{mail}}。")).toMatchObject({
      draft: true,
      facts: ["mail", "who"],
    });
    expect(page("| a |\n| --- |\n| {{place}} |")).toMatchObject({ draft: true });
    expect(page("`{{who}}`")).toMatchObject({ draft: false, facts: [] });
  });

  it("has the paragraph it starts with as plain text, for whoever sees a link to it", () => {
    const facts = { mail: "a@example.org", who: "A & B" };
    const summary = (text: string) => markdown(`# T\n\n${text}\n`, "p.md", {}, facts).summary;
    expect(
      summary('**一** `<b>` & [二](/rules)，\n三 "四" it\'s {{who}}: {{mail}}。\n\n五。'),
    ).toBe('一 <b> & 二，三 "四" it\'s A & B: a@example.org。');
    expect(summary("- One\n\nTwo.")).toBeNull();
    expect(summary("## One {#one}\n\nTwo.")).toBeNull();
  });

  it("refuses tabs, which would leave what belongs to a list item in doubt", () => {
    expect(refusalOf("- item\n\tmore")).toBe("test.md:4: tabs are not allowed: indent with spaces");
  });

  it("refuses indentation outside a list item", () => {
    expect(refusalOf("  indented")).toBe("test.md:3: indented line outside a list item");
    expect(refusalOf("text\n  more")).toBe("test.md:4: indented line outside a list item");
  });
});

describe("facts", () => {
  const FACTS = { who: "A & <b>B</b> **C** [d](/e) `f` {{who}}", mail: "a.b+c@example.org" };
  const withFacts = (text: string) => markdown(`# T\n\n${text}\n`, "test.md", {}, FACTS).body.text;
  const WHO = "A &amp; &lt;b&gt;B&lt;/b&gt; **C** [d](/e) `f` {{who}}";
  const MAIL = '<a href="mailto:a.b+c@example.org">a.b+c@example.org</a>';

  it("stand in the text as they are, whatever is in them", () => {
    expect(withFacts("From {{who}}, to {{mail}}.")).toBe(`<p>From ${WHO}, to ${MAIL}.</p>`);
    expect(withFacts("## By {{who}} {#by}\n\n- **{{mail}}**")).toBe(
      `<h2 id="by">By ${WHO}</h2>\n<ul>\n<li><strong>${MAIL}</strong></li>\n</ul>`,
    );
    expect(withFacts("| {{who}} |\n| --- |\n| {{mail}} |")).toContain(`<th>${WHO}</th>`);
    // No link in a link, and code is shown as written.
    expect(withFacts("[Write to {{mail}}](/rules)")).toBe(
      '<p><a href="/rules">Write to a.b+c@example.org</a></p>',
    );
    expect(withFacts("`{{who}}`\n\n```\n{{mail}} {{other}}\n```")).toBe(
      '<p><code>{{who}}</code></p>\n<pre tabindex="0"><code>{{mail}} {{other}}</code></pre>',
    );
    expect(withFacts("\\{\\{who}}")).toBe("<p>{{who}}</p>");
  });

  it("are refused when there is none of that name", () => {
    const refused = "test.md:3: {{ and one of who, mail, then }}";
    for (const text of ["{{other}}", "{{ who }}", "{{who}", "{{", "{{Who}}", "{{toString}}"]) {
      expect(() => withFacts(`x ${text} y`), text).toThrow(new MarkdownError(refused));
    }
  });

  it("are a link to write to only when they are an email address", () => {
    const linked = (mail: string) =>
      markdown("# T\n\n{{mail}}\n", "p", {}, { mail }).body.text.includes("<a ");
    for (const mail of ["a@example.org", "A-b_c.d+1@mail.example.org", "u@xn--fiqs8s.example"]) {
      expect(linked(mail), mail).toBe(true);
    }
    for (const mail of [
      "a@b",
      "@example.org",
      "a@example.org?subject=x",
      "a@example.org, b@example.org",
      'a"b@example.org',
      ".a@example.org",
      "a..b@example.org",
      "a@-b.org",
      "https://example.org",
    ]) {
      expect(linked(mail), mail).toBe(false);
    }
  });
});

describe("paragraphs", () => {
  it("run their lines together, with a space only between Latin text", () => {
    expect(joinLines(["one", "two"])).toBe("one two");
    expect(joinLines(["服务器", "看得到"])).toBe("服务器看得到");
    expect(joinLines(["使用 U社", "的人"])).toBe("使用 U社的人");
    expect(joinLines(["the", "U社"])).toBe("the U社");
    expect(joinLines(["“引号”", "after"])).toBe("“引号”after");
    expect(joinLines(["  padded  ", " out "])).toBe("padded out");
    expect(body("第一行\n第二行\n\nSecond paragraph,\nsame one.")).toBe(
      "<p>第一行第二行</p>\n<p>Second paragraph, same one.</p>",
    );
  });
});

describe("headings", () => {
  it("begin a section each where they are ##", () => {
    const text = "One.\n\n- Two\n\n## A {#a}\n\nThree.\n\n### B\n\nFour.\n\n## C {#c}\n\nFive.\n";
    const page = markdown(`# T\n\n${text}`, "p");
    expect(page.lead.text).toBe("<p>One.</p>\n<ul>\n<li>Two</li>\n</ul>");
    expect(page.sections.map((s) => [s.id, s.body.text])).toEqual([
      ["a", '<h2 id="a">A</h2>\n<p>Three.</p>\n<h3>B</h3>\n<p>Four.</p>'],
      ["c", '<h2 id="c">C</h2>\n<p>Five.</p>'],
    ]);
    const parts = [page.lead, ...page.sections.map((s) => s.body)];
    expect(page.body.text).toBe(parts.map((part) => part.text).join("\n"));
    const other = markdown("# T\n\n## A {#a}\n\nOne.\n", "p");
    expect(other.lead.text).toBe("");
    expect(other.body.text).toBe(other.sections[0]?.body.text);
  });

  it("are ## with an id and ### with or without one", () => {
    const page = markdown("# T\n\n## 安装 {#install}\n\n### 选项 {#options}\n\n### Notes\n", "p");
    expect(page.body.text).toBe(
      '<h2 id="install">安装</h2>\n<h3 id="options">选项</h3>\n<h3>Notes</h3>',
    );
    expect(page.headings).toEqual([
      { level: 2, id: "install", text: "安装", html: "安装" },
      { level: 3, id: "options", text: "选项", html: "选项" },
      { level: 3, id: null, text: "Notes", html: "Notes" },
    ]);
    expect(body("## The `--check` option {#check}")).toBe(
      '<h2 id="check">The <code>--check</code> option</h2>',
    );
  });

  it("are refused without an id, with one twice or with a bad one", () => {
    expect(refusalOf("## Install")).toBe(
      "test.md:3: a ## heading needs an {#id}, so that links to it last",
    );
    expect(refusalOf("## A {#a}\n\n### B {#a}")).toBe("test.md:5: the id a is used twice");
    for (const id of ["{#Bad}", "{#a_b}", "{#-a}", "{#a-}", "{#}", "{#a} more"]) {
      expect(refusalOf(`## Heading ${id}`)).toMatch(/an id is \{#words-like-this\}|needs an/);
    }
  });

  it("go down to ### and stay out of lists, quotes and links", () => {
    expect(refusalOf("#### Deep")).toBe("test.md:3: headings go down to ### only");
    expect(refusalOf("- ## In a list {#x}")).toBe(
      "test.md:3: a heading cannot be in a list or a quote",
    );
    expect(refusalOf("> ## In a quote {#x}")).toMatch(/cannot be in a list or a quote/);
    expect(refusalOf("## See [this](/rules) {#x}")).toBe("test.md:3: a heading cannot have a link");
    expect(refusalOf("##  Two spaces {#x}")).toMatch(/needs its text, with one space/);
    expect(refusalOf("## {#x}")).toMatch(/an id is \{#words-like-this\} at the end/);
  });

  it("need a space after the #s; without one the line is text", () => {
    expect(body("#hashtag")).toBe("<p>#hashtag</p>");
  });
});

describe("lists", () => {
  it("of bullets and of numbers", () => {
    expect(body("- one\n- two")).toBe("<ul>\n<li>one</li>\n<li>two</li>\n</ul>");
    expect(body("1. one\n2. two\n\n3. three")).toBe(
      "<ol>\n<li>one</li>\n<li>two</li>\n<li>three</li>\n</ol>",
    );
  });

  it("with an item's further lines indented to its text", () => {
    expect(body("- one\n  more of one\n- two")).toBe(
      "<ul>\n<li>one more of one</li>\n<li>two</li>\n</ul>",
    );
  });

  it("nested, and with paragraphs, tables and code in an item", () => {
    expect(body("1. 三种：\n   - 甲；\n   - 乙。\n2. two")).toBe(
      "<ol>\n<li>三种：\n<ul>\n<li>甲；</li>\n<li>乙。</li>\n</ul></li>\n<li>two</li>\n</ol>",
    );
    expect(body("- intro\n\n  more\n- two")).toBe(
      "<ul>\n<li>\n<p>intro</p>\n<p>more</p>\n</li>\n<li>two</li>\n</ul>",
    );
    expect(body("- ports:\n\n  | a | b |\n  | --- | --- |\n  | 1 | 2 |")).toContain(
      '<li>\n<p>ports:</p>\n<div class="table"><table>',
    );
    expect(body("- run:\n\n  ```sh\n  ls\n  ```")).toBe(
      '<ul>\n<li>\n<p>run:</p>\n<pre tabindex="0"><code>ls</code></pre>\n</li>\n</ul>',
    );
  });

  it("end at a line that is not indented, and a list after text needs no blank line", () => {
    expect(body("- one\nafter")).toBe("<ul>\n<li>one</li>\n</ul>\n<p>after</p>");
    expect(body("说明：\n- 一")).toBe("<p>说明：</p>\n<ul>\n<li>一</li>\n</ul>");
    expect(body("- a\n\n1. b")).toBe("<ul>\n<li>a</li>\n</ul>\n<ol>\n<li>b</li>\n</ol>");
  });

  it("are numbered from 1 without gaps", () => {
    expect(refusalOf("1. one\n3. three")).toBe("test.md:4: this item should be number 2");
    expect(refusalOf("2. two")).toBe("test.md:3: this item should be number 1");
  });
});

describe("code, quotes and tables", () => {
  it("show code as written, markup and all", () => {
    expect(
      body("```sh\n<script>alert(1)</script> **x** [a](https://evil.example)\n  kept\n```"),
    ).toBe(
      '<pre tabindex="0"><code>&lt;script&gt;alert(1)&lt;/script&gt; **x** [a](https://evil.example)\n  kept</code></pre>',
    );
    expect(refusalOf("```\nnever closed")).toBe("test.md:3: ``` without its closing ```");
    expect(refusalOf("```bad lang\nx\n```")).toBe(
      "test.md:3: a code block starts with ``` and maybe a language, like ```sh",
    );
    expect(body("text\n```js\nx\n```")).toBe('<p>text</p>\n<pre tabindex="0"><code>x</code></pre>');
  });

  it("quote any of the rest", () => {
    expect(body("> 注意：\n> - 一\n>\n> 二")).toBe(
      "<blockquote>\n<p>注意：</p>\n<ul>\n<li>一</li>\n</ul>\n<p>二</p>\n</blockquote>",
    );
  });

  it("make tables of a header row, a row of --- and rows, \\| being a |", () => {
    expect(
      body("| 选项 | 说明 |\n| --- | --- |\n| `--tls acme\\|internal` | **默认** acme |"),
    ).toBe(
      [
        '<div class="table"><table>',
        "<thead><tr><th>选项</th><th>说明</th></tr></thead>",
        "<tbody>",
        "<tr><td><code>--tls acme|internal</code></td><td><strong>默认</strong> acme</td></tr>",
        "</tbody>",
        "</table></div>",
      ].join("\n"),
    );
    expect(refusalOf("| a | b |\n| --- |\n| 1 | 2 |")).toBe(
      "test.md:3: the row of --- has another number of columns",
    );
    expect(refusalOf("| a | b |\n| --- | --- |\n| 1 |")).toBe(
      "test.md:5: this row has 1 cells, not 2",
    );
    expect(body("| not a table |")).toBe("<p>| not a table |</p>");
  });
});

describe("a ::: block", () => {
  const known = { "a-release": { number: "7", hash: "0a1b" }, later: null };
  const shown = (text: string) => markdown(`# T\n\n${text}\n`, "p.md", known).body.text;
  const refused = (text: string) => {
    try {
      shown(text);
    } catch (e) {
      expect(e).toBeInstanceOf(MarkdownError);
      return (e as Error).message;
    }
    throw new Error("not refused");
  };

  it("is there when the build knows its name, with what it knows", () => {
    const text = "::: a-release\n## No. {number} {#no}\n\n```\necho {hash} | {number}\n```\n:::";
    expect(shown(`Before\n\n${text}\n\nafter {number}`)).toBe(
      '<p>Before</p>\n<h2 id="no">No. 7</h2>\n<pre tabindex="0"><code>echo 0a1b | 7</code></pre>\n<p>after {number}</p>',
    );
  });

  it("is not there when the build knows nothing for it, nor are its headings and links", () => {
    const text = "x\n\n::: later\n## Later {#later}\n\n[{when}](/later)\n:::";
    expect(markdown(`# T\n\n${text}\n`, "p.md", known)).toMatchObject({ headings: [], links: [] });
    expect(shown(text)).toBe("<p>x</p>");
    // A page of nothing else has no text.
    expect(refused("::: later\nx\n:::")).toBe("p.md:1: a page has more than its title");
  });

  it("is refused with a name or a value that nobody knows, or without its end", () => {
    expect(refused("::: other\nx\n:::")).toBe("p.md:3: ::: and one of a-release, later");
    expect(refused("::: constructor\nx\n:::")).toBe("p.md:3: ::: and one of a-release, later");
    expect(refused(":::")).toBe("p.md:3: ::: and one of a-release, later");
    expect(refused("::: a-release\nof {date}\n:::")).toBe(
      "p.md:4: {date} is not one of number, hash",
    );
    expect(refused("::: a-release\n{constructor}\n:::")).toMatch(/^p\.md:4: \{constructor\}/);
    expect(refused("x\n\n::: later\nx")).toBe("p.md:5: ::: without its closing :::");
    expect(refused("::: later\n::: a-release\nx\n:::")).toMatch(/^p\.md:4: a ::: block ends/);
    // The line that an error names is that of the file.
    expect(refused("::: later\nx\n:::\n\n## No id")).toMatch(/^p\.md:7: /);
  });
});

describe("a picture", () => {
  const PICTURES: Record<string, Picture> = {
    chat: { address: "data:image/webp;base64,Y2hhdA==", width: 520, height: 1080 },
    "a-channel": { address: "data:image/webp;base64,Y2g=", width: 5, height: 9 },
  };
  const page = (text: string) =>
    markdown(`# T\n\n${text}\n`, "p.md", {}, {}, (name) => PICTURES[name] ?? null);
  const seen = (name: string, alt: string) => {
    const { address, width, height } = PICTURES[name] as Picture;
    return `<img src="${address}" width="${width}" height="${height}" alt="${alt}">`;
  };
  const refused = (text: string) => {
    try {
      page(text);
    } catch (e) {
      expect(e).toBeInstanceOf(MarkdownError);
      return (e as Error).message;
    }
    throw new Error("not refused");
  };

  it("is in the page itself, with what it shows and the text below it", () => {
    const { body: shown, pictures } = page("![一段私聊](chat) 两个人在[聊天](/help)。");
    expect(shown.text).toBe(
      `<div class="pictures" tabindex="0">\n<figure>${seen("chat", "一段私聊")}<figcaption>两个人在<a href="/help">聊天</a>。</figcaption></figure>\n</div>`,
    );
    expect(pictures).toEqual(["chat"]);
  });

  it("stands next to the one of the next line, and between paragraphs", () => {
    const { body: shown, pictures } = page(
      "Before\n![one](a-channel) First.\n![two](chat) Second.\n\n![three](chat) Third.\nafter",
    );
    const figure = (name: string, alt: string, text: string) =>
      `<figure>${seen(name, alt)}<figcaption>${text}</figcaption></figure>`;
    expect(shown.text.split("\n")).toEqual([
      "<p>Before</p>",
      '<div class="pictures" tabindex="0">',
      figure("a-channel", "one", "First."),
      figure("chat", "two", "Second."),
      "</div>",
      '<div class="pictures" tabindex="0">',
      figure("chat", "three", "Third."),
      "</div>",
      "<p>after</p>",
    ]);
    expect(pictures).toEqual(["a-channel", "chat", "chat"]);
  });

  it("shows what is written as text, whatever that is", () => {
    const { body: shown } = page('![a "b" onload=x <svg>](chat) <script>x</script>');
    expect(shown.text).toContain(seen("chat", "a &quot;b&quot; onload=x &lt;svg&gt;"));
    expect(shown.text).toContain("<figcaption>&lt;script&gt;x&lt;/script&gt;</figcaption>");
  });

  it("is refused without what it shows or its text, and when there is none of that name", () => {
    for (const text of [
      "![](chat) x",
      "![a](chat)",
      "![a](chat)x",
      "![a] (chat) x",
      "![a](chat x",
      "![a](/chat) x",
      "![a](chat.webp) x",
      "![a](https://evil.example/chat) x",
      "![a](data:image/webp;base64,Y2g=) x",
    ]) {
      expect(refused(`x\n${text}`), text).toBe(
        "p.md:4: a picture is ![what it shows](name) and the text below it",
      );
    }
    expect(refused("![a](chat) x\n![b](other) y")).toBe("p.md:4: there is no picture other");
    // A page that is given no pictures has none.
    expect(refusalOf("![a](chat) x")).toBe("test.md:3: there is no picture chat");
  });
});

describe("inline", () => {
  it("has code, strong text and links to this website's pages", () => {
    expect(body("用 `usir-admin --help`，**最重要**的是[隐私说明](/privacy#reports)。")).toBe(
      '<p>用 <code>usir-admin --help</code>，<strong>最重要</strong>的是<a href="/privacy#reports">隐私说明</a>。</p>',
    );
    const page = markdown(
      "# T\n\n[a](/) [b](/en/) [c](/en/rules) [d](#x) [**e**](/self-host)\n",
      "p",
    );
    expect(page.links).toEqual(["/", "/en/", "/en/rules", "#x", "/self-host"]);
    expect(page.body.text).toContain('<a href="/self-host"><strong>e</strong></a>');
  });

  it("links nowhere else", () => {
    for (const href of [
      "https://example.org",
      "http://example.org",
      "//example.org/x",
      "javascript:alert(1)",
      "mailto:someone@example.org",
      "data:text/html,x",
      "/rules.html",
      "/Rules",
      "/a/b",
      "/rules?x=1",
      "/rules#",
      "rules",
      '/rules" onclick="x',
      "",
    ]) {
      expect(refusalOf(`[x](${href})`), href).toMatch(/links go only to this website's pages/);
    }
    expect(refusalOf("[](/rules)")).toBe("test.md:3: a link needs its text");
    expect(refusalOf("[x](/rules")).toBe("test.md:3: a link without the ) after its address");
  });

  it("keeps a backslashed punctuation character as it is", () => {
    expect(body("\\*\\*not strong\\*\\* \\[not](/a link) \\`x\\` a\\b")).toBe(
      "<p>**not strong** [not](/a link) `x` a\\b</p>",
    );
  });

  it("shows raw HTML as text", () => {
    expect(body('<img src=x onerror="alert(1)"> & <b>bold</b>')).toBe(
      "<p>&lt;img src=x onerror=&quot;alert(1)&quot;&gt; &amp; &lt;b&gt;bold&lt;/b&gt;</p>",
    );
  });

  it("refuses ` and ** left open", () => {
    expect(refusalOf("an `open code")).toBe("test.md:3: ` without its closing `");
    expect(refusalOf("an **open strong")).toBe("test.md:3: ** without its closing **");
    expect(refusalOf("empty ****")).toMatch(/\*\* without its closing/);
  });

  it("leaves a lone * or [ as text", () => {
    expect(body("2 * 3 [1] a]b")).toBe("<p>2 * 3 [1] a]b</p>");
  });
});

describe("whatever is written", () => {
  const HOSTILE = [
    "<script>alert(1)</script>",
    '"><svg onload=alert(1)>',
    "<style>body{display:none}</style>",
    "<iframe src=//evil.example></iframe>",
    "`<img src=x>`",
    "**<a href=//evil.example>x</a>**",
    "[<b>t</b>](/rules)",
    "| <x> | y |\n| --- | --- |\n| <script> | z |",
    "> <form action=//evil.example><input></form>",
    "- <object data=x>\n  <embed src=x>",
    "```\n</code></pre><script>x</script>\n```",
    "&lt;script&gt; &amp;",
  ];

  it("gives only these tags, and of their attributes only these", () => {
    const TAGS = new Set([
      "p",
      "h2",
      "h3",
      "ul",
      "ol",
      "li",
      "pre",
      "code",
      "blockquote",
      "div",
      "table",
      "thead",
      "tbody",
      "tr",
      "th",
      "td",
      "strong",
      "a",
    ]);
    for (const text of HOSTILE) {
      const out = body(text);
      for (const [, tag = "", attributes = ""] of out.matchAll(/<\/?([a-z0-9]+)([^>]*)>/g)) {
        expect(TAGS.has(tag), `${tag} in ${out}`).toBe(true);
        const names = [...attributes.matchAll(/([a-z-]+)=/g)].map((m) => m[1]);
        const known = tag === "pre" ? ["tabindex"] : ["href", "id", "class"];
        for (const name of names) {
          expect(known, `${name} in ${out}`).toContain(name);
        }
      }
      expect(out).not.toMatch(/<(?:script|style|img|iframe|svg|form|input|object|embed)/i);
    }
  });
});

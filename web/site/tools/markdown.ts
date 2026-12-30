// SPDX-License-Identifier: AGPL-3.0-only
// The text pages of the website (content/<language>/<name>.md) are written in a small
// part of Markdown and turned into HTML at build time. Anything outside that part is an
// error rather than a guess, so that a page never quietly shows something other than
// what its author meant; and nothing in it can load anything: raw HTML shows as text, links
// go only to pages of this website, and a picture is in the page itself.
//
//   ---              front matter, only first: "draft: true" or "draft: false"
//   ---
//   # Title          once, first: the page's <h1> and <title>
//   ## Heading {#id} a section; the id is required: [a-z0-9] words joined by "-"
//   ### Heading      a subsection, with an {#id} if it is linked to
//   text             a paragraph; a line break between two Latin characters becomes a
//                    space, next to any other character (Chinese, say) it disappears
//   - item, 1. item  lists; an item's further lines are indented to its text
//   > text           a block quote
//   ```              a code block, shown as written
//   | a | b |        a table: a header row, a row of ---, then the rows; \| is a "|"
//   ![a](name) text  a page of the app (tools/pictures.ts) with a text below it. What it
//                    shows, a, is for those who cannot see it. The next line can have
//                    another one, which stands next to it
//   `code`, **strong**, [text](/path), [text](/path#id), [text](#id)
//   \x               x as it is, for any ASCII punctuation x
//   ::: name         the lines up to the next ::: are only there in a build that knows
//   :::              `name` (tools/pages.ts), with what it knows in place of {value}
//   {{name}}         a fact of content/facts.json (tools/facts.ts), as plain text; an email
//                    address becomes a link to write to it. Not in `code`
//   （待定：…）      what somebody still has to decide, in English (To be decided: …):
//                    only a draft may have it, so that no page goes out with a gap in it.
//                    A page with a fact that is still to be decided is a draft by itself
//
// Indentation means something only in list items, and tabs are refused, so that what
// belongs to an item is never in doubt.

import { escapeHtml, type Html, raw, textOf } from "./html.ts";
import type { Picture } from "./pictures.ts";

export class MarkdownError extends Error {
  override name = "MarkdownError";
}

export interface Heading {
  level: 2 | 3;
  id: string | null;
  /** As written, and as HTML. */
  text: string;
  html: string;
}

export interface Document {
  title: string;
  /** Not final: the text says so, or a fact in it is still to be decided. */
  draft: boolean;
  /** Everything after the title. */
  body: Html;
  /** The same in two: what comes before the first ## heading, and each section from there. */
  lead: Html;
  sections: readonly { id: string; body: Html }[];
  /** The paragraph that the page starts with, as plain text; null where it has none. */
  summary: string | null;
  /** The ## and ### headings, in order. */
  headings: readonly Heading[];
  /** Every link target, as written. */
  links: readonly string[];
  /** The facts that the text has, in alphabetical order. */
  facts: readonly string[];
  /** The names of the pictures, in order. */
  pictures: readonly string[];
}

/**
 * What the ::: blocks of a text can ask for: every name there is, with its values in this
 * build, or with null when this build knows none.
 */
export type Known = Readonly<Record<string, Readonly<Record<string, string>> | null>>;

/** What a text can have as {{name}}: every name there is, with what stands there. */
export type Facts = Readonly<Record<string, string>>;

/** The picture of a name; null when there is none. */
export type Pictures = (name: string) => Picture | null;

interface Line {
  text: string;
  /** From 1, in the source file. */
  number: number;
}

type Block =
  | { kind: "heading"; heading: Heading }
  | { kind: "paragraph"; text: string; line: number }
  | { kind: "list"; ordered: boolean; items: Block[][] }
  | { kind: "code"; text: string }
  | { kind: "quote"; blocks: Block[] }
  | { kind: "table"; head: string[]; rows: string[][]; line: number }
  | { kind: "pictures"; shown: Shown[] };

/** A picture as written: what it shows, its name, and the text below it. */
interface Shown {
  what: string;
  name: string;
  text: string;
  line: number;
}

const WORD_ID = "[a-z0-9]+(?:-[a-z0-9]+)*";
const FENCE = /^```([a-z0-9-]*)$/;
const HEADING = /^(#+)(?: (.*))?$/;
const HEADING_ID = new RegExp(` \\{#(${WORD_ID})\\}$`);
const BULLET = /^- (.*)$/;
const NUMBERED = /^(\d{1,3})\. (.*)$/;
const QUOTE = /^>(?: (.*))?$/;
const TABLE_ROW = /^\|.*\|$/;
const TABLE_RULE = /^\|(?: *-{3,} *\|)+$/;
const PICTURE = new RegExp(`^!\\[([^\\]]+)\\]\\((${WORD_ID})\\) (.+)$`);
const CHOICE = /^::: ([a-z]+(?:-[a-z]+)*)$/;
const VALUE = /\{([a-z0-9_]+)\}/g;
const FACT = /\{\{([a-z]+(?:_[a-z]+)*)\}\}/y;
/** What is still to be decided, however the rest of it is written. */
export const UNDECIDED = /[（(]待定|\(To be decided/i;
/** An email address that needs no quoting, neither in an address nor in HTML. */
export const MAILBOX = /^[a-z0-9]+(?:[._+-][a-z0-9]+)*@(?:[a-z0-9]+(?:-+[a-z0-9]+)*\.)+[a-z]{2,}$/i;
const PUNCTUATION = /^[!-/:-@[-`{-~]$/;
/** Where a link may go: a page of this website, or a section of one. */
const HREF = new RegExp(`^(?:/(?:en/)?(?:${WORD_ID})?(?:#${WORD_ID})?|#${WORD_ID})$`);

class Parser {
  readonly headings: Heading[] = [];
  readonly links: string[] = [];
  readonly shown: string[] = [];
  /** The facts that the text has. */
  readonly used = new Set<string>();
  private readonly ids = new Set<string>();
  private readonly where: string;
  private readonly facts: Facts;
  private readonly pictures: Pictures;

  constructor(where: string, facts: Facts, pictures: Pictures) {
    this.where = where;
    this.facts = facts;
    this.pictures = pictures;
  }

  error(line: number, message: string): MarkdownError {
    return new MarkdownError(`${this.where}:${line}: ${message}`);
  }

  /** The lines that this build shows, with what it knows in them. */
  chosen(lines: readonly Line[], known: Known): Line[] {
    const shown: Line[] = [];
    let block: { start: number; values: Known[string] } | null = null;
    for (const line of lines) {
      if (block === null && line.text.startsWith(":::")) {
        const name = CHOICE.exec(line.text)?.[1];
        if (name === undefined || !Object.hasOwn(known, name)) {
          throw this.error(line.number, `::: and one of ${Object.keys(known).join(", ")}`);
        }
        block = { start: line.number, values: known[name] ?? null };
      } else if (line.text.startsWith(":::")) {
        if (line.text !== ":::") {
          throw this.error(line.number, "a ::: block ends with ::: before the next one");
        }
        block = null;
      } else if (block === null) {
        shown.push(line);
      } else if (block.values !== null) {
        shown.push({ ...line, text: this.filled(line, block.values) });
      }
    }
    if (block !== null) {
      throw this.error(block.start, "::: without its closing :::");
    }
    return shown;
  }

  private filled(line: Line, values: Readonly<Record<string, string>>): string {
    return line.text.replace(VALUE, (all, name: string) => {
      const value = Object.hasOwn(values, name) ? values[name] : undefined;
      if (value === undefined) {
        throw this.error(line.number, `${all} is not one of ${Object.keys(values).join(", ")}`);
      }
      return value;
    });
  }

  blocks(lines: readonly Line[], top: boolean): Block[] {
    const blocks: Block[] = [];
    let i = 0;
    while (i < lines.length) {
      const line = lines[i] as Line;
      const text = line.text;
      if (text.trim() === "") {
        i += 1;
        continue;
      }
      if (text.startsWith(" ")) {
        throw this.error(line.number, "indented line outside a list item");
      }
      if (text.startsWith("```")) {
        if (!FENCE.test(text)) {
          throw this.error(
            line.number,
            "a code block starts with ``` and maybe a language, like ```sh",
          );
        }
        const end = lines.findIndex((l, j) => j > i && l.text === "```");
        if (end === -1) {
          throw this.error(line.number, "``` without its closing ```");
        }
        blocks.push({
          kind: "code",
          text: lines
            .slice(i + 1, end)
            .map((l) => l.text)
            .join("\n"),
        });
        i = end + 1;
        continue;
      }
      const heading = HEADING.exec(text);
      if (heading !== null) {
        blocks.push(this.heading(line, heading, top));
        i += 1;
        continue;
      }
      if (QUOTE.test(text)) {
        const inner: Line[] = [];
        while (i < lines.length) {
          const quoted = QUOTE.exec((lines[i] as Line).text);
          if (quoted === null) {
            break;
          }
          inner.push({ text: quoted[1] ?? "", number: (lines[i] as Line).number });
          i += 1;
        }
        blocks.push({ kind: "quote", blocks: this.blocks(inner, false) });
        continue;
      }
      if (BULLET.test(text) || NUMBERED.test(text)) {
        const [list, next] = this.list(lines, i);
        blocks.push(list);
        i = next;
        continue;
      }
      if (startsTable(lines, i)) {
        const [table, next] = this.table(lines, i);
        blocks.push(table);
        i = next;
        continue;
      }
      if (startsPicture(text)) {
        const shown: Shown[] = [];
        while (startsPicture(lines[i]?.text ?? "")) {
          shown.push(this.picture(lines[i] as Line));
          i += 1;
        }
        blocks.push({ kind: "pictures", shown });
        continue;
      }
      const paragraph = [text];
      i += 1;
      while (i < lines.length) {
        const more = (lines[i] as Line).text;
        if (more.trim() === "" || startsBlock(lines, i)) {
          break;
        }
        if (more.startsWith(" ")) {
          throw this.error((lines[i] as Line).number, "indented line outside a list item");
        }
        paragraph.push(more);
        i += 1;
      }
      blocks.push({ kind: "paragraph", text: joinLines(paragraph), line: line.number });
    }
    return blocks;
  }

  private heading(line: Line, match: RegExpExecArray, top: boolean): Block {
    const level = (match[1] as string).length;
    if (level === 1) {
      throw this.error(line.number, "a page has one # title, its first line");
    }
    if (level > 3) {
      throw this.error(line.number, "headings go down to ### only");
    }
    if (!top) {
      throw this.error(line.number, "a heading cannot be in a list or a quote");
    }
    let text = match[2] ?? "";
    let id: string | null = null;
    const withId = HEADING_ID.exec(text);
    if (withId !== null) {
      id = withId[1] as string;
      text = text.slice(0, withId.index);
    }
    if (text.includes("{#")) {
      throw this.error(line.number, "an id is {#words-like-this} at the end of the heading");
    }
    if (text.trim() === "" || text !== text.trim()) {
      throw this.error(line.number, "a heading needs its text, with one space after the #s");
    }
    if (level === 2 && id === null) {
      throw this.error(line.number, "a ## heading needs an {#id}, so that links to it last");
    }
    if (id !== null) {
      if (this.ids.has(id)) {
        throw this.error(line.number, `the id ${id} is used twice`);
      }
      this.ids.add(id);
    }
    if (/\[[^\]]*\]\(/.test(text)) {
      throw this.error(line.number, "a heading cannot have a link");
    }
    const found: Heading = {
      level: level as 2 | 3,
      id,
      text,
      html: this.inline(text, line.number),
    };
    this.headings.push(found);
    return { kind: "heading", heading: found };
  }

  private picture(line: Line): Shown {
    const [, what, name, text] = PICTURE.exec(line.text) ?? [];
    if (what === undefined || name === undefined || text === undefined) {
      throw this.error(line.number, "a picture is ![what it shows](name) and the text below it");
    }
    return { what, name, text, line: line.number };
  }

  private list(lines: readonly Line[], start: number): [Block, number] {
    const ordered = NUMBERED.test((lines[start] as Line).text);
    const marker = ordered ? NUMBERED : BULLET;
    const items: Block[][] = [];
    let i = start;
    for (;;) {
      const line = lines[i] as Line;
      const match = marker.exec(line.text) as RegExpExecArray;
      if (ordered && Number(match[1]) !== items.length + 1) {
        throw this.error(line.number, `this item should be number ${items.length + 1}`);
      }
      const indent = " ".repeat(ordered ? (match[1] as string).length + 2 : 2);
      const content = (ordered ? match[2] : match[1]) as string;
      const item: Line[] = [{ text: content, number: line.number }];
      i += 1;
      while (i < lines.length) {
        const more = lines[i] as Line;
        if (more.text.trim() === "") {
          item.push({ text: "", number: more.number });
        } else if (more.text.startsWith(indent)) {
          item.push({ text: more.text.slice(indent.length), number: more.number });
        } else {
          break;
        }
        i += 1;
      }
      // Blank lines at the end are between the items, not in this one.
      while (item.length > 1 && (item.at(-1) as Line).text === "") {
        item.pop();
        i -= 1;
      }
      items.push(this.blocks(item, false));
      let next = i;
      while (next < lines.length && (lines[next] as Line).text.trim() === "") {
        next += 1;
      }
      if (next < lines.length && marker.test((lines[next] as Line).text)) {
        i = next;
        continue;
      }
      return [{ kind: "list", ordered, items }, i];
    }
  }

  private table(lines: readonly Line[], start: number): [Block, number] {
    const first = lines[start] as Line;
    const head = cells(first.text);
    const width = cells((lines[start + 1] as Line).text).length;
    if (width !== head.length) {
      throw this.error(first.number, "the row of --- has another number of columns");
    }
    const rows: string[][] = [];
    let i = start + 2;
    while (i < lines.length && TABLE_ROW.test((lines[i] as Line).text)) {
      const row = cells((lines[i] as Line).text);
      if (row.length !== head.length) {
        throw this.error(
          (lines[i] as Line).number,
          `this row has ${row.length} cells, not ${head.length}`,
        );
      }
      rows.push(row);
      i += 1;
    }
    return [{ kind: "table", head, rows, line: first.number }, i];
  }

  /** The fact that is named at `at`, and where the text goes on. */
  private fact(text: string, at: number, line: number): [string, number] {
    FACT.lastIndex = at;
    const [all, name = ""] = FACT.exec(text) ?? [];
    if (all === undefined || !Object.hasOwn(this.facts, name)) {
      throw this.error(line, `{{ and one of ${Object.keys(this.facts).join(", ")}, then }}`);
    }
    this.used.add(name);
    return [this.facts[name] as string, at + all.length];
  }

  /** The HTML of a run of text: `code`, **strong**, [links](/to), {{facts}}, \escapes. */
  inline(text: string, line: number, inLink = false): string {
    let out = "";
    let plain = "";
    const flush = () => {
      out += escapeHtml(plain);
      plain = "";
    };
    let i = 0;
    while (i < text.length) {
      const c = text[i] as string;
      if (c === "\\" && PUNCTUATION.test(text[i + 1] ?? "")) {
        plain += text[i + 1];
        i += 2;
        continue;
      }
      if (c === "`") {
        const end = text.indexOf("`", i + 1);
        if (end === -1) {
          throw this.error(line, "` without its closing `");
        }
        flush();
        out += `<code>${escapeHtml(text.slice(i + 1, end))}</code>`;
        i = end + 1;
        continue;
      }
      if (text.startsWith("{{", i)) {
        const [fact, end] = this.fact(text, i, line);
        if (MAILBOX.test(fact) && !inLink) {
          flush();
          out += `<a href="mailto:${escapeHtml(fact)}">${escapeHtml(fact)}</a>`;
        } else {
          plain += fact;
        }
        i = end;
        continue;
      }
      if (text.startsWith("**", i)) {
        const end = closing(text, "**", i + 2);
        if (end === -1 || end === i + 2) {
          throw this.error(line, "** without its closing **");
        }
        flush();
        out += `<strong>${this.inline(text.slice(i + 2, end), line, inLink)}</strong>`;
        i = end + 2;
        continue;
      }
      if (c === "[" && !inLink) {
        const close = closing(text, "]", i + 1);
        if (close !== -1 && text[close + 1] === "(") {
          const end = text.indexOf(")", close + 2);
          if (end === -1) {
            throw this.error(line, "a link without the ) after its address");
          }
          const href = text.slice(close + 2, end);
          if (!HREF.test(href)) {
            throw this.error(line, `links go only to this website's pages, not to ${href}`);
          }
          if (close === i + 1) {
            throw this.error(line, "a link needs its text");
          }
          this.links.push(href);
          flush();
          out += `<a href="${escapeHtml(href)}">${this.inline(text.slice(i + 1, close), line, true)}</a>`;
          i = end + 1;
          continue;
        }
      }
      plain += c;
      i += 1;
    }
    flush();
    return out;
  }

  render(blocks: readonly Block[]): string {
    return blocks.map((block) => this.renderBlock(block)).join("\n");
  }

  private renderBlock(block: Block): string {
    switch (block.kind) {
      case "heading": {
        const { level, id, html } = block.heading;
        return `<h${level}${id === null ? "" : ` id="${id}"`}>${html}</h${level}>`;
      }
      case "paragraph":
        return `<p>${this.inline(block.text, block.line)}</p>`;
      case "code":
        // It scrolls sideways on a phone, so the arrow keys have to get to it as well.
        return `<pre tabindex="0"><code>${escapeHtml(block.text)}</code></pre>`;
      case "quote":
        return `<blockquote>\n${this.render(block.blocks)}\n</blockquote>`;
      case "list": {
        const tag = block.ordered ? "ol" : "ul";
        const items = block.items.map((item) => `<li>${this.renderItem(item)}</li>`);
        return `<${tag}>\n${items.join("\n")}\n</${tag}>`;
      }
      case "table": {
        const row = (cells: readonly string[], tag: "th" | "td") =>
          `<tr>${cells.map((c) => `<${tag}>${this.inline(c, block.line)}</${tag}>`).join("")}</tr>`;
        return [
          '<div class="table"><table>',
          `<thead>${row(block.head, "th")}</thead>`,
          `<tbody>\n${block.rows.map((r) => row(r, "td")).join("\n")}\n</tbody>`,
          "</table></div>",
        ].join("\n");
      }
      case "pictures":
        // This one too scrolls sideways on a phone.
        return [
          '<div class="pictures" tabindex="0">',
          ...block.shown.map((shown) => this.renderPicture(shown)),
          "</div>",
        ].join("\n");
    }
  }

  private renderPicture({ what, name, text, line }: Shown): string {
    const picture = this.pictures(name);
    if (picture === null) {
      throw this.error(line, `there is no picture ${name}`);
    }
    this.shown.push(name);
    const { address, width, height } = picture;
    const seen = `<img src="${address}" width="${width}" height="${height}" alt="${escapeHtml(what)}">`;
    return `<figure>${seen}<figcaption>${this.inline(text, line)}</figcaption></figure>`;
  }

  /** A list item of one paragraph, maybe followed by a list, is written without <p>. */
  private renderItem(item: readonly Block[]): string {
    const [first, second, ...rest] = item;
    if (
      first?.kind === "paragraph" &&
      rest.length === 0 &&
      (second === undefined || second.kind === "list")
    ) {
      const text = this.inline(first.text, first.line);
      return second === undefined ? text : `${text}\n${this.renderBlock(second)}`;
    }
    return `\n${this.render(item)}\n`;
  }
}

function startsTable(lines: readonly Line[], i: number): boolean {
  return TABLE_ROW.test((lines[i] as Line).text) && TABLE_RULE.test(lines[i + 1]?.text ?? "");
}

const startsPicture = (text: string) => text.startsWith("![");

function startsBlock(lines: readonly Line[], i: number): boolean {
  const text = (lines[i] as Line).text;
  return (
    text.startsWith("```") ||
    HEADING.test(text) ||
    QUOTE.test(text) ||
    BULLET.test(text) ||
    NUMBERED.test(text) ||
    startsPicture(text) ||
    startsTable(lines, i)
  );
}

/** The cells of a table row; a "|" written as \| does not end one. */
function cells(row: string): string[] {
  return row
    .slice(1, -1)
    .split(/(?<!\\)\|/)
    .map((cell) => cell.trim().replaceAll("\\|", "|"));
}

/** Where `token` closes, from `from` on, past escapes and `code`; -1 if it does not. */
function closing(text: string, token: string, from: number): number {
  let i = from;
  while (i < text.length) {
    if (text[i] === "\\") {
      i += 2;
    } else if (text[i] === "`") {
      const end = text.indexOf("`", i + 1);
      if (end === -1) {
        return -1;
      }
      i = end + 1;
    } else if (text.startsWith(token, i)) {
      return i;
    } else {
      i += 1;
    }
  }
  return -1;
}

const latin = (c: string | undefined) => c !== undefined && c.charCodeAt(0) < 0x80;

/** The lines of a paragraph as one: a space between Latin text, nothing next to other. */
export function joinLines(lines: readonly string[]): string {
  let out = "";
  for (const line of lines.map((l) => l.trim())) {
    if (out !== "" && latin(out.at(-1)) && latin(line[0])) {
      out += " ";
    }
    out += line;
  }
  return out;
}

/** Parses the text of a page; `where` names it in errors. */
export function markdown(
  source: string,
  where: string,
  known: Known = {},
  facts: Facts = {},
  pictures: Pictures = () => null,
): Document {
  const parser: Parser = new Parser(where, facts, pictures);
  const lines = source.split(/\r?\n/).map((text, i) => ({ text: text.trimEnd(), number: i + 1 }));
  const all = parser.chosen(lines, known);
  const tab = all.find((l) => l.text.includes("\t"));
  if (tab !== undefined) {
    throw parser.error(tab.number, "tabs are not allowed: indent with spaces");
  }
  let i = 0;
  let draft = false;
  if (all[0]?.text === "---") {
    const end = all.findIndex((l, j) => j > 0 && l.text === "---");
    if (end === -1) {
      throw parser.error(1, "front matter without its closing ---");
    }
    for (const line of all.slice(1, end)) {
      const field = /^draft: (true|false)$/.exec(line.text);
      if (field === null) {
        throw parser.error(line.number, 'front matter has only "draft: true" or "draft: false"');
      }
      draft = field[1] === "true";
    }
    i = end + 1;
  }
  const undecided = all.find((l) => UNDECIDED.test(l.text));
  if (!draft && undecided !== undefined) {
    throw parser.error(undecided.number, "still to be decided, so the page is a draft");
  }
  while (i < all.length && (all[i] as Line).text === "") {
    i += 1;
  }
  const first = all[i];
  const title = first === undefined ? null : /^# (\S.*)$/.exec(first.text);
  if (first === undefined || title === null) {
    throw parser.error(first?.number ?? 1, "a page starts with its # title");
  }
  const blocks = parser.blocks(all.slice(i + 1), true);
  if (blocks.length === 0) {
    throw parser.error(first.number, "a page has more than its title");
  }
  // Every block is rendered once: that is also what collects the links and the facts.
  const lead: string[] = [];
  const sections: { id: string; html: string[] }[] = [];
  for (const block of blocks) {
    if (block.kind === "heading" && block.heading.level === 2) {
      sections.push({ id: block.heading.id ?? "", html: [] });
    }
    (sections.at(-1)?.html ?? lead).push(parser.render([block]));
  }
  const used = [...parser.used].sort();
  return {
    title: title[1] as string,
    draft: draft || used.some((name) => UNDECIDED.test(facts[name] as string)),
    body: raw([...lead, ...sections.flatMap((s) => s.html)].join("\n")),
    lead: raw(lead.join("\n")),
    sections: sections.map((s) => ({ id: s.id, body: raw(s.html.join("\n")) })),
    summary: blocks[0]?.kind === "paragraph" ? textOf(lead[0] as string) : null,
    headings: parser.headings,
    links: parser.links,
    facts: used,
    pictures: parser.shown,
  };
}

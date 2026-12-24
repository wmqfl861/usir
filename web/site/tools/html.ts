// SPDX-License-Identifier: AGPL-3.0-only
// HTML written at build time: the html`...` tag escapes every value put into it, unless
// it is already Html (another html`...`, or raw() for text that is HTML on purpose).

export class Html {
  readonly text: string;
  constructor(text: string) {
    this.text = text;
  }
  toString(): string {
    return this.text;
  }
}

const ESCAPES: Readonly<Record<string, string>> = {
  "&": "&amp;",
  "<": "&lt;",
  ">": "&gt;",
  '"': "&quot;",
  "'": "&#39;",
};

export function escapeHtml(text: string): string {
  return text.replace(/[&<>"']/g, (c) => ESCAPES[c] ?? c);
}

/** What a reader sees of HTML that was made here: no tags, and every character itself. */
export function textOf(written: string): string {
  const characters = new Map(Object.entries(ESCAPES).map(([c, escaped]) => [escaped, c]));
  return written.replace(/<[^>]*>/g, "").replace(/&#?\w+;/g, (e) => characters.get(e) ?? e);
}

/** Text that is HTML already; only for strings this repository writes. */
export function raw(text: string): Html {
  return new Html(text);
}

function piece(value: unknown): string {
  if (value instanceof Html) {
    return value.text;
  }
  if (Array.isArray(value)) {
    return value.map(piece).join("");
  }
  if (value === null || value === undefined || value === false) {
    return "";
  }
  return escapeHtml(String(value));
}

export function html(strings: TemplateStringsArray, ...values: unknown[]): Html {
  let out = strings[0] ?? "";
  values.forEach((value, i) => {
    out += piece(value) + (strings[i + 1] ?? "");
  });
  return new Html(out);
}

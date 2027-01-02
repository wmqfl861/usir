// SPDX-License-Identifier: AGPL-3.0-only
// Text that somebody else chose, where it stands among the page's own words: the sender
// of a message on another server, the name of a community or of a file. It can hold
// characters that turn the direction of what follows them, or that take no room, so that
// one account or name passes for another, or a word gets past a reader. Here the text
// stays in an element of its own, and every such character shows as its code point.

import { COMMON_TEXT as C } from "./strings.ts";

/**
 * Controls (but line ends and tabs), marks of direction, blanks without width, and letters
 * that are blank. The joiners (U+200C, U+200D) and the variation selectors stay, those of
 * Mongolian too (U+180B to U+180F): emoji and some scripts are written with them.
 */
const HIDDEN =
  /((?![\n\t\u200C-\u200D]|[\u180B-\u180F]|[\uFE00-\uFE0F]|[\u{E0100}-\u{E01EF}])[\p{Cc}\p{Zl}\p{Zp}\p{Default_Ignorable_Code_Point}\u2800\uFFF9-\uFFFB])/u;

/** An ID, an address or a type has nothing but the printable characters of ASCII. */
const NOT_IN_IDS = /([^\x21-\x7E])/u;

interface ForeignProps {
  text: string;
  /** An ID, an address or a type: letters that only look like those of ASCII show too. */
  id?: boolean;
  /** Longer texts are cut to this many characters. */
  most?: number | undefined;
}

export function Foreign({ text, id = false, most }: ForeignProps) {
  const letters = most === undefined ? null : [...text];
  const cut = letters !== null && most !== undefined && letters.length > most;
  const shown = cut ? letters.slice(0, most).join("") : text;
  // With its group in the pattern, split() gives the characters found at the odd places.
  const pieces = shown.split(id ? NOT_IN_IDS : HIDDEN);
  return (
    <bdi>
      {pieces.map((piece, index) =>
        index % 2 === 0 ? (
          piece
        ) : (
          <span key={index} class="codepoint" title={C.codepoint}>
            {`[U+${piece.codePointAt(0)?.toString(16).toUpperCase().padStart(4, "0")}]`}
          </span>
        ),
      )}
      {cut && "…"}
    </bdi>
  );
}

/** A value as JSON text, laid out to read, with the characters above escaped the JSON way. */
export function jsonText(value: unknown): string {
  return JSON.stringify(value, null, 2).replace(new RegExp(HIDDEN, "gu"), (character) =>
    character.replace(
      /[\s\S]/g,
      (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`,
    ),
  );
}

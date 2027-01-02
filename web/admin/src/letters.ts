// SPDX-License-Identifier: AGPL-3.0-only
// A few words to begin with for whomever an operator tells why (told.tsx), in both languages
// of the app whatever the console's own is: whoever reads them may know only the other one.

import type { Language } from "./language.ts";
import { LETTERS } from "./strings.ts";
import type { About } from "./told.tsx";
import { MAX_NOTE } from "./ui.tsx";

const ALL = Object.values(LETTERS).flatMap((letters) => Object.values(letters));
const BLANKS = ALL.flatMap((letter) => letter.match(/\u3010[^\u3011]+\u3011|\[[^\]]+\]/g) ?? []);

/** Whether some of what the operator has to fill in, which is in brackets, is as it was. */
export function hasBlanks(message: string): boolean {
  return BLANKS.some((blank) => message.includes(blank));
}

/**
 * ``message`` with the letter in ``language`` in it: in place of one that nothing was changed
 * in, otherwise below what the operator has written, as long as there is room for it.
 */
export function withLetter(message: string, language: Language, about: About): string {
  const letter = LETTERS[language][about];
  const written = message.trim();
  if (written === "" || ALL.includes(written)) {
    return letter;
  }
  const both = `${written}\n\n${letter}`;
  return written.includes(letter) || both.length > MAX_NOTE ? message : both;
}

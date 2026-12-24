// SPDX-License-Identifier: AGPL-3.0-only
// The language of the page: the one that the operator chose with the button in the frame,
// otherwise what the browser asks for, and English when it asks for neither. The choice is
// the only thing this page ever stores in the browser, and only once somebody made one.

export type Language = "zh" | "en";

/** The lang attribute of each language. */
export const LANG_TAG: Readonly<Record<Language, string>> = { zh: "zh-CN", en: "en" };

const KEY = "usir_admin_language";

export function pickLanguage(chosen: string | null, preferences: readonly string[]): Language {
  if (chosen === "zh" || chosen === "en") {
    return chosen;
  }
  // Chinese of any region and script.
  const first = preferences.find((preference) => /^(zh|en)\b/i.test(preference));
  return first !== undefined && /^zh\b/i.test(first) ? "zh" : "en";
}

function chosen(): string | null {
  try {
    return localStorage.getItem(KEY);
  } catch {
    return null; // the browser keeps nothing for this page
  }
}

/** Decided once: another one takes effect when the page loads again. */
export const LANGUAGE: Language = pickLanguage(chosen(), navigator.languages);

/** Stores the choice and loads the page again, which stays where it is. */
export function chooseLanguage(language: Language, window: Window): void {
  try {
    window.localStorage.setItem(KEY, language);
  } catch {
    return; // it would come back as it is
  }
  window.location.reload();
}

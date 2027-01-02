// SPDX-License-Identifier: AGPL-3.0-only
// What shows a page of the website. A link that came in a chat is opened by the chat
// app's own browser, and those open no other app, or only the few on a list of their
// own: the page has to go to the phone's browser first. Only the words of the page
// depend on the answer; what the browser says about itself stays in the page.

/** The parts of navigator that matter. */
export interface Device {
  userAgent: string;
  maxTouchPoints: number;
}

/**
 * "wechat", "qq" and "app" (any other): inside that app, on a phone. "computer": U社 does
 * not run there. "browser": a browser on a phone or a tablet, and whatever cannot be told.
 */
export type Where = "wechat" | "qq" | "app" | "computer" | "browser";

export function shownIn({ userAgent, maxTouchPoints }: Device): Where {
  const says = (name: RegExp) => name.test(userAgent);
  // A tablet that asks for desktop pages calls itself a Mac or a Linux computer; its
  // touch screen gives it away. Some Windows computers have one too.
  if (says(/\bWindows NT\b/) || (says(/\b(?:Macintosh|X11)\b/) && maxTouchPoints === 0)) {
    return "computer";
  }
  if (says(/\bMicroMessenger\//)) {
    return "wechat";
  }
  if (says(/\bQQ\//)) {
    return "qq";
  }
  // Browsers that look like an app's: QQ's (MQQBrowser), UC's and its sister.
  if (says(/Browser\/|\bQuark\//)) {
    return "browser";
  }
  // Alipay and DingTalk bring an engine of their own. Everywhere else a page inside an
  // app is in the system's web view: Android marks it, and on an iPhone or iPad it lacks
  // the "Safari/" that every browser there has.
  const apple = says(/\b(?:iPhone|iPad|iPod|Macintosh)\b/);
  return says(/\bAliApp\(/) || says(/; wv\)/) || (apple && !says(/\bSafari\//)) ? "app" : "browser";
}

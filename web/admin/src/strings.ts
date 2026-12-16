// SPDX-License-Identifier: AGPL-3.0-only
// The texts of the backend. Chinese for now; an English set can follow the same keys.

import { ApiError } from "./api.ts";

export const TEXT = {
  title: "U社 治理后台",
  checking: "正在确认登录状态……",
  signedOutTitle: "请用登录链接进入",
  signedOutBody:
    "后台没有密码。请部署方在服务器上运行 usir-admin link --name 名字，打开它打印的一次性链接。链接 15 分钟内有效，只能用一次；登录后 8 小时内有效，不会自动延长。",
  signedInAs: (actor: string, until: string) => `${actor} 已登录，有效到 ${until}`,
  logOut: "退出登录",
  loggedOut: "已经退出登录。",
  pending: "这一页还在做，接口已经可以经命令行 usir-admin call 调用。",
  notFound: "没有这一页。",
} as const;

export type Notice =
  "linkInvalid" | "sessionEnded" | "rateLimited" | "network" | "loggedOut" | "unknown";

export const NOTICES: Record<Notice, string> = {
  linkInvalid: "这个登录链接无效、已经用过或者已经过期，请部署方重新签发一个。",
  sessionEnded: "登录已经过期或者已经退出，请用新的登录链接再进入。",
  rateLimited: "失败的尝试太多，请稍后再试。",
  network: "连不上服务器，请检查网络后重试。",
  loggedOut: TEXT.loggedOut,
  unknown: "出了点问题，请稍后再试。",
};

/** What to tell the operator about a failed call; ``login`` for the exchange of a link. */
export function noticeFor(error: unknown, during: "login" | "session"): Notice {
  if (!(error instanceof ApiError)) {
    return "unknown";
  }
  if (error.status === 0) {
    return "network";
  }
  if (error.status === 429) {
    return "rateLimited";
  }
  if (error.status === 401 || error.status === 400) {
    return during === "login" ? "linkInvalid" : "sessionEnded";
  }
  return "unknown";
}

export const PAGES = [
  { path: "", title: "概况" },
  { path: "reports", title: "举报" },
  { path: "accounts", title: "账号" },
  { path: "communities", title: "社群" },
  { path: "media", title: "文件" },
  { path: "servers", title: "屏蔽的服务器" },
  { path: "invites", title: "邀请码" },
  { path: "settings", title: "可调数值" },
] as const;

export function formatTime(ts: number): string {
  return new Intl.DateTimeFormat("zh-CN", { dateStyle: "medium", timeStyle: "short" }).format(
    new Date(ts),
  );
}

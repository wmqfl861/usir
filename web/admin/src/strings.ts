// SPDX-License-Identifier: AGPL-3.0-only
// The texts of the backend. Chinese for now; an English set can follow the same keys.

import { ApiError } from "./api.ts";
import { DirectoryError, type ListingStatus } from "./directory.ts";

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

/** Texts of the calls to this server's admin API (admin-governance.yaml). */
export const ADMIN_TEXT = {
  badRequest: "服务器不接受这个请求，请检查填写的内容。",
  notKnown: "没有找到，可能已经被别的运营者处理过了，请刷新。",
  conflict: "现在不能这样做，请刷新后再看。",
  tooMany: "操作太频繁，请稍后再试。",
} as const;

/** What to tell the operator about a failed call to this server's admin API. */
export function adminNotice(error: unknown): string {
  if (!(error instanceof ApiError)) {
    return NOTICES.unknown;
  }
  switch (error.status) {
    case 0:
      return NOTICES.network;
    case 400:
      return ADMIN_TEXT.badRequest;
    case 404:
      return ADMIN_TEXT.notKnown;
    case 409:
      return ADMIN_TEXT.conflict;
    case 413:
      return COMMON_TEXT.tooLong;
    case 429:
      return ADMIN_TEXT.tooMany;
    default:
      return NOTICES.unknown;
  }
}

export const REPORT_TEXT = {
  origin: "来源",
  local: "本服务器的用户举报的",
  inbound: "别的服务器转来的",
  received: (time: string) => `${time} 收到`,
  receivedFrom: (time: string, server: string) => `${time} 收到，来自 ${server}`,
  community: "举报社群",
  dm: "举报私聊里的骚扰",
  communityOn: (server: string) => `社群建在 ${server}`,
  reportedUser: (user: string) => `被举报的账号：${user}`,
  listed: "举报时社群在目录里",
  counts: (all: number, verified: number) => `证据 ${all} 条，其中核对属实 ${verified} 条`,
  noEvidence: "没有附证据",
  details: "查看详情",
  hideDetails: "收起",
  reporter: (user: string) => `举报人：${user}`,
  sourceId: (id: string) => `对方服务器上的编号：${id}`,
  handedOver: "转交给",
  notHandedOver: "没有转交。",
  showContent: "查看证据内容",
  contentHint:
    "查看会记进治理日志：什么时候、哪位运营者看的。核对过的内容在举报处理完以后保留一段时间（可调数值 governance.report_retention_days），然后删除。",
  showNow: "查看",
  noContent:
    "没有可以显示的内容：可能证据都没有核对属实、内容已经过了保留期，或者服务器没有配证据密钥。",
  viewed: (time: string) => `上次查看证据内容：${time}`,
  outcome: "处理结果",
  resolvedAt: (time: string) => `${time} 处理`,
  resolveHint: "处理结果只记在这台服务器上，不通知举报人，也不告诉别的服务器。",
  changeResolution: "改处理结果",
} as const;

export const ORIGIN_LABELS = {
  local: REPORT_TEXT.local,
  inbound: REPORT_TEXT.inbound,
} as const;

export const OUTCOME_LABELS = {
  no_action: "没有发现问题",
  action_taken: "已经处理（在备注里写明做了什么）",
  invalid: "举报不实或滥用举报",
} as const;

export const HANDED_OVER_KINDS = {
  community_server: "社群所在的服务器",
  peer_server: "对方账号所在的服务器",
  directory: "目录",
} as const;

export const HANDED_OVER_STATES = {
  pending: "还没取走",
  picked_up: "已取走",
  expired: "一小时内没有取走",
} as const;

/** The directory's pages, only in the official server's backend. */
export const DIRECTORY_PAGES = [
  { path: "directory", title: "目录里的社群" },
  { path: "directory/review", title: "待审核" },
  { path: "directory/reports", title: "目录的举报" },
  { path: "directory/servers", title: "拒收的服务器" },
  { path: "directory/keywords", title: "关键词" },
  { path: "directory/categories", title: "分类" },
] as const;

/** Texts that several pages use. */
export const COMMON_TEXT = {
  loading: "正在读取……",
  empty: "没有。",
  more: "再读一页",
  all: "全部",
  state: "状态",
  open: "待处理",
  resolved: "已处理",
  noteLabel: "备注（只有运营者看得到，最多 1000 字）",
  confirm: "确定",
  cancel: "取消",
  reload: "刷新",
  resolve: "处理完",
  reopen: "重新打开",
  note: (note: string) => `备注：${note}`,
  comment: (text: string) => `举报人的说明：${text}`,
  evidence: (n: number) => `证据 ${n} 条`,
  evidenceBy: (by: string) => `由 ${by} 核对`,
  noEvidence: "没有附证据。",
  fromReported: "被举报人发的",
  fromReporter: "举报人发的",
  wholeContent: "完整内容",
  tooLong: "内容太长了。",
} as const;

export const DIRECTORY_TEXT = {
  ...COMMON_TEXT,
  group: "目录",
  checking: "正在确认这台服务器是否管理目录……",
  status: "状态",
  remove: "下架",
  restore: "恢复",
  approve: "通过审核",
  editNote: "改备注",
  removeCommunity: "下架这个社群",
  reviewReason: (word: string) => `命中关键词：${word}`,
  lastError: (word: string) => `原因：${word}`,
  approved: "当前内容已经审核通过",
  members: (n: number) => `${n} 名成员`,
  since: (time: string) => `${time} 起`,
  submitted: (time: string) => `提交于 ${time}`,
  received: (from: string, time: string) => `${time} 收到，来自 ${from}`,
  reported: (time: string) => `${time} 举报`,
  noListing: "目录里已经没有这个社群。",
  rejectedHint: "这个社群所在的服务器在拒收名单里，从“拒收的服务器”一页放回以后才能操作。",
  listHint:
    "整份替换：保存的是这一页上现在的样子。两位运营者同时修改时，后保存的为准，所以改之前先刷新。",
  add: "加入",
  delete: "删除",
  save: "保存",
  saved: "已保存。",
  serverPlaceholder: "服务器名，例如 example.org",
  keywordPlaceholder: "关键词：社群的名称、简介或标签含有它时，进入审核",
  badServer: "这不是服务器名。",
  badKeyword: "关键词不能是空的，最长 255 个字。",
  duplicate: "已经在名单里了。",
  categoriesVersion: (v: number) => `当前版本 ${v}`,
  categoryKey: "键（小写字母开头，只有小写字母、数字和下划线，最长 32 个字；用过的不要改）",
  categoryZh: "中文名",
  categoryEn: "英文名",
  badCategory: "每个分类要有不重复的键，中文名和英文名都不能是空的，最长 64 个字。",
  categoriesHint:
    "删除一个分类不会让用着它的社群下架。键一旦用过就不要改，App 和服务器按键记住分类。",
  noDirectory: "这台服务器的后台不管理目录，只有官方服务器的后台有这几页。",
  unreachable:
    "连不上目录：可能是网络不通、模块配置里目录的地址（directory_console_url）不对，或者目录配置 [admin] 一节的 origins 里没有这个后台的地址。",
  refused:
    "目录不接受这台服务器签的断言：请检查模块的断言密钥和目录配置里的 [admin] 一节是否对得上。",
  notKnown: "目录里没有这个社群或这条举报，可能已经被别的运营者处理过了，请刷新。",
  badRequest: "目录不接受这个请求，请检查填写的内容。",
  failed: "目录出了点问题，请稍后再试。",
} as const;

export const STATUS_LABELS: Record<ListingStatus, string> = {
  pending: "等待拉取",
  listed: "已收录",
  review: "待审核",
  delisted: "已撤下（服务器不再上架或资料不合格）",
  unreachable: "连不上，已撤下",
  removed: "运营者下架",
  rejected_server: "所在服务器被拒收",
};

/** client-governance.yaml ReportReason; unknown values show as other. */
export const REASON_LABELS: Readonly<Record<string, string>> = {
  spam: "垃圾信息",
  scam: "诈骗",
  harassment: "骚扰",
  hate: "仇恨",
  violence: "暴力",
  sexual: "色情",
  minors: "涉及未成年人",
  illegal: "违法",
  impersonation: "冒充",
  other: "其他",
};

export function reasonLabel(reason: string): string {
  return REASON_LABELS[reason] ?? (REASON_LABELS.other as string);
}

export const EVIDENCE_LABELS = {
  verified: "核对属实",
  failed: "核对失败",
  not_found: "服务器上没有",
  unverified: "未经核实（直连消息）",
} as const;

/** What to tell the operator about a failed call to the directory. */
export function directoryNotice(error: unknown): string {
  if (error instanceof DirectoryError) {
    if (error.noDirectory) {
      return DIRECTORY_TEXT.noDirectory;
    }
    switch (error.status) {
      case 0:
        return DIRECTORY_TEXT.unreachable;
      case 400:
        return DIRECTORY_TEXT.badRequest;
      case 401:
        return DIRECTORY_TEXT.refused;
      case 404:
        return DIRECTORY_TEXT.notKnown;
      case 413:
        return DIRECTORY_TEXT.tooLong;
      case 429:
        return NOTICES.rateLimited;
      default:
        return DIRECTORY_TEXT.failed;
    }
  }
  if (error instanceof ApiError && error.status === 0) {
    return NOTICES.network;
  }
  if (error instanceof ApiError && error.status === 429) {
    return NOTICES.rateLimited;
  }
  return NOTICES.unknown;
}

export function formatTime(ts: number): string {
  return new Intl.DateTimeFormat("zh-CN", { dateStyle: "medium", timeStyle: "short" }).format(
    new Date(ts),
  );
}

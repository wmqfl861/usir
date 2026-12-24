// SPDX-License-Identifier: AGPL-3.0-only
// The texts of the backend. Chinese for now; an English set can follow the same keys.

import {
  USIR_AUTH_OWNS_COMMUNITIES,
  USIR_COMMUNITY_DISSOLVED,
  USIR_COMMUNITY_NOT_FOUND,
  USIR_GOVERNANCE_APPEAL_PERIOD,
  USIR_GOVERNANCE_IS_LOCAL,
  USIR_GOVERNANCE_NOT_LOCAL,
  USIR_GOVERNANCE_NOT_SUSPENDED,
} from "../../shared/error_codes.ts";
import { ApiError } from "./api.ts";
import { DirectoryError, type ListingStatus } from "./directory.ts";
import type { Action } from "./governance.ts";

export const TEXT = {
  title: "U社 治理后台",
  menu: "菜单",
  checking: "正在确认登录状态……",
  signedOutTitle: "请用登录链接进入",
  signedOutBody:
    "后台没有密码。请部署方在服务器上运行 usir-admin link --name 名字，打开它打印的一次性链接。链接 15 分钟内有效，只能用一次；登录后 8 小时内有效，不会自动延长。",
  signedInAs: (actor: string, until: string) => `${actor} 已登录，有效到 ${until}`,
  logOut: "退出登录",
  loggedOut: "已经退出登录。",
  notFound: "没有这一页。",
} as const;

export type Notice =
  "linkInvalid" | "sessionEnded" | "rateLimited" | "network" | "loggedOut" | "allEnded" | "unknown";

export const NOTICES: Record<Notice, string> = {
  linkInvalid: "这个登录链接无效、已经用过、已经过期或者已经作废，请部署方重新签发一个。",
  sessionEnded: "登录已经过期或者已经退出，请用新的登录链接再进入。",
  rateLimited: "失败的尝试太多，请稍后再试。",
  network: "连不上服务器，请检查网络后重试。",
  loggedOut: TEXT.loggedOut,
  allEnded:
    "所有人的后台登录都已经结束，以前签发的登录链接也作废了。请用新的登录链接再进入，进来以后看看“治理日志”，有没有不是你们做的改动。",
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
  { path: "announcements", title: "公告" },
  { path: "invites", title: "邀请码" },
  { path: "retention", title: "保留期" },
  { path: "storage", title: "存储额度" },
  { path: "settings", title: "可调数值" },
  { path: "log", title: "治理日志" },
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
  lookup: "按编号找一条举报",
  idLabel: "举报编号",
  idPlaceholder: "r_……",
  find: "查找",
  badId: "这不是举报编号。它是 r_ 加上 22 个字母、数字、- 或 _，大小写有区别。",
  unknownId:
    "这台服务器上没有这个编号的举报。请对照举报人 App 上的编号再看一遍，大小写也要一样。举报人的账号在别的服务器上的，那个编号只有那台服务器查得到。",
  backToList: "回到列表",
  /** The same as in the reporter's app. */
  id: (id: string) => `举报编号：${id}`,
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
  listedSaid: (server: string) => `${server} 说举报时社群在目录里`,
  counts: (all: number, here: number) => `证据 ${all} 条，其中本服务器核对属实 ${here} 条`,
  countsSaid: (said: number, server: string) => `，另有 ${said} 条只是 ${server} 说核对属实`,
  noEvidence: "没有附证据",
  details: "查看详情",
  hideDetails: "收起",
  reporter: (user: string) => `举报人：${user}`,
  reporterGone: "举报人和举报人的说明已经过了保留期，删掉了。",
  roomGone: "过了保留期，是哪一个私聊也不再留着：从它看得出是谁举报的。",
  sourceId: (id: string) => `对方服务器上的编号：${id}`,
  handedOver: "转交给",
  notHandedOver: "没有转交。",
  showContent: "查看证据内容",
  contentHint:
    "查看会记进治理日志：什么时候、哪位运营者看的。核对过的内容、举报人和举报人的说明，还有是哪一个私聊，在举报处理完以后保留一段时间（可调数值 governance.report_retention_days），然后删除。",
  showNow: "查看",
  noContent:
    "没有可以显示的内容：可能证据都没有核对属实、内容已经过了保留期，或者服务器没有配证据密钥。",
  viewed: (time: string) => `上次查看证据内容：${time}`,
  outcome: "处理结果",
  resolvedAt: (time: string) => `${time} 处理`,
  resolveHint:
    "处理结果只记在这台服务器上，不通知举报人，也不告诉别的服务器。备注一直留着，里面不要写举报人是谁。",
  changeResolution: "改处理结果",
} as const;

export const ACCOUNT_TEXT = {
  lookup: "查找一个账号",
  userIdLabel: "账号 ID",
  userIdPlaceholder: "@名字:服务器名",
  find: "查找",
  badUserId:
    "这不是账号 ID，格式是 @名字:服务器名，名字只有小写字母、数字和 ._=/+-，服务器名也不带大写字母。",
  list: "列出",
  suspendedList: "暂停中的账号",
  deactivatedList: "已停用的账号",
  created: (time: string) => `${time} 注册`,
  suspendedAt: (time: string) => `${time} 起暂停`,
  appealUntil: (time: string) => `申诉期到 ${time}`,
  deactivatedAt: (time: string) => `${time} 停用`,
  tierUpgrade: (time: string) => `${time} 升到普通额度`,
  suspend: "暂停",
  unsuspend: "恢复",
  editNote: "改备注",
  deactivate: "停用",
  suspendHints: [
    "暂停以后，这个账号还能登录、阅读、退出房间和删除自己的消息，不能再发言、加入、邀请、发起私聊和上传文件。申诉期从现在开始算，到期以前只能保持暂停或者恢复，不能停用。",
    "暂停不切断它已有的私聊：那些消息在两部手机之间直接传，不经过服务器，改过的 App 可以接着发。有人正受它骚扰的，请那个人在 App 里拉黑它，马上就收不到了；停用以后，它自己也发不出去。",
  ],
  deactivateHint:
    "停用不能撤销：这个账号 ID 永远不能再注册，它用过的邮箱、手机号和第三方账号也不能再注册新账号。名下还有社群的，要先在“社群”一页关闭它们，等几天以后它们解散了才能停用。",
  confirmUserId: (userId: string) => `确认停用：请再输入一遍账号 ID ${userId}`,
  inAppeal: (time: string) => `还在申诉期内，${time} 以后才能停用。`,
  final: "已停用，不能恢复。",
  ownsCommunities: (count: number) =>
    `这个账号名下还有 ${count} 个社群，要先在“社群”一页关闭它们，等几天以后它们解散了才能停用。`,
  notSuspended: "这个账号没有处于暂停状态，请刷新后再看。",
  notLocal: "只能处理本服务器的账号。",
  invalid: "服务器不接受这个请求：服务账号不能暂停或停用，或者填写的内容不对。",
  notFound: "没有这个账号，或者它已经停用了，请刷新后再看。",
  removeGuard: "关掉登录保护口令",
  guardHints: [
    "给忘了口令、手边又没有登录着的手机的人用。关掉以后，谁收得到这个账号的验证码，谁就能登录它，所以先核实来找你的是账号的主人，不是只拿到了号码或邮箱的人。",
    "要当面或者视频确认，或者请认识本人的人这样确认。从这个号码打来的电话、发来的短信，从这个邮箱发来的信都不算证明。核实不了就不要关。",
    "号码换了主人，新主人登录不了、来要求关掉的，也不要关：那等于把原来主人的账号交出去。",
    "备注里只写怎样核实的，不要写姓名、号码和邮箱。",
  ],
  guardRemoved: "已经关掉。请本人马上登录，再在 App 里设一个新的口令。",
  noGuard: "这个账号没有设登录保护口令。",
} as const;

export const ACCOUNT_STATES = {
  active: "正常",
  suspended: "暂停中",
  deactivated: "已停用",
} as const;

export const ACCOUNT_TIERS = {
  low: "低档额度",
  standard: "普通额度",
} as const;

export const COMMUNITY_TEXT = {
  act: "处理一个社群",
  choose: "确定",
  close: "关闭社群",
  closeHint:
    "关闭以后，社群先冻结几天（可调数值 governance.closure_days，默认 7 天）：谁也不能在里面发言、邀请和改设置，新的人进不来，目录里也下架；成员还能看，也能退出。这几天里可以撤销，一切照旧。时间到了才解散，那以后就收不回来了：成员被移出，十来分钟后频道连同消息和文件一起删除，服务器不再重建它。已经收到的举报和证据不受影响。只能关闭建在本服务器上的社群；别的服务器上的社群请在下面屏蔽。",
  spaceIdLabel: "社群的空间 ID",
  spaceIdPlaceholder: "! 开头的房间 ID",
  badSpaceId: "这不是房间 ID，格式是 ! 开头的一串字母、数字和 ._~+/=:-。",
  confirmClose: (spaceId: string) => `确认关闭：请再输入一遍空间 ID ${spaceId}`,
  closed: (time: string) =>
    `已经关闭，社群冻结了。${time} 解散，在那以前可以在下面的“正在关闭的社群”里撤销。`,
  reopen: "撤销关闭",
  blockedNow: "已经屏蔽，见下面的“屏蔽的社群”。",
  blocked: "屏蔽的社群",
  blockHint:
    "屏蔽别的服务器上的社群：本服务器的用户退出它的空间和频道，不能再加入，双向的邀请都被拒，经本服务器搜索目录时也不再出现。别的服务器上的副本不受影响。",
  block: "屏蔽",
  unblock: "解除屏蔽",
  unblockHint: "解除以后，已经退出的成员不会自动回来。",
  editNote: "改备注",
  blockedAt: (time: string) => `${time} 屏蔽`,
  createdOn: (server: string) => `建在 ${server}`,
  delistToo: "也在目录里下架",
  delistHint:
    "下架以后，目录不再收录这个社群，它的服务器再提交也不收，直到在“目录里的社群”一页恢复它。",
  delisted: "目录里已经下架。",
  notListed: "目录里没有这个社群，不用下架。",
  notLocal: "这个社群不是建在本服务器上的，不能在这里关闭，请屏蔽它。",
  isLocal: "这个社群建在本服务器上，不能屏蔽，请关闭它。",
  notFound: "没有这个社群：它可能已经解散了，或者这不是社群的空间。",
  dissolved: "这个社群已经解散了，收不回来。",
} as const;

/** The communities that are being closed (closing-communities.tsx). */
export const CLOSING_TEXT = {
  title: "正在关闭的社群",
  hint: "冻结了、还没有解散的社群，最先解散的在前面。到了时间就解散，收不回来；在那以前撤销，成员、消息和设置都还在。",
  closedAt: (time: string) => `${time} 关闭`,
  dissolvesAt: (time: string) => `${time} 解散`,
  reopenHint:
    "撤销以后，社群马上恢复原样：成员又能发言，群主和管理员又能管理，上架了的会回到目录里。",
  notClosing: "这个社群没有正在关闭：可能已经有人撤销了，或者时间到了，收不回来。请刷新后再看。",
  line: (time: string) => `，${time} 解散`,
  more: "还有更多，都在“社群”一页。",
  notYours: "到了时间就解散，收不回来。不是你关的，或者关错了，现在还能撤销，一切照旧。",
  open: "去看，或者撤销",
  unavailable: "读不到。",
} as const;

/** The communities that their owners list (listed-communities.tsx). */
export const LISTED_TEXT = {
  title: "上架的社群",
  hint: (directory: string | undefined) =>
    `群主上架了的社群，和社群目录${directory === undefined ? "" : ` ${directory} `}最近一次的回答。上架在这台服务器上马上生效，收不收由目录决定。`,
  noDirectory: "这台服务器没有连接社群目录：用户不能搜索社群，群主也不能把社群上架。",
  show: "显示",
  problems: "目录没有收录的",
  all: "全部",
  noProblems: "没有。上架的社群，目录都收下了，或者正在告诉它。",
  since: (state: string, time: string) => `${state}，${time} 起`,
  answered: (time: string) => `目录上次回答：${time}`,
  neverAnswered: "目录还没有回答过",
  next: (time: string) => `下次告诉目录：${time}`,
} as const;

interface ListingState {
  label: string;
  hint?: string;
}

const WAITING: ListingState = { label: "正在告诉目录" };

/** DirectoryListingState of client-governance.yaml. */
const LISTING_STATES = new Map<string, ListingState>([
  ["waiting", WAITING],
  [
    "no_answer",
    {
      label: "目录没有回答",
      hint: "这台服务器连不上目录，或者目录出了错。服务器会自己再试。",
    },
  ],
  [
    "taken",
    {
      label: "目录收下了",
      hint: "新上架或者刚改过的，可能要等目录的运营者看过，才搜得到。",
    },
  ],
  [
    "unreachable",
    {
      label: "目录取不到资料",
      hint: "目录要从这台服务器取社群的资料，取不到。请用别的网络（例如手机的流量）打开这台服务器的 /_usir/public/v1/version：没有内容，就是从外面连不上。改好以后不用做别的，服务器会自己再试。",
    },
  ],
  ["refused", { label: "目录没有收" }],
]);

/** What a state means to the operator; one that is not known here says as much as waiting. */
export function listingState(state: string): ListingState {
  return LISTING_STATES.get(state) ?? WAITING;
}

/** Rejected of directory.yaml: those that somebody can do something about. */
const REFUSALS = new Map([
  ["removed", "目录的运营者下架了它，只有他们能恢复。"],
  ["server_rejected", "目录不收这台服务器上的社群。"],
  [
    "not_usir_server",
    "目录认不出这是 U社 的服务器：从外面打开 /_usir/public/v1/version，应该有内容，里面写着 listing。",
  ],
  [
    "card_invalid",
    "社群的资料不合目录的要求，例如没有名称，或者标签里有重复的、空的。要群主来改。",
  ],
  ["invite_only", "仅限邀请的社群不能上架。"],
]);

/** Why the directory refused a community. */
export function refusal(reason: string | undefined): string {
  return reason === undefined
    ? "目录没有说原因。"
    : (REFUSALS.get(reason) ?? `目录给的原因：${reason}`);
}

export const MEDIA_TEXT = {
  find: "按地址处理一个文件",
  uriLabel: "文件的地址",
  uriPlaceholder: "mxc://服务器名/文件 ID",
  badUri: "这不是文件的地址，格式是 mxc://服务器名/文件 ID。",
  choose: "确定",
  community: "一个社群在这台服务器上的文件",
  communityHint: "列出本服务器的用户为这个社群上传的文件，社群建在别的服务器上的也可以。新的在前。",
  list: "列出",
  noCommunity: "这台服务器不知道这个社群，也没有它的文件。",
  noFileList: "这台服务器还列不出社群的文件。",
  inRoom: (roomId: string) => `在 ${roomId}`,
  quarantine: "隔离",
  unquarantine: "解除隔离",
  delete: "删除",
  quarantineHint:
    "隔离以后这台服务器不再提供这个文件。本服务器的文件，和别的服务器的文件在这里的副本，都可以隔离；别的服务器保存的副本不受影响。内容一模一样的文件一起隔离，包括以后再传上来的；解除时也一起解除。同样的内容又从别的服务器发来的，地址不同，要再隔离一次。",
  deleteHint:
    "删除不能撤销，只能删除本服务器的文件，社群的文件空间随之退回。为举报留下的那一份也一起删掉，以后就没有证据了；只是不让用户看到的话，请隔离。别的服务器的文件也请隔离。",
  confirmDelete: "确认删除",
  quarantined: "已经隔离。",
  unquarantined: "已经解除隔离。",
  deleted: "已经删除。",
  quarantinedFlag: "已隔离",
  uploaded: (user: string, time: string) => `${user} 在 ${time} 上传`,
  notFound: "已经没有这个文件：过了保留期、消息撤回了、文件删除了，或者从来没有传完。",
  notLocal: "这是别的服务器的文件，不能在这里删除，请隔离。",
  unreachable: "那台服务器连不上，或者没有给出这个文件，请稍后再试。",
  tooLarge: "这个文件超过了这台服务器收文件的上限，取不来。",
} as const;

/** Looking at one file, on the files page and in the evidence of a report. */
export const FILE_TEXT = {
  inMessage: (n: number) => `消息里的文件（${n} 个）`,
  inMessageHint: "点“查看内容”才会去取，每次查看都记进治理日志。",
  keptHint:
    "收到举报时这台服务器上有的文件会留下一份，和举报的内容一起删除：消息撤回或者文件到期以后，这里照样看得到。",
  thumbnailHint: "缩略图是另一个文件，要隔离就两个都隔离。",
  parts: { file: "文件", thumbnail: "缩略图" },
  encrypted: "端到端加密的，消息里有它的密钥",
  plain: "没有加密",
  stated: "发送人写的：",
  badAddress: "这个地址不是服务器上的文件，后台不去打开它。",
  incomplete: "消息里解开它的密钥不完整，App 也打不开这个文件。",
  show: "查看内容",
  close: "收起",
  loading: "正在取文件……",
  picture: "这个文件是一张图片",
  notHeld: (server: string) =>
    `这台服务器没有存这个文件。可以向 ${server} 取一份：那台服务器会知道是这台服务器来取的，给什么也由它决定。`,
  fetch: (server: string) => `向 ${server} 取`,
  kept: "这是收到举报时留下的那一份，原来的文件可能已经没有了。",
  keptForOther: (reportId: string) => `原来的文件已经没有了，这是为举报 ${reportId} 留下的那一份。`,
  notKept: "收到举报时没有留下这个文件，这是现在的。",
  unchecked: "别的服务器的文件如果没有加密，就核对不了，不一定是当初发的那个。",
  other: "取到的文件和消息里写的校验值对不上，不是发送人发的那个，App 也打不开它。",
  broken: "这个浏览器显示不了它，可以保存下来再看。",
  unknown: "不是后台认得的图片、声音或者视频，只能保存下来再看。",
  unknownOrEncrypted:
    "不是后台认得的图片、声音或者视频，只能保存下来再看。端到端加密的文件在这里只是密文；被举报的，在举报的证据里才看得到内容。",
  save: (name: string) => `保存为 ${name}`,
  saveHint:
    "它可能就是用来害人的，所以存成 .bin，双击不会运行。要改名打开，先查毒，或者在不怕出事的电脑上开。",
} as const;

export const SERVER_TEXT = {
  add: "屏蔽一台服务器",
  list: "屏蔽名单",
  entryLabel: "服务器名，或者 *. 加域名",
  entryPlaceholder: "spam.example 或 *.spam.example",
  badEntry:
    "这不是服务器名：写不带端口的服务器名，或者 *. 加一个域名（只匹配它下面的服务器，不含它自己）。",
  block: "屏蔽",
  unblock: "解除屏蔽",
  editNote: "改备注",
  blockedAt: (time: string) => `${time} 屏蔽`,
  hint: "屏蔽立刻生效：入口代理拒绝它的联邦请求；它的用户被移出建在本服务器上的社群，他们在别处发的消息不显示；本服务器的用户退出建在它上面的社群和与它的用户的私聊，不能再加入，也不能邀请它的用户，它发来的邀请被拒。有些情形拦不住，见 docs/adr/0004-server-blocking.md。",
  confirmBlock: (entry: string) =>
    `屏蔽 ${entry}：它的用户会被移出建在本服务器上的社群，本服务器的用户会退出建在它上面的社群和与它的用户的私聊。以后解除屏蔽，他们不会自动回来，要自己重新加入。`,
  confirm: "确认屏蔽",
  unblockHint:
    "解除以后，它的用户可以重新加入本服务器上的社群，已经移出和退出的不会自动回来。它会补发积压的消息，屏蔽期间在别的服务器上的社群里发的，有些这时才显示。",
  own: "不能屏蔽本服务器自己，也不能写一个匹配它的条目。",
  notFound: "名单里没有这一条，可能已经被别的运营者解除了。",
} as const;

export const CONFIG_TEXT = {
  current: (value: string) => `现在是 ${value}`,
  byDefault: (value: string) => `默认 ${value}`,
  range: (min: string, max: string) => `可以设 ${min} 到 ${max}`,
  atLeast: (min: string) => `至少 ${min}`,
  atMost: (max: string) => `最多 ${max}`,
  on: "开",
  off: "关",
  save: "保存改动",
  saveCount: (n: number) => `保存 ${n} 项改动`,
  discard: "撤销改动",
  undo: "不改了",
  toDefault: "改回默认",
  unitOf: (key: string) => `${key} 的单位`,
  changed: "已改",
  saved: "已经保存，立即生效，不用重启。",
  savedForLater: "已经保存。改短的保存期要等几天才生效，日期写在那一项下面；别的改动立即生效。",
  waiting: (next: string, from: string, now: string) =>
    `已经改成 ${next}，${from} 起生效，那时会删掉更早的内容，收不回来。在那以前仍按 ${now}。`,
  lowering: (days: number) =>
    `改短以后会删掉更早的内容，收不回来，所以保存以后要过 ${days} 天才生效，这几天里可以改回来。`,
  loweringCount: (n: number) =>
    `有 ${n} 项把保存期改短了，到时候会删掉更早的内容，收不回来。什么时候生效，写在那一项下面。`,
  takeBack: (value: string) => `收回，仍用 ${value}`,
  noChanges: "没有改动。",
  fixFirst: "有填得不对的地方，改好以后才能保存。",
  notType: "这里要填一个数。",
  notInteger: "这里要填一个整数。",
  tooSmall: (min: string) => `不能小于 ${min}。`,
  tooLarge: (max: string) => `不能大于 ${max}。`,
  notChoice: "只能从列出的几项里选。",
  refused: "服务器没有接受这次修改，一项也没有改。请刷新后再看，可能别的运营者刚改过。",
  missing: "这台服务器没有这几项可调数值。",
  retentionIntro:
    "这台服务器保存消息和文件多久。到期的消息从这台服务器上清除，手机上的聊天记录不受影响；保留期只管本服务器上的那一份，别的服务器上的由那台服务器决定。群主在这里允许的范围内自己定聊天频道的保留期，频道里的图片、语音和文件随消息一起到期；群公告和群文件保留到删除为止。保留期只针对消息，房间的设置和每个房间的最后一条消息不清除。改长立即生效；改短会删掉更早的内容，收不回来，所以过几天才生效，这几天里可以改回来。",
  storageIntro:
    "每个账号、每个社群在这台服务器上能放多少文件，单个文件最大多少。上传前先按这几项检查，超出的被拒；改小以后已经存着的文件不受影响，只是不能再传。密钥身份的新账号在注册后的头几天按低档算，账号和成员的总量只有这里的一部分，天数和比例在“可调数值”里（governance.low_tier_days 和 governance.low_tier_percent）。经中继传送的文件不存在服务器上，这里只定单个文件的上限，经 server_info 告诉 App。",
  settingsIntro:
    "模块的全部可调数值，按子包分组。改动立即生效，只有把保存期改短要过几天才生效，因为那会删掉更早的内容。改动重启以后也保留，优先于部署时写在配置里的默认值。",
} as const;

/**
 * The page's own words for the tunables that their sub-packages describe in English; every
 * other key shows its sub-package's note. A test of the module fails for one that has
 * neither (server/synapse-modules/tests/governance/test_tunable_texts.py).
 */
export const TUNABLE_LABELS: Readonly<Record<string, string>> = {
  "retention.dm_days": "私聊消息在这台服务器上保存多少天",
  "retention.other_days":
    "既不是私聊也不是社群的房间，消息保存多少天（这台服务器的用户按规定进不了这种房间）",
  "retention.interval_s": "隔多久清除一次到期的消息，600 秒以下只用来测试",
  "retention.purge_timeout_s": "清除一个房间最多等多久，到时先去清别的，下一次再试",
  "community.max_owned":
    "每个账号最多能拥有多少个社群，已经解散的不算；密钥身份的新账号头几天按低档算",
  "community.max_joined":
    "每个账号最多能同时在多少个社群里，别的服务器上的也算；密钥身份的新账号头几天按低档算",
  "community.max_members":
    "这台服务器上的一个社群最多有多少名成员；改小以后，已经在里面的人不会被移出",
  "community.max_channels": "一个社群最多有多少个频道，群公告和群文件也算在内",
  "community.max_muted":
    "一个社群里最多能同时禁言多少人；每个频道都把整份名单写在一个事件里，大约 900 人就写不下了，而且名单每改一次，都要向每部手机重发一遍",
  "community.check_other_servers":
    "这台服务器的用户在别的服务器的社群里改设置时，先在这里检查合不合规则；平时不要关，关掉是为了模拟没有这一步的服务器，不合规则的改动仍然由社群自己的服务器改回",
  "community.full_pass_interval_s": "隔多久把每个社群从头核对一遍，和设置对不上的就改回",
  "community.retention_default_days": "新社群的聊天频道，消息默认保存多少天",
  "community.retention_min_days": "群主给聊天频道设的保留期最短多少天",
  "community.retention_max_days": "群主给聊天频道设的保留期最长多少天，设得更长的按这个算",
  "community.dissolved_days":
    "社群解散以后，它的空间再留多少天；被关闭的社群，冻结的几天过完才算解散。这几天里，当时没有联网的成员还能知道它解散了，也还能举报它；频道连同消息和文件十来分钟后就删除，不受这一项影响",
  "media.system_days": "上传前没有登记用途的文件，多少天后删掉",
  "media.account_bytes": "每个账号在这台服务器上能放的文件总量",
  "media.community_bytes": "每个社群在这台服务器上的文件空间（它在这台服务器上的成员合计）",
  "media.member_bytes": "每个成员在一个社群里能放的文件总量",
  "media.max_file_bytes": "登记过用途的文件，单个最大多少（Synapse 的 max_upload_size 不能比它小）",
  "media.system_max_file_bytes": "上传前没有登记用途的文件，单个最大多少",
  "media.system_daily_bytes": "每个账号每天能上传多少没有登记用途的文件",
  "media.claim_ttl_s": "登记过用途的文件，多久还没有发出去就作废并删掉",
  "media.expiry_interval_s": "隔多久删一次到期的和作废的文件",
};

export const UNIT_LABELS = {
  bytes: "",
  mib: " MiB",
  kib: " KiB",
  days: " 天",
  seconds: " 秒",
  minutes: " 分钟",
  ms: " 毫秒",
  percent: "%",
} as const;

/** The sub-packages' prefixes of the tunable keys. */
export const CONFIG_GROUPS: Readonly<Record<string, string>> = {
  auth: "注册和登录（auth）",
  common: "消息（common）",
  community: "社群（community）",
  governance: "治理和用量（governance）",
  media: "文件（media）",
  relay: "中继（relay）",
  retention: "保留期（retention）",
  directory: "目录（directory）",
};

export const METHOD_LABELS = {
  email: "邮箱",
  phone: "手机号",
  google: "Google",
  apple: "Apple",
  key: "密钥身份",
} as const;

export const INVITE_TEXT = {
  required: "注册要不要邀请码",
  create: "签发一个邀请码",
  maxUses: "最多能用几次（留空不限）",
  expires: "有效期到（留空不过期）",
  issue: "签发",
  issued: "新的邀请码：",
  issuedHint: "把它交给要注册的人。它注册成功时才算用掉一次。",
  badUses: "次数要是 1 到 1000000 之间的整数。",
  badExpiry: "有效期要在现在以后。",
  list: "全部邀请码",
  listHint: "按邀请码排序，撤销的、过期的和用完的也在。",
  uses: (uses: number) => `已用 ${uses} 次`,
  usesOf: (uses: number, max: number) => `已用 ${uses} 次，共 ${max} 次`,
  expiresAt: (time: string) => `有效期到 ${time}`,
  createdAt: (time: string) => `${time} 签发`,
  revoke: "撤销",
  revokeHint:
    "撤销以后不能再用它注册，已经用它注册的账号不受影响。撤销不能恢复，需要时再签发一个。",
  notFound: "没有这个邀请码，请刷新后再看。",
} as const;

export const INVITE_STATES = {
  usable: "可以用",
  revoked: "已撤销",
  expired: "已过期",
  used_up: "已用完",
} as const;

export const OVERVIEW_TEXT = {
  intro: "这台服务器现在要处理的事和注册的设置。数字是第一页的条数，多于一页时写“以上”。",
  reports: "待处理的举报",
  suspended: "暂停中的账号",
  blockedServers: "屏蔽的服务器",
  blockedCommunities: "屏蔽的社群",
  unlisted: "上架了、目录没有收录的社群",
  registration: "注册",
  count: (n: number, more: boolean) => (more ? `${n} 以上` : String(n)),
  methodsOn: (methods: string) => `开着的注册方式：${methods}`,
  noMethods: "所有注册方式都关着，现在不能注册新账号。",
  inviteRequired: "注册要邀请码。",
  inviteNotRequired: "注册不要邀请码。",
  open: "去看",
  change: "改注册的设置",
  invites: "管理邀请码",
  unavailable: "读不到",
  waiting: "改短了、还没有生效的保存期",
  waitingHint: "到了时间就会删掉更早的内容，收不回来。不是你改的，或者改错了，现在还能收回。",
  waitingLine: (label: string, now: string, next: string, from: string) =>
    `${label}：${now}改成 ${next}，${from} 起生效`,
  waitingOpen: "去看，或者收回",
} as const;

/** Who is logged in to the backend, and the end of every login (logins.tsx). */
export const LOGINS_TEXT = {
  title: "登录着后台的",
  line: (actor: string, from: string, until: string) => `${actor}：${from} 登录，${until} 到期`,
  own: "（你现在用的）",
  hint: "名字是签发登录链接时写的，所以抢先打开你的链接的人，显示的也是你的名字。只要有一个不是你们的，就结束所有人的登录。",
  end: "结束所有人的登录",
  warning:
    "所有人的后台登录马上结束，你自己的也是，因为别人拿到的可能正是它。以前签发的登录链接都作废。用户的登录不受影响。要再进来，在服务器上签发新的链接：usir-admin link --name <你的名字>。",
  confirm: "全部结束",
} as const;

/**
 * The version of the server (update-notice.tsx). The steps and the address are those of
 * the letter it sends its operator (usir_synapse/auth/texts/update_email.zh.txt).
 */
export const UPDATE_TEXT = {
  missing: "这台服务器缺安全更新。",
  missingWhy: (own: number, newest: number, date: string) =>
    `装着的是第 ${own} 版，最新的是第 ${newest} 版（${date}）。漏洞怎么回事已经公开，升级之前，别人可能用它攻击这台服务器，请今天就升级。`,
  how: "怎样升级",
  run: "登录到服务器上，运行：",
  command: "sudo usir-admin upgrade",
  runHint:
    "升级之前先做一次备份；数据和设置不变，服务中断不到一分钟。升级以后刷新这个网页，提示就没有了。",
  releases: "版本记录：每个版本改了什么",
  releasesUrl: "https://github.com/wmqfl861/usir/blob/main/server/deploy/RELEASES.md",
  title: "服务器的版本",
  installed: (release: number, date: string) => `装着的是第 ${release} 版（${date}）。`,
  insecure: "缺安全更新，见页面最上面的提示。",
  newer: (release: number, date: string) =>
    `有更新的版本：第 ${release} 版（${date}），不是安全更新，有空时升级。`,
  newest: (time: string) => `没有更新的版本，${time} 查过。`,
  unknown:
    "还没有查到最新的是哪一版。装好以后约一小时查第一次；过了很久还是这样，多半是服务器连不上 GitHub，请自己留意版本记录。",
  stale: (time: string) =>
    `${time} 以后没有再查到过，多半是服务器连不上 GitHub。这期间可能有安全更新，请自己留意版本记录。`,
  unwatched:
    "这台服务器不查有没有新版本，有安全更新时这里也不会提示，请自己留意版本记录。要它每天查，在服务器上运行：sudo usir-admin upgrade --update-check yes。",
} as const;

/** What to tell the operator about a failed call on the tunables. */
export function configNotice(error: unknown): string {
  if (error instanceof ApiError && error.errcode === "M_INVALID_PARAM") {
    return CONFIG_TEXT.refused;
  }
  return adminNotice(error);
}

export const ANNOUNCEMENT_TEXT = {
  hint: "公告显示在这台服务器的每个 App 里。服务器没法给用户发邮件或短信，停止服务、停机维护这样的事要在这里提前公告。公告是公开的，不登录也读得到；标题和内容都按纯文本显示，换行会保留。",
  publish: "发布公告",
  list: "现有的公告",
  titleLabel: "标题（可以不写，最多 200 字）",
  bodyLabel: "内容（最多 10000 字）",
  langLabel: "语言",
  publishNow: "发布",
  save: "保存",
  edit: "修改",
  takeDown: "撤下",
  takeDownHint: "撤下以后 App 不再显示这条公告；已经显示过的 App 可能还留着。",
  changeHint: "保存以后，App 会把它当作一条新公告再显示一次。",
  untitled: "（没有标题）",
  noBody: "请写公告的内容。",
  written: (n: number) => `已写 ${n} 字`,
  updatedAt: (time: string) => `更新于 ${time}`,
  usage: (n: number, kb: string) => `共 ${n} 条，约 ${kb} KB；最多 10 条，加起来最多 64 KB。`,
  full: "公告最多 10 条，加起来最多 64 KB（按 App 下载的大小算）。请先撤下或缩短别的公告。",
  gone: "这条公告已经不在了，可能被别的运营者撤下了，请刷新。",
} as const;

/** The languages the form offers; an announcement in another one keeps its tag. */
export const LANG_LABELS: Readonly<Record<string, string>> = {
  "": "不限语言",
  zh: "中文",
  en: "English",
};

/** The name of a language tag; a tag the form does not offer stands for itself. */
export function langLabel(tag: string): string {
  return Object.hasOwn(LANG_LABELS, tag) ? (LANG_LABELS[tag] as string) : tag;
}

/** What to tell the operator about a failed call on the announcements. */
export function announcementNotice(error: unknown): string {
  if (error instanceof ApiError) {
    if (error.status === 413) {
      return ANNOUNCEMENT_TEXT.full;
    }
    if (error.status === 404) {
      return ANNOUNCEMENT_TEXT.gone;
    }
  }
  return adminNotice(error);
}

export const LOG_TEXT = {
  hint: "经后台和 usir-admin 做的每一次改动，还有查看举报的证据内容，都记在这里，最新的在前面。只有这台服务器的运营者看得到，一直保留，这里不能改也不能删。",
  kind: "类别",
  when: (time: string, actor: string) => `${time} · ${actor}`,
  newValue: (value: string) => `新值：${value}`,
  invite: (group: string) => `以 ${group} 开头的邀请码`,
  directorySession: (id: string) => `目录的操作记录里的会话编号 ${id}`,
  tunable: (label: string, key: string) => `${label}（${key}）`,
  sessions: (others: string) => (others === "0" ? "没有别人登录着" : `另外 ${others} 个登录`),
} as const;

/** The kinds of the governance log to choose from: an action's name up to its dot. */
export const ACTION_KINDS: Readonly<Record<string, string>> = {
  report: "举报",
  account: "账号",
  community: "社群",
  media: "文件",
  server: "屏蔽的服务器",
  announcement: "公告",
  invite: "邀请码",
  config: "可调数值",
  directory: "目录",
  session: "后台的登录",
};

/** Every action that admin-governance.yaml names; one it does not is shown by its name. */
export const ACTION_LABELS: Readonly<Record<string, string>> = {
  "report.view_evidence": "查看举报的证据内容",
  "report.resolve": "处理完一条举报",
  "report.reopen": "重新打开一条举报",
  "account.suspend": "暂停账号",
  "account.note": "改暂停的账号的备注",
  "account.unsuspend": "恢复账号",
  "account.deactivate": "停用账号",
  "account.remove_login_guard": "关掉账号的登录保护口令",
  "community.close": "关闭社群",
  "community.reopen": "撤销关闭社群",
  "community.block": "屏蔽社群",
  "community.note": "改屏蔽或者正在关闭的社群的备注",
  "community.unblock": "解除屏蔽社群",
  "media.view": "查看文件的内容",
  "media.quarantine": "隔离文件",
  "media.unquarantine": "解除隔离文件",
  "media.delete": "删除文件",
  "server.block": "屏蔽服务器",
  "server.note": "改屏蔽的服务器的备注",
  "server.unblock": "解除屏蔽服务器",
  "announcement.publish": "发布公告",
  "announcement.update": "修改公告",
  "announcement.delete": "撤下公告",
  "directory.session": "登录后台，可以管理目录",
  "invite.create": "签发邀请码",
  "invite.revoke": "撤销邀请码",
  "config.set": "改可调数值",
  "session.end_all": "结束所有人的后台登录",
};

/** What an action was done to, in words where the bare target would say little. */
export function actionTarget({ action, target }: Action): string {
  if (action.startsWith("invite.")) {
    return LOG_TEXT.invite(target);
  }
  if (action === "directory.session") {
    return LOG_TEXT.directorySession(target);
  }
  if (action === "session.end_all") {
    return LOG_TEXT.sessions(target);
  }
  const label = action === "config.set" ? TUNABLE_LABELS[target] : undefined;
  return label === undefined ? target : LOG_TEXT.tunable(label, target);
}

/** What to tell the operator about a failed call on the invite codes. */
export function inviteNotice(error: unknown): string {
  if (error instanceof ApiError && error.status === 404) {
    return INVITE_TEXT.notFound;
  }
  return adminNotice(error);
}

/** What to tell the operator about a report that could not be looked up by its number. */
export function reportLookupNotice(error: unknown): string {
  return error instanceof ApiError && error.status === 404
    ? REPORT_TEXT.unknownId
    : adminNotice(error);
}

/** What to tell the operator about a failed call on an account. */
export function accountNotice(error: unknown): string {
  if (error instanceof ApiError) {
    switch (error.errcode) {
      case USIR_GOVERNANCE_APPEAL_PERIOD: {
        const until = error.params.appeal_until_ts;
        return typeof until === "number"
          ? ACCOUNT_TEXT.inAppeal(formatTime(until))
          : ADMIN_TEXT.conflict;
      }
      case USIR_AUTH_OWNS_COMMUNITIES: {
        const count = error.params.count;
        return ACCOUNT_TEXT.ownsCommunities(typeof count === "number" ? count : 1);
      }
      case USIR_GOVERNANCE_NOT_SUSPENDED:
        return ACCOUNT_TEXT.notSuspended;
      case USIR_GOVERNANCE_NOT_LOCAL:
        return ACCOUNT_TEXT.notLocal;
      case "M_INVALID_PARAM":
        return ACCOUNT_TEXT.invalid;
    }
    if (error.status === 404) {
      return ACCOUNT_TEXT.notFound;
    }
  }
  return adminNotice(error);
}

/** What to tell the operator when the login passphrase could not be removed. */
export function loginGuardNotice(error: unknown): string {
  return error instanceof ApiError && error.status === 404
    ? ACCOUNT_TEXT.noGuard
    : accountNotice(error);
}

/** What to tell the operator about a failed call on a community. */
export function communityNotice(error: unknown): string {
  if (error instanceof ApiError) {
    switch (error.errcode) {
      case USIR_GOVERNANCE_NOT_LOCAL:
        return COMMUNITY_TEXT.notLocal;
      case USIR_GOVERNANCE_IS_LOCAL:
        return COMMUNITY_TEXT.isLocal;
      case USIR_COMMUNITY_NOT_FOUND:
        return COMMUNITY_TEXT.notFound;
      case USIR_COMMUNITY_DISSOLVED:
        return COMMUNITY_TEXT.dissolved;
    }
  }
  return adminNotice(error);
}

/** What to tell the operator when a community that is being closed cannot be given back. */
export function closingNotice(error: unknown): string {
  return error instanceof ApiError && error.errcode === "M_NOT_FOUND"
    ? CLOSING_TEXT.notClosing
    : communityNotice(error);
}

/** What to tell the operator about a failed list of a community's files. */
export function filesNotice(error: unknown): string {
  if (error instanceof ApiError) {
    if (error.errcode === USIR_COMMUNITY_NOT_FOUND) {
      return MEDIA_TEXT.noCommunity;
    }
    if (error.errcode === "M_UNRECOGNIZED") {
      return MEDIA_TEXT.noFileList;
    }
  }
  return adminNotice(error);
}

/** What to tell the operator about a failed delisting in the directory. */
export function delistNotice(error: unknown): string {
  if (error instanceof DirectoryError && error.status === 404 && !error.noDirectory) {
    return COMMUNITY_TEXT.notListed;
  }
  return directoryNotice(error);
}

/** What to tell the operator about a failed call on a file. */
export function mediaNotice(error: unknown): string {
  if (error instanceof ApiError) {
    if (error.errcode === USIR_GOVERNANCE_NOT_LOCAL) {
      return MEDIA_TEXT.notLocal;
    }
    if (error.status === 404) {
      return MEDIA_TEXT.notFound;
    }
    if (error.status === 502) {
      return error.errcode === "M_TOO_LARGE" ? MEDIA_TEXT.tooLarge : MEDIA_TEXT.unreachable;
    }
  }
  return adminNotice(error);
}

/** What to tell the operator about a failed call on the list of blocked servers. */
export function serverNotice(error: unknown): string {
  if (error instanceof ApiError) {
    if (error.errcode === "M_INVALID_PARAM") {
      return SERVER_TEXT.own;
    }
    if (error.status === 404) {
      return SERVER_TEXT.notFound;
    }
  }
  return adminNotice(error);
}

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
  noteLabel: "备注（只有运营者看得到，最多 1000 字，不要写姓名、号码和邮箱）",
  confirm: "确定",
  cancel: "取消",
  reload: "刷新",
  resolve: "处理完",
  reopen: "重新打开",
  note: (note: string) => `备注：${note}`,
  comment: (text: string) => `举报人的说明：${text}`,
  evidence: (n: number) => `证据 ${n} 条`,
  checkedHere: "本服务器核对的",
  said: (server: string, result: string) => `${server} 说：${result}`,
  notCheckedHere: "本服务器没有核对过",
  directoryCannotCheck: "目录核对不了",
  noEvidence: "没有附证据。",
  fromReported: "被举报人发的",
  fromReporter: "举报人发的",
  /** The ID of the edited message follows. */
  editOf: "这是一次编辑，下面是改后的内容。改的是 ",
  wholeContent: "完整内容",
  tooLong: "内容太长了。",
  codepoint: "这里的字符看不见，会改变文字的方向，或者容易看错，所以写成了它的编号。",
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
  /** The community's own server states it; the directory has nothing to check it by. */
  members: (n: number) => `自报 ${n} 名成员`,
  since: (time: string) => `${time} 起`,
  submitted: (time: string) => `提交于 ${time}`,
  received: (from: string, time: string) => `${time} 收到，来自 ${from}`,
  reported: (time: string) => `${time} 举报`,
  noListing: "目录里已经没有这个社群。",
  rejectedHint: "这个社群所在的服务器在拒收名单里，从“拒收的服务器”一页放回以后才能操作。",
  serverHint:
    "拒收的服务器，目录不收它的社群，也不收它转来的举报。写 spam.example，管这台服务器的所有端口；写 *.spam.example，管它下面的所有服务器名，不管 spam.example 自己。",
  listHint:
    "整份替换：保存的是这一页上现在的样子。两位运营者同时修改时，后保存的为准，所以改之前先刷新。",
  add: "加入",
  delete: "删除",
  save: "保存",
  saved: "已保存。",
  serverPlaceholder: "spam.example 或 *.spam.example",
  keywordPlaceholder: "关键词：社群的名称、简介或标签含有它时，进入审核",
  badServer: "这不是服务器名。不带端口：写 spam.example，或者 *.spam.example。",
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

/** Why a check failed: ``failure`` of EvidenceResult, public-governance.yaml. */
export const FAILURE_LABELS: Readonly<Record<string, string>> = {
  redacted: "这条消息在举报之前已经删除",
  encrypted: "这条消息是加密的，举报里没有它的密钥",
  not_encrypted: "举报里当成加密的消息，其实没有加密",
  not_megolm: "用的是别的加密办法，核对不了",
  bad_session_id: "消息里写的会话编号不对",
  bad_signature: "消息的签名不对，不是它写的那个会话发出的",
  bad_mac: "举报里附的密钥不是这条消息的",
  bad_ciphertext: "密文不完整，解不开",
  bad_padding: "密文不完整，解不开",
  plaintext_not_json: "解开以后不是一条正常的消息",
  plaintext_not_event: "解开以后不是一条正常的消息",
  other_room: "解开以后写着的是别的房间",
  not_base64: "密文的格式不对",
  message_: "密文的格式不对",
};

/** The contract may add words: they show as they are. */
export function failureLabel(word: string): string {
  return FAILURE_LABELS[word.startsWith("message_") ? "message_" : word] ?? word;
}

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

/** A file size in bytes, KB, MB or GB (of 1024). */
export function formatSize(bytes: number): string {
  const units = ["KB", "MB", "GB", "TB"];
  if (bytes < 1024) {
    return `${bytes} B`;
  }
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value < 10 ? value.toFixed(1) : Math.round(value)} ${units[unit]}`;
}

export function formatTime(ts: number): string {
  return new Intl.DateTimeFormat("zh-CN", { dateStyle: "medium", timeStyle: "short" }).format(
    new Date(ts),
  );
}

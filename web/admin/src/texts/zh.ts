// SPDX-License-Identifier: AGPL-3.0-only
// The console's texts in Chinese. Those in English are in en.ts, under the same names: one
// that is missing there, or that takes something else, fails the type check (strings.ts).

/** For the dates. */
export const LOCALE = "zh-CN";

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
  stillSignedIn: (until: string) =>
    `没有退出成功，这个浏览器里还登录着。请检查网络，再点一次“退出登录”。不退出的话，这次登录到 ${until} 才过期。`,
  notFound: "没有这一页。",
} as const;

/** Above the sign-in page: why it shows (``Notice`` in strings.ts). */
export const NOTICES = {
  linkInvalid: "这个登录链接无效、已经用过、已经过期或者已经作废，请部署方重新签发一个。",
  sessionEnded: "登录已经过期或者已经退出，请用新的登录链接再进入。",
  rateLimited: "失败的尝试太多，请稍后再试。",
  network: "连不上服务器，请检查网络后重试。",
  loggedOut: TEXT.loggedOut,
  allEnded:
    "所有人的后台登录都已经结束，以前签发的登录链接也作废了。请用新的登录链接再进入，进来以后看看“治理日志”，有没有不是你们做的改动。",
  unknown: "出了点问题，请稍后再试。",
};

/** The pages that every server has, by their paths (routes.ts). */
export const PAGE_TITLES = {
  "": "概况",
  reports: "举报",
  accounts: "账号",
  communities: "社群",
  media: "文件",
  servers: "屏蔽的服务器",
  announcements: "公告",
  contact: "联系方式",
  invites: "邀请码",
  retention: "保留期",
  storage: "存储额度",
  settings: "可调数值",
  log: "治理日志",
} as const;

/** The directory's pages, only on the official server. */
export const DIRECTORY_TITLES = {
  directory: "目录里的社群",
  "directory/review": "待审核",
  "directory/reports": "目录的举报",
  "directory/servers": "拒收的服务器",
  "directory/keywords": "关键词",
  "directory/categories": "分类",
  "directory/log": "目录的操作记录",
} as const;

/** Texts of the calls to this server's admin API (admin-governance.yaml). */
export const ADMIN_TEXT = {
  badRequest: "服务器不接受这个请求，请检查填写的内容。",
  notKnown: "没有找到，可能已经被别的运营者处理过了，请刷新。",
  conflict: "现在不能这样做，请刷新后再看。",
  tooMany: "操作太频繁，请稍后再试。",
} as const;

/** The sections of the guide to running a server that pages link to, by their headings. */
export const GUIDE_SECTIONS = {
  blocking: "屏蔽服务器和互通",
  reports: "处理举报和封停账号",
} as const;

export const REPORT_TEXT = {
  /** A link to that section of the guide follows. */
  guide: "怎样看证据，能做什么：",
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
  dm: "举报私聊",
  communityOn: (server: string) => `社群建在 ${server}`,
  reportedUser: (user: string) => `被举报的账号：${user}`,
  /** Names and pictures follow, each with the account's ID. */
  people: "现在用的昵称和头像：",
  /** In front of a name and a picture that they have no longer. */
  backThen: "当时用的：",
  backThenHint: "“当时”是发那些消息的时候，和举报送到这台服务器的时候。",
  /** The name, the description and the picture follow, those of them that are others now. */
  communityThen: "举报送到的时候（后来改了）：",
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
  /** The reporter has an account here, and their app shows what was decided. */
  resolveHint:
    "举报人在 App 里看得到处理了没有、有没有采取措施，看不到备注。选“举报不实或滥用举报”的，举报人看到的和“没有发现问题”一样。别的服务器不会知道。备注一直留着，里面不要写举报人是谁。",
  resolveHintUntold:
    "处理结果只记在这台服务器上，举报人和别的服务器都不会知道。备注一直留着，里面不要写举报人是谁。",
  changeResolution: "改处理结果",
  onlyAbout: (subject: string) => `只列出关于 ${subject} 的举报。`,
  /** Buttons to the pages of what was reported follow. */
  goTo: "去处理：",
  goToCommunity: "这个社群",
  goToAccount: (user: string) => `账号 ${user}`,
  goToServer: (server: string) => `服务器 ${server}`,
  /** What an account has to do with the report. */
  isReported: "被举报的",
  isOwner: "群主",
  hasSent: (n: number) => `证据里有 ${n} 条是它发的`,
} as const;

/** Deleting the messages of a report (message-deletion.tsx). */
export const DELETION_TEXT = {
  open: "删除被举报的消息",
  which: "删除哪几条",
  all: "全选",
  submit: "删除",
  forGood: "删掉的收不回来，举报里留下的那一份照旧保留。",
  /** In the words of the app, conversationDeletedByOperator. */
  plain: "没有加密的消息，每部手机上都变成“服务器运营者删除了一条消息”，里面的图片和文件一起删掉。",
  encrypted:
    "端到端加密的消息，删掉的是服务器上的那一份，连同里面的图片和文件：还没有收到的手机收不到了，已经收到的手机上还留着。",
  gone: (n: number) =>
    `有 ${n} 条原来就已经不在了：发的人撤回了，群主或管理员删掉了，或者过了保留期。`,
  /** In the evidence, beside who sent the message and when. */
  deleted: "运营者已经删除",
  title: "运营者删除的消息",
  deletedAt: (time: string) => `${time} 删除`,
  edit: "改理由和备注",
  dissolved: "这个社群已经解散了，过十来分钟，频道连同里面的消息一起删除。",
  refused: "服务器没有删：里面有不能这样删的，只能删这个社群的频道里的消息。",
  brokeOff: "没有全部做完。已经删掉的列在上面，再删一次就接着做剩下的。",
} as const;

/** What an operator sees of a community or an account before they decide (subject.tsx). */
export const SUBJECT_TEXT = {
  unnamed: "（没有名称）",
  createdHere: "建在本服务器上",
  members: (all: number, here: number) =>
    all === here ? `${all} 名成员` : `${all} 名成员，其中本服务器的 ${here} 名`,
  created: (time: string) => `${time} 建立`,
  listed: "群主上架了",
  owner: (user: string) => `群主：${user}`,
  closing: "正在关闭",
  dissolved: "已经解散",
  blocked: "已经屏蔽",
  unknown: "这台服务器不认识这个社群：这里没有人加入过它，或者它已经没有了。",
  owned: "名下的社群：",
  reports: "关于它的举报：",
  actions: "对它做过的操作：",
  count: (n: number, more: boolean) => (more ? `${n} 条以上` : `${n} 条`),
  none: "没有",
  onlyThis: "只有这一条",
  unavailable: "读不到",
  look: "去看",
  ownerAccount: "群主的账号",
  files: "它在这台服务器上的文件",
} as const;

/** How to get into a community, in the words of the app. */
export const JOIN_MODES = {
  open: "自由加入",
  approval: "申请后审核",
  invite: "仅限邀请",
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
  /** The name follows. */
  name: "昵称（在社群里可以另用别的）：",
  created: (time: string) => `${time} 注册`,
  suspendedAt: (time: string) => `${time} 起暂停`,
  appealUntil: (time: string) => `申诉期到 ${time}`,
  deactivatedAt: (time: string) => `${time} 停用`,
  tierUpgrade: (time: string) => `${time} 升到普通额度`,
  suspend: "暂停",
  unsuspend: "恢复",
  editNote: "改理由和备注",
  deactivate: "停用",
  suspendHints: [
    "暂停以后，这个账号还能登录、阅读、退出房间和删除自己的消息，不能再发言、加入、邀请、发起私聊和上传文件。申诉期从现在开始算，到期以前只能保持暂停或者恢复，不能停用。",
    "暂停以后，它的 App 不再发私聊。改过的 App 却可以在已有的私聊里接着发：那些消息在两部手机之间直接传，不经过服务器。有人正受它骚扰的，请那个人在 App 里拉黑它，马上就收不到了；停用以后，它自己也发不出去。",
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
  details: "名下的社群和以前的处理",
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

/** What the owner of an account or of a community, or whoever wrote a message, is told about
 * why (told.tsx). */
export const TOLD_TEXT = {
  noReason: "不写",
  /** Buttons with the two languages follow (letters.ts). */
  ready: "现成的开头：",
  fillIn: "括号里的还没有换成你要写的。换掉或者删掉，才能提交。",
  /** Instead of those, when the reason is harm to minors. */
  onlyReason: "这一类只选理由就够了：不要写是哪几条，也不要说你报告了谁。",
  account: {
    reason: "告诉账号的主人：违反了哪一条",
    message: "写给账号主人的话（App 里看得到，最多 1000 字）",
    hint: "账号的主人在 App 里看得到被暂停了、申诉期到什么时候，还有上面这两项。写明因为什么内容。想申诉的话怎样找到你，App 照“联系方式”页写在下面；那里没有留的，在这里写上。不要写是谁举报的，也不要写让人猜得出是谁的话。",
    why: (rule: string) => `告诉账号主人的理由：${rule}`,
    words: (words: string) => `写给账号主人的话：${words}`,
    nothing: "没有告诉账号的主人为什么暂停。",
  },
  community: {
    reason: "告诉群主：违反了哪一条",
    message: "写给群主的话（App 里看得到，最多 1000 字）",
    hint: "社群里每个人都看得到它正在关闭、哪天解散，上面这两项只有群主在 App 里看得到。写明因为什么内容。想申诉的话怎样找到你，App 照“联系方式”页写在下面；那里没有留的，在这里写上。不要写是谁举报的，也不要写让人猜得出是谁的话。",
    why: (rule: string) => `告诉群主的理由：${rule}`,
    words: (words: string) => `写给群主的话：${words}`,
    nothing: "没有告诉群主为什么关闭。",
  },
  message: {
    reason: "告诉发消息的人：违反了哪一条",
    message: "写给发消息的人的话（App 里看得到，最多 1000 字）",
    hint: "消息被服务器的运营者删掉了，频道里每个人都看得到。上面这两项只有发消息的人在 App 里看得到，账号要在这台服务器上；别的服务器上的账号看不到。写明因为什么内容。想申诉的话怎样找到你，App 照“联系方式”页写在下面；那里没有留的，在这里写上。不要写是谁举报的，也不要写让人猜得出是谁的话。",
    why: (rule: string) => `告诉发消息的人的理由：${rule}`,
    words: (words: string) => `写给发消息的人的话：${words}`,
    nothing: "没有告诉发消息的人为什么删除。",
  },
  listing: {
    reason: "告诉群主：违反了哪一条",
    message: "写给群主的话（App 里看得到，最多 1000 字）",
    hint: "群主在 App 里看得到社群被目录的运营者下架了，还有上面这两项，最晚一天以后。社群所在服务器的运营者也看得到，别人都看不到。写明因为什么内容，想申诉的话怎样找到你。不要写是谁举报的，也不要写让人猜得出是谁的话。",
    why: (rule: string) => `告诉群主的理由：${rule}`,
    words: (words: string) => `写给群主的话：${words}`,
    nothing: "没有告诉群主为什么下架。",
  },
} as const;

/**
 * A few words to begin with for whomever an operator tells why (letters.ts). The app shows the
 * reason, the day and how to appeal by itself, so what is left to say is what it is about and
 * what can be done: that is in brackets, for the operator to fill in.
 */
export const LETTERS = {
  account:
    "账号被暂停，是因为你发的内容：【是什么内容，大约什么时候发的；在私聊里的，不要写是和谁】。【怎样会恢复；或者写：再有一次，账号会被停用。】",
  community:
    "社群要关闭，是因为里面的内容：【是什么内容，在哪个频道，大约什么时候发的】。【改好了可以撤销的，写明要改什么；不会撤销的，提醒成员早点导出聊天记录。】",
  message: "这条消息被删掉，是因为【里面哪一点违反了规则】。【改了可以再发的，写明要改什么。】",
  listing:
    "社群从目录下架，是因为【名称、简介、头像或者频道里的什么内容】。【改好了可以再上架的，写明要改什么，改好以后怎样告诉我们。】",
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
  editNote: "改理由和备注",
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
  /** What the operators of the directory told the owner of one that they took off. */
  removedAt: (time: string) => `目录的运营者 ${time} 下架的。`,
  why: (rule: string) => `他们告诉群主的理由：${rule}`,
  words: (words: string) => `他们写给群主的话：${words}`,
  noWords: "他们没有说为什么。",
} as const;

/** What the directory said last about a listed community: DirectoryListingState of
 * client-governance.yaml. */
export const LISTING_STATES = {
  waiting: "正在告诉目录",
  no_answer: "目录没有回答",
  taken: "目录收下了",
  unreachable: "目录取不到资料",
  refused: "目录没有收",
} as const;

/** What the operator can do about them. */
export const LISTING_HINTS = {
  no_answer: "这台服务器连不上目录，或者目录出了错。服务器会自己再试。",
  taken: "新上架或者刚改过的，可能要等目录的运营者看过，才搜得到。",
  unreachable:
    "目录要从这台服务器取社群的资料，取不到。请用别的网络（例如手机的流量）打开这台服务器的 /_usir/public/v1/version：没有内容，就是从外面连不上。改好以后不用做别的，服务器会自己再试。",
} as const;

/** Why the directory refused one, Rejected of directory.yaml: those that somebody can do
 * something about. */
export const REFUSALS = {
  removed: "目录的运营者下架了它，只有他们能恢复。",
  server_rejected: "目录不收这台服务器上的社群。",
  not_usir_server:
    "目录认不出这是 U社 的服务器：从外面打开 /_usir/public/v1/version，应该有内容，里面写着 listing。",
  card_invalid: "社群的资料不合目录的要求，例如没有名称，或者标签里有重复的、空的。要群主来改。",
  invite_only: "仅限邀请的社群不能上架。",
} as const;

export const REFUSAL_TEXT = {
  noReason: "目录没有说原因。",
  other: (reason: string) => `目录给的原因：${reason}`,
} as const;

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
  /** Of an account or a community (people.tsx). */
  showPicture: "查看头像",
  pictureHint: "每次查看都记进治理日志。",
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
  hint: "屏蔽立刻生效：入口代理拒绝它的联邦请求；它的用户被移出建在本服务器上的社群，他们在别处发的消息不显示；本服务器的用户退出建在它上面的社群和与它的用户的私聊，不能再加入，也不能邀请它的用户，它发来的邀请被拒。有些情形拦不住：",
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
 * The page's own words for the tunables that their sub-packages describe in another
 * language; every other key shows its sub-package's note. A test of the module fails for one
 * that has neither (server/synapse-modules/tests/governance/test_tunable_texts.py).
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

/** After a single one, where that is another word. */
export const ONE_UNIT = UNIT_LABELS;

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
  minors: "举报伤害未成年人的，先看",
  directoryReview: "目录里等审核的社群",
  directoryReports: "目录里待处理的举报",
  directoryMinors: "目录里举报伤害未成年人的，先看",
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

/**
 * The disk, the backups and the certificates (condition.tsx). What to do about them is also
 * in the letter to the operator (usir_synapse/governance/texts/condition_email.zh.txt).
 */
export const CONDITION_TEXT = {
  needs: "这台服务器有事要你处理",
  /** About something that somebody else runs, at `place`. */
  cutOff: (place: string) =>
    `多半是服务器所在的网络连不上那边，或者防火墙没有放行往外的 TCP 443；也可能是那边出了故障，那就只能等它修好。在自己的电脑上用浏览器打开 ${place} 就分得出来：那里也连不上的，是那边的故障；看得到 M_UNRECOGNIZED 或者 404 的，算连得上。`,
  behind: "这台服务器上没有要改的，要等那边的运营者修好。",
  again: "服务器最多隔一小时再试一次，好了，这个提示就没有了。",
  title: "磁盘、备份和证书",
  hint: "磁盘快满了、几天没有做成备份或者没有存到云存储、证书该续的时候没有续上，都会写在这一页的最上面；安装时留了邮箱、设了邮件服务器的，也会收到邮件。",
  how: "怎样处理",
  clocks: "服务器的时间和这台电脑的对不上",
  clocksSay: (server: string, here: string) => `服务器上是 ${server}，这台电脑上是 ${here}。`,
  clocksWhy:
    "先看看这台电脑的日期、时间和时区。电脑没有错，就是服务器的时间不准：消息上写的时间会不对，用 Google、Apple 账号可能登录不了，到期的内容也会早删或者晚删。",
  clockRun: "在服务器上运行下面这条，让它自己校准时间：",
  clockCommand: "sudo timedatectl set-ntp true",
  clockHint:
    "它说 NTP not supported 的话，先运行 sudo apt install systemd-timesyncd。过一两分钟再打开这一页，两边对得上了，这个提示就没有了。",
  disk: (free: string, total: string) => `磁盘还剩 ${free}，一共 ${total}。`,
  diskFull: "磁盘马上就满。",
  diskFullWhy: "满了以后数据库会停下来，谁也用不了这台服务器，请今天就处理。",
  diskLow: "磁盘快满了。",
  diskLowWhy: "满了以后数据库会停下来，谁也用不了这台服务器，请在那以前处理。",
  diskRun: "在服务器上运行下面这条，看看是什么占了地方：",
  diskCommand: "sudo du -xh --max-depth=2 /opt/usir | sort -h | tail",
  diskHint:
    "backups 里是备份，复制到别的机器上以后，旧的可以删掉。data/synapse 里是用户上传的文件，data/postgres 里是消息：这两样多的，请把服务器的磁盘加大，也可以在“存储额度”页把额度改小，在“保留期”页把保存期改短。",
  certificate: (name: string, time: string) => `${name} 的证书 ${time} 到期，到期以前会自己续。`,
  notRenewed: (name: string, time: string) => `${name} 的证书 ${time} 到期，该续的时候没有续上。`,
  certificateLate: "证书没有续上。",
  certificateWhy:
    "下面的证书早就该续了，入口代理到现在还没有续上。到期以后，App 和别的服务器都连不上那个域名：",
  expires: (name: string, time: string) => `${name}：${time} 到期`,
  certificateRun:
    "多半是域名的 A 记录改了，或者防火墙没有放行 TCP 80 和 443。在服务器上运行自检，它会说出这次为什么不成，改好以后怎样马上再试一次：",
  certificateCommand: "sudo /opt/usir/bin/selfcheck",
  backup: (time: string) => `最近一次备份是 ${time} 做的。`,
  backupNever: "还没有做过备份。",
  backupUnwatched: "可调数值 governance.backup_days 是 0，所以没有做成时不提醒。",
  backupLate: "好几天没有做成备份了。",
  backupWhy: "服务器坏了、数据被误删了，要靠备份才找得回来。",
  backupRun: "在服务器上运行下面这条做一次，做不成时它会说出原因：",
  backupCommand: "sudo /opt/usir/bin/backup --keep 7",
  backupDaily: "要每天自动做，运行下面这条，写明几点，按服务器的时区：",
  backupDailyCommand: "sudo usir-admin upgrade --backup-daily 03:30",
  backupHint:
    "做好的备份在这台服务器的 /opt/usir/backups 里，服务器坏了就和它一起没了：还要复制到别的机器上，或者让服务器每次再存一份到云存储（做法在 U社 官网的“自建 U社 服务器”里，见“存到云存储”）。用别的办法备份的，比如云服务商的快照，在“可调数值”页把 governance.backup_days 改成 0，就不再提醒。",
  copy: (time: string) => `存在云存储那边的，最新的是 ${time} 做的。`,
  copyNever: "云存储那边还没有存过。",
  copyLate: "备份好几天没有存到云存储。",
  copyWhy: "备份照常在做，可是只在这台服务器上：它要是坏了，只有存在那边的找得回来。",
  copyRun: "在服务器上运行下面这条，它会说出为什么存不过去：",
  copyCommand: "sudo /opt/usir/bin/backup --copy-check",
  copyChange: "多半是密钥过期了，或者云存储欠费了。换密钥的话，把新的写进一个文件，再运行：",
  copyChangeCommand:
    "sudo usir-admin upgrade --backup-copy-key-id <密钥的 ID> --backup-copy-secret-file <文件>",
  copyAgain: "改好以后，下一次备份时会把这几天的一起存过去。不想等，就马上备份一次：",
  copyAgainCommand: "sudo /opt/usir/bin/backup",
} as const;

/**
 * The codes by email and SMS (condition.tsx). What to do when none go out by SMS is also in the
 * letter to the operator (condition_email.zh.txt). That no email goes out is only here.
 */
export const CODES_TEXT = {
  title: "验证码",
  hint: "连着三次发不出去，会写在这一页的最上面。短信发不出去还会给安装时留的邮箱发一封邮件。服务器重启以后从头记起。",
  mail: (how: string) => `邮件：${how}`,
  sms: (how: string) => `短信：${how}`,
  mailWorks: (time: string) =>
    `服务器每小时试一次，最近一次是 ${time}，邮件服务器连得上，也登录得上。`,
  mailUntried: "服务器启动以后还没有试过，一小时以内会试一次。",
  smsWorks: (time: string) => `最近一条是 ${time} 发出去的。`,
  smsUntried: "服务器启动以后还没有发过。",
  smsDay: (used: number, budget: number) =>
    `今天（UTC）已经用掉 ${used} 条，每天最多 ${budget} 条。`,
  smsOff: "可调数值 auth.sms_daily_budget 是 0，所以一条也不发。",
  failure: (since: string, count: number) =>
    count === 1 ? `${since} 有一次没有成。` : `从 ${since} 起，连着 ${count} 次都没有成。`,
  refused: (count: number) =>
    `最近的 ${count} 个收件人都被拒收，多半是地址写错了。要是别的人也说收不到，请查一查发件的设置。`,
  mailSteps: {
    connect: (detail: string) => `连不上邮件服务器（${detail}）。`,
    login: (detail: string) =>
      `邮件服务器不让这台服务器登录（${detail}），多半是密码不对，或者授权码过期了。`,
    sender: (detail: string) => `邮件服务器不让它用这个发件人的名义发（${detail}）。`,
    message: (detail: string) => `邮件服务器没有收下（${detail}）。`,
  },
  smsSteps: {
    connect: (detail: string) => `连不上短信网关（${detail}）。`,
    message: (detail: string) => `短信网关没有收下，回答的是 ${detail}。`,
  },
  mailFailing: "验证码的邮件发不出去。",
  mailFailingWhy:
    "用邮箱的人现在登录不了，也注册不了。有别的事要你处理时，服务器也没法写信告诉你。",
  mailRun: "用安装脚本装的，在服务器上运行自检，它马上再试一次，说出是哪一步不成：",
  mailCommand: "sudo /opt/usir/bin/selfcheck",
  mailChange: "换了密码或者授权码的，把新的写进一个文件，再运行：",
  mailChangeCommand: "sudo usir-admin upgrade --smtp-password-file <文件>",
  mailTry: "改好以后，寄一封信到你自己的邮箱试试：",
  mailTryCommand: "usir-admin test-email <邮箱>",
  smsFailing: "短信验证码发不出去。",
  smsFailingWhy: "用手机号的人现在登录不了，也注册不了。",
  smsRun:
    "先看短信服务商那里的余额用完了没有，再看网关的地址和令牌对不对。要换的话，把令牌写进一个文件，在服务器上运行：",
  smsCommand: "sudo usir-admin upgrade --sms-url <网址> --sms-token-file <文件>",
  smsHint: "改好以后，自己用手机号登录一次试试。发得出去了，这个提示就没有了。",
  smsSpent: "短信验证码的条数用完了。",
  smsSpentWhy: (budget: number) =>
    `每天最多发 ${budget} 条。用手机号的人登录不了，也注册不了，到 0:00（UTC）才重新算起。`,
  smsSpentHow:
    "平时没有这么多人登录的，多半是有人在刷短信，每一条都要你付钱：在“可调数值”页把 auth.pow_difficulty_phone 加 2，要一条短信就得先多算 4 倍的题，刷的人就慢下来。真的是来的人多，就把 auth.sms_daily_budget 改大。",
} as const;

/** Whether the server gets the keys with which it checks who logs in with Google or Apple
 * (condition.tsx). What to do is also in the letter to the operator
 * (usir_synapse/governance/texts/condition_email.zh.txt). */
export const OIDC_TEXT = {
  title: "Google 和 Apple 登录",
  hint: "有人用这样的账号登录时，服务器要用那边公布的公钥核对，每小时取一次。连着三次取不到，会写在这一页的最上面，还会给安装时留的邮箱发一封邮件。服务器重启以后从头记起。",
  line: (provider: string, how: string) => `${provider}：${how}`,
  works: (time: string) => `最近一次是 ${time} 取到的公钥。`,
  untried: "服务器启动以后还没有取过公钥，一小时以内会取一次。",
  steps: {
    connect: (host: string, detail: string) => `连不上 ${host}（${detail}）。`,
    message: (host: string, detail: string) => `${host} 回答的不是公钥（${detail}）。`,
  },
  until: (provider: string, time: string) =>
    `以前取到的最晚用到 ${time}，那以后，用 ${provider} 账号的人登录不了，也注册不了。`,
  none: (provider: string) => `用 ${provider} 账号的人现在登录不了，也注册不了。`,
  failing: "取不到 Google 或者 Apple 登录要用的公钥。",
  failingWhy: "有人用这样的账号登录时，服务器要用那边公布的公钥核对。",
  run: "先等一等：可能是那边一时出了故障，服务器每小时再取一次，取得到了，这个提示就没有了。一直取不到的，多半是服务器所在的网络连不上那边，或者防火墙挡住了。改好以后运行自检，它马上再连一次：",
  command: "sudo /opt/usir/bin/selfcheck",
  off: "那边一直连不上的，就关掉这种登录，免得有人在那里白试。已经用它注册的人，登录着的手机照常用；换手机、注销账号要等再开放了才行。Google 的是这样，Apple 的用 --apple-client-ids：",
  offCommand: 'sudo usir-admin upgrade --google-client-ids ""',
} as const;

/** Whether the phones hear of new messages (condition.tsx). What to do is also in the letter to
 * the operator (usir_synapse/governance/texts/condition_email.zh.txt). The names of the app are
 * those of app/lib/features/me/l10n/me_zh.arb. */
export const PUSH_TEXT = {
  title: "手机上的提醒",
  hint: (gateway: string, ours: boolean) =>
    `有新消息时，服务器请推送网关 ${gateway} 叫醒手机，网关再交给 Apple、Google 或者别的推送服务。满${ours ? "一小时" : "一天"}一条也送不出去，会写在这一页的最上面，还会给安装时留的邮箱发一封邮件。`,
  kinds: {
    ios: "iPhone",
    android: "用 Google 推送的安卓手机",
    unifiedpush: "用 UnifiedPush 的安卓手机",
  } as Readonly<Record<string, string>>,
  line: (phones: string, people: number, how: string) => `${phones}（${people} 个人）：${how}`,
  works: (time: string) => `最近一次送出去是 ${time}。`,
  untried: "还没有送过。",
  waiting: (time: string, people: number) =>
    `从 ${time} 起一条也没有送出去，有 ${people} 个人在等。`,
  answers: {
    silent: (detail: string) => `这台服务器连不上推送网关（${detail}）。`,
    not_gateway: (detail: string) => `那里回答的不是推送网关（${detail}）。`,
    broken: (detail: string) => `推送网关自己出了故障（${detail}）。`,
    unknown_app: () => "推送网关不认得这个 App。",
    taken: () => "推送网关连得上，是它没有把提醒交出去。",
  },
  failing: "手机上的提醒送不出去。",
  failingWhy: (gateway: string) =>
    `有新消息时，服务器请推送网关 ${gateway} 叫醒手机，网关再交给 Apple、Google 或者别的推送服务。下面这些手机现在叫不醒，用的人要打开 App 才看得到新消息。`,
  ours: "推送网关就在这台服务器上。先运行自检，它说得出连不连得上；再看推送网关的日志，里面写着 Apple、Google 怎样回答：",
  command: "sudo /opt/usir/bin/selfcheck",
  logCommand: "sudo docker compose -f /opt/usir/compose.yaml logs --tail 50 push",
  tell: "可以在“公告”页发一条公告告诉大家：修好以前，要自己打开 App 才看得到新消息；安卓手机上，也可以打开“我的”里的“通知”，选“App 自己保持连接”。",
} as const;

/** Whether what is written here arrives at other servers, and whether the relay and the
 * community directory answer (connections.tsx). What to do is also in the letter to the operator
 * (usir_synapse/governance/texts/condition_email.zh.txt), with the names of its button and of
 * the page about blocked servers. The names of the app are those of
 * app/lib/features/messages/l10n/messages_zh.arb. */
export const CONNECTIONS_TEXT = {
  title: "连接",
  hint: "发给别的服务器的，满一天一条也没有送到；中继满一小时不答话；社群目录满一天不答话，在这台服务器上的满一小时：都会写在这一页的最上面，还会给安装时留的邮箱发一封邮件。别处收得到，只有一两台连不上的，多半是它们自己停了，等它们回来，等着的会自己送过去。",
  servers: (how: string) => `别的服务器：${how}`,
  noneWaiting: "没有连不上的。",
  waiting: (count: number) => `有 ${count} 台连不上，发给它们的在这里等着。`,
  arrived: (time: string) => `最近送到的一条是 ${time} 写的。`,
  nothingArrived: "还没有送到过一条。",
  which: "是哪几台",
  server: (name: string, since: string, next: string) =>
    `${name}：从 ${since} 起没有送到过，下一次试是 ${next}。`,
  more: (count: number) => `还有 ${count} 台。`,
  retry: "马上再连",
  trying: (count: number) =>
    count === 0
      ? "它们都已经在连了。连上了的，过几秒就不再列在这里。"
      : `正在再连 ${count} 台。连上了的，过几秒就不再列在这里。`,
  relay: (how: string) => `中继：${how}`,
  relayUntried: "服务器启动以后还没有问过它。",
  relaySteps: {
    connect: (detail: string) => `它不答话（${detail}）。`,
    reports: (detail: string) =>
      `它照常在用，可是转发了多少流量没有报上来（${detail}），每个账号每天的上限不起作用。`,
  },
  directory: (host: string, how: string) => `社群目录 ${host}：${how}`,
  directoryUntried: "服务器启动以后还没有问过它。",
  directorySteps: {
    connect: (detail: string) => `连不上那里（${detail}）。`,
    message: (detail: string) => `那里回答的不是目录的内容（${detail}）。`,
  },
  answered: (time: string) => `最近一次答话是 ${time}。`,
  command: "sudo /opt/usir/bin/selfcheck",
  serversFailing: "发给别的服务器的，一条也没有送到。",
  serversFailingWhy:
    "那边的人看不到这里写的，这里的人也加入不了那边的社群。在这台服务器自己的人之间，一切照常。",
  serversRun:
    "多半是服务器所在的网络出不去，或者防火墙没有放行往外的 TCP 443 和 8448，也可能是解析不了域名。只有一两台连不上的，也可能是它们自己停了。在服务器上运行自检就分得出来，它会连几个外面的地方试试：",
  serversHint:
    "那几个地方都连得上的，就在自己的电脑上用浏览器打开名单里一台的域名：那里也连不上的，是那台服务器自己停了，等它回来，等着的会自己送过去。不会再回来的，在“屏蔽的服务器”页屏蔽它，就不再算。",
  serversAgain:
    "改好以后，一小时内服务器会把它们全部再连一次，等着的消息自己送过去。不想等，就现在再连：",
  relayFailing: "中继不答话。",
  relayWhy:
    "两台手机之间连不上，或者有人打开了“隐藏 IP”时，私聊要经过它。现在这样的私聊只能经过服务器；打开了“绝不使用服务器”的，消息留在手机上等。",
  relayUncounted: "中继转发了多少流量没有报上来。",
  relayUncountedWhy: "有人用得再多也拦不住，流量费由你付。",
  relayRun: "在服务器上运行自检，它会看中继通不通、流量算不算得到：",
  relayRestart:
    "有一样不成的，就把中继和它的统计重新启动一次。正在经过中继的私聊会断开，手机自己会重新连：",
  relayCommand: "sudo docker compose -f /opt/usir/compose.yaml restart turn-stats turn",
  directoryFailing: "连不上社群目录。",
  directoryWhy:
    "现在 App 里搜不到公开的社群；这台服务器上架的社群改了资料，目录里还是旧的。用链接、二维码和邀请加入的不受影响。",
  directoryOurs:
    "目录就在这台服务器上。先运行自检，它说得出连不连得上；再看目录和它的数据库的日志：",
  directoryLogCommand:
    "sudo docker compose -f /opt/usir/compose.yaml logs --tail 50 directory directory-db",
  directoryOff:
    "不想用目录了，就在服务器上运行下面这条，它不再去连那里，App 里也就一直搜不到公开的社群：",
  directoryOffCommand: 'sudo usir-admin upgrade --directory-url ""',
} as const;

/** Who is logged in to the backend, and the end of every login (logins.tsx). */
export const LOGINS_TEXT = {
  title: "登录着后台的",
  line: (actor: string, from: string, until: string) => `${actor}：${from} 登录，${until} 到期`,
  own: "（你现在用的）",
  hint: "名字是签发登录链接时写的，所以抢先打开你的链接的人，显示的也是你的名字。已经退出或者到期的，在“治理日志”里看。只要有一个不是你们的，就结束所有人的登录。",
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

/** How users reach the operator (contact-page.tsx), on its page and on the overview. */
export const CONTACT_TEXT = {
  title: "联系方式",
  hint: "账号被暂停、社群正在关闭、消息被删掉、忘了登录保护口令的人，App 都请他们来找这台服务器的运营者。在这里留下邮箱或者网页，App 就在那里写出来，“我的”里的“服务器信息”页上也有。别的服务器的运营者也查得到。",
  isPublic:
    "它是公开的，不登录也读得到，因为来找你的人可能正好登录不了。所以不要用自己平常的邮箱。App 写明这是运营者留的，能复制，点不开。",
  email: "邮箱",
  page: "网页（你的网站上的一页，或者一个群的链接）",
  save: "保存",
  saved: "已经保存，App 几分钟以后就看得到。",
  removed: "已经去掉。App 请人来找你的时候，说不出怎样找。",
  problems: {
    email: "这不是一个邮箱。要像 name@example.org 这样，只能写一个。",
    page: "这不是一个网址，或者不是用 https:// 开头的。",
  },
  none: "没有留。App 请人来找你的时候，说不出怎样找。",
  atEmail: (email: string) => `邮箱：${email}`,
  atPage: (page: string) => `网页：${page}`,
  write: "去写",
  change: "去改",
} as const;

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

export const LOG_TEXT = {
  hint: "经后台和 usir-admin 做的每一次改动，查看举报的证据内容，还有每次登录和退出后台，都记在这里，最新的在前面。usir-admin 的命令也会登录，名字默认是 cli。只有这台服务器的运营者看得到，一直保留，这里不能改也不能删。",
  kind: "类别",
  when: (time: string, actor: string) => `${time} · ${actor}`,
  newValue: (value: string) => `新值：${value}`,
  invite: (group: string) => `以 ${group} 开头的邀请码`,
  directorySession: (id: string) => `目录的操作记录里的会话编号 ${id}`,
  /** The same number for a login and for its logout. */
  login: (id: string) => `登录编号 ${id}`,
  tunable: (label: string, key: string) => `${label}（${key}）`,
  sessions: (others: string) => (others === "0" ? "没有别人登录着" : `另外 ${others} 个登录`),
  onlyTarget: (target: string) => `只列出对 ${target} 做过的操作。`,
} as const;

/** The kinds of the governance log to choose from: an action's name up to its dot. */
export const ACTION_KINDS: Readonly<Record<string, string>> = {
  report: "举报",
  account: "账号",
  community: "社群",
  media: "文件",
  server: "屏蔽的服务器",
  announcement: "公告",
  contact: "联系方式",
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
  "report.delete_messages": "删除举报里的消息",
  "report.note_deletion": "改删除消息的备注",
  "report.tell_sender": "告诉发消息的人为什么删除",
  "account.suspend": "暂停账号",
  "account.note": "改暂停的账号的备注",
  "account.tell": "告诉账号的主人为什么暂停",
  "account.unsuspend": "恢复账号",
  "account.deactivate": "停用账号",
  "account.remove_login_guard": "关掉账号的登录保护口令",
  "community.close": "关闭社群",
  "community.tell": "告诉群主为什么关闭社群",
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
  "contact.set": "改联系方式",
  "directory.session": "取得目录的管理凭据",
  "invite.create": "签发邀请码",
  "invite.revoke": "撤销邀请码",
  "config.set": "改可调数值",
  "session.start": "登录后台",
  "session.end": "退出后台",
  "session.end_all": "结束所有人的后台登录",
};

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
  pending: "还没取走，7 天以内会一直再通知它",
  picked_up: "已取走",
  refused: "没有交：对方不收，或者这台服务器不再和它往来",
  expired: "7 天里没有取走，不再通知了",
} as const;

/** Texts that several pages use. */
export const COMMON_TEXT = {
  /** Between the things of a list, between two sentences, and around what goes with a text. */
  listGap: "、",
  sentenceGap: "",
  because: (text: string) => `：${text}`,
  aside: (text: string) => `（${text}）`,
  /** Around the name that an account chose, next to its ID. */
  called: ["（昵称：", "）"],
  guide: (section: string) => `自建服务器说明里的“${section}”`,
  loading: "正在读取……",
  /** In place of a page that could not be drawn, above what the browser calls the error. */
  broken: "这一页出了错，显示不出来。别的页面照常能用。",
  drawAgain: "再打开一次",
  /** In place of a time without a date: what other servers and Apps send may say any number. */
  noDate: "（写错了的时间）",
  empty: "没有。",
  more: "再读一页",
  all: "全部",
  showAll: "看全部",
  state: "状态",
  reason: "理由",
  open: "待处理",
  resolved: "已处理",
  noteLabel: "备注（只有运营者看得到，最多 1000 字，不要写姓名、号码和邮箱）",
  confirm: "确定",
  cancel: "取消",
  reload: "刷新",
  resolve: "处理完",
  reopen: "重新打开",
  note: (note: string) => `备注：${note}`,
  /** What the reporter wrote follows. */
  comment: "举报人的说明：",
  evidence: (n: number) => `证据 ${n} 条`,
  checkedHere: "本服务器核对的",
  said: (server: string, result: string) => `${server} 说：${result}`,
  notCheckedHere: "本服务器没有核对过",
  directoryCannotCheck: "目录核对不了",
  noEvidence: "没有附证据。",
  fromReported: "被举报的人发的",
  fromReporter: "举报人自己发的",
  directHint: "原来是图片、语音或者文件的，举报里只有它的文件名。",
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
  /** Of one that is off already. */
  editRemoval: "改理由和备注",
  heard: (time: string) => `社群的服务器 ${time} 取到了这些，群主看得到了。`,
  notHeard:
    "社群的服务器还没有来取，最晚一天。版本太旧的服务器不会来取，那里的群主只看得到社群被下架了。",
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
  keywordHint:
    "一个词写一种样子就够了：大小写、全角半角、中间夹着的空格和标点都不影响，繁体和简体也算一样。新加的词，已经上架的社群也照着查一遍。",
  add: "加入",
  delete: "删除",
  save: "保存",
  saved: "已保存。",
  serverPlaceholder: "spam.example 或 *.spam.example，一次写几个的话每行一个",
  keywordPlaceholder: "关键词：社群的名称、简介或标签含有它时，进入审核。一次写几个的话每行一个",
  badServer: "这不是服务器名。不带端口：写 spam.example，或者 *.spam.example。",
  badKeyword: "关键词不能是空的，最长 255 个字。",
  badLine: "有一行不对，所以一个也没有加入：",
  duplicate: "已经在名单里了。",
  categoriesVersion: (v: number) => `当前版本 ${v}`,
  categoryKey: "键（小写字母开头，只有小写字母、数字和下划线，最长 32 个字；用过的不要改）",
  categoryZh: "中文名",
  categoryEn: "英文名",
  badCategory: "每个分类要有不重复的键，中文名和英文名都不能是空的，最长 64 个字。",
  categoriesHint:
    "删除一个分类不会让用着它的社群下架。键一旦用过就不要改，App 和服务器按键记住分类。",
  categoriesReload: "刷新以后，这里就是现在的分类，你刚才改的要再改一遍。",
  findLabel: "名称、服务器名或空间 ID",
  find: "查找",
  onlyFound: (text: string) => `只列出名称里有“${text}”的，还有服务器名或空间 ID 就是它的。`,
  noMatch: "目录里没有这样的社群。",
  history: "对它做过的操作",
  communityHistory: "对这个社群做过的操作",
  reportHistory: "对这条举报做过的操作",
  refuse: (server: string) => `拒收服务器 ${server}`,
  onlyReport: (id: string) => `只显示举报 ${id}。`,
  reportGone: "目录里没有这条举报了。处理完的过一段时间就删掉。",
  noDirectory: "这台服务器的后台不管理目录，只有官方服务器的后台有这几页。",
  unreachable:
    "连不上目录：可能是网络不通、模块配置里目录的地址（directory_console_url）不对，或者目录配置 [admin] 一节的 origins 里没有这个后台的地址。",
  refused:
    "目录不接受这台服务器签的断言：请检查模块的断言密钥和目录配置里的 [admin] 一节是否对得上。",
  notKnown: "目录里没有这个社群或这条举报，可能已经被别的运营者处理过了，请刷新。",
  badRequest: "目录不接受这个请求，请检查填写的内容。",
  changed: "刚刚有了别的改动，所以什么也没有做。看过现在的样子，再决定。",
  failed: "目录出了点问题，请稍后再试。",
} as const;

/** What operators did in the directory (directory-log.tsx). */
export const DIRECTORY_LOG_TEXT = {
  hint: "运营者对目录做的每一次改动都记在这里，最新的在前面，一直保留，这里不能改也不能删。目录只知道是哪一次登录做的；是谁登录的，由这一页去查这台服务器的治理日志。",
  asking: "正在查是谁……",
  failed: "没有查到是谁，请刷新",
  /** For a session that this server's governance log does not have. */
  unknown: (session: string) => `不知道是谁：治理日志里没有编号 ${session} 的登录`,
  sameSession: "这次登录做的全部",
  onlySession: (session: string) => `只列出编号 ${session} 的那次登录做的。`,
  report: (id: string) => `目录的举报 ${id}`,
  keywords: (count: string) => `改完以后的个数：${count}`,
  categories: (version: string) => `改完以后是第 ${version} 版`,
} as const;

/** Every action that directory.yaml names; one it does not is shown by its name. */
export const DIRECTORY_ACTION_LABELS: Readonly<Record<string, string>> = {
  "listing.remove": "下架社群",
  "listing.restore": "恢复社群",
  "listing.approve": "通过社群的审核",
  "listing.note": "改社群的备注",
  "listing.tell": "告诉群主为什么下架社群",
  "report.resolve": "处理完一条举报",
  "report.reopen": "重新打开一条举报",
  "report.note": "改举报的备注",
  "rejected_server.add": "拒收服务器",
  "rejected_server.remove": "不再拒收服务器",
  "keywords.set": "改关键词",
  "categories.set": "改分类",
};

/** The states of a community in the directory (``ListingStatus`` in directory.ts). */
export const STATUS_LABELS = {
  pending: "等待拉取",
  listed: "已收录",
  review: "待审核",
  delisted: "已撤下（服务器不再上架或资料不合格）",
  unreachable: "连不上，已撤下",
  removed: "运营者下架",
  rejected_server: "所在服务器被拒收",
};

/** client-governance.yaml ReportReason; unknown values show as other. */
/** As the app offers them to whoever reports, and as the rules of use on the website begin. */
export const REASON_LABELS = {
  spam: "垃圾广告、刷屏",
  scam: "诈骗",
  harassment: "骚扰、辱骂",
  hate: "仇恨、歧视",
  violence: "暴力、威胁",
  sexual: "色情内容",
  minors: "伤害未成年人",
  illegal: "其他违法内容",
  impersonation: "冒充别人",
  other: "其他",
};

/** What to look at first and what to do, by the reason of a report (advice.tsx). */
export const ADVICE_TEXT = {
  summary: (reason: string) => `“${reason}”：先看什么，怎么处理`,
  look: "先看",
  act: "怎么处理",
  communityElsewhere: (server: string) =>
    `这个社群建在 ${server} 上，关闭它、删掉里面的消息，只有那里的运营者做得到。你能在“${PAGE_TITLES.communities}”页屏蔽它，在“${PAGE_TITLES.media}”页隔离里面的文件。发消息的账号在你这里的，照样可以暂停。`,
  accountElsewhere: (server: string) =>
    `这个账号在 ${server} 上，只有那里的运营者能暂停它。你能做的是在“${PAGE_TITLES.servers}”页屏蔽整台服务器。举报的人自己能拉黑对方。`,
  privateChat: "私聊里的消息你删不掉。不到要暂停账号的，可以不处理：举报的人自己能拉黑对方。",
  unconfirmed: "证据里没有一条是你的服务器“核对属实”的，所以只能当作线索，不要只凭它们处理。",
  /** In place of what to do, about a community in the directory. */
  listing: `属实的，把它从目录下架，写明为什么、改好了怎样再上架。建在这台服务器上的，再到“${PAGE_TITLES.reports}”页看有没有同一份，在那里处理账号和社群。`,
  minorsListing: "这一类核实了马上下架。写给群主的话只选理由，不写是哪几条，也不说你报告了谁。",
  reasons: {
    spam: {
      look: "同样的内容是不是发给了很多人，或者在频道里发了很多遍；以前有没有人举报过它。",
      act: "头一次、不多的，删掉消息，写明为什么就够了。专门用来发广告的，或者处理过又来的，暂停账号。",
    },
    scam: {
      look: "有没有要钱、要验证码、要密钥，有没有假的链接、投资、中奖和兼职。",
      act: `核实了就暂停账号，不用等第二次：别的人可能正在上当。整个社群都是骗局的，关闭它。收款码、安装包这些文件，在“${PAGE_TITLES.media}”页隔离。`,
    },
    harassment: {
      look: "对方不愿意了是不是还一直发，有没有威胁，有没有公开别人的住址、电话和证件。附上的只有几条，两个人互相骂的，从这几条看不全。",
      act: "公开了别人住址、电话的，先删掉那条消息。一直纠缠、组织别人围攻的，暂停账号。一时的争吵，可以不处理。",
    },
    hate: {
      look: "针对的是不是一群人的民族、国籍、宗教、性别、性取向、残疾这些；是他自己这样说，还是引用来批评。",
      act: "删掉消息，写明为什么。一再这样发、鼓动别人的，暂停账号。整个社群都是这个的，关闭它。",
    },
    violence: {
      look: "有没有说到具体的人、时间和地方。",
      act: "有人的生命或者安全正受到威胁的，先报警。威胁伤害别人、鼓动暴力的，核实了就暂停账号。说的是想伤害自己的，没有违反规则，不要暂停他：那会断了他求助的路。看得出他在哪里、情况紧急的，联系当地的急救或者警方。",
    },
    sexual: {
      look: `画面里的人有没有可能还没有成年。有一点可能，就照“${REASON_LABELS.minors}”处理。`,
      act: "没有经过本人同意的私密照片和视频，用软件生成的也一样：马上隔离文件、删掉消息、暂停账号。别的照你自己的规则来，轻的删掉消息就够了。",
    },
    minors: {
      look: "看到能判断为止。不要下载、截图，不要发给别人看：在很多地方，这样做本身就违法。",
      act: "核实了马上隔离文件、暂停账号；是社群的，关闭它，上架的从目录下架。先不要删除文件，它是证据。写给他的话只选理由，不写是哪几条，也不说你报告了谁。很多地方的法律要求运营者向警方或者专门的机构报告。处理完的举报，证据只再留一段时间（可调数值 governance.report_retention_days），所以等事情了结了，再写处理结果。",
    },
    illegal: {
      look: "买卖毒品、枪支、假证件和个人信息的，多半看得出来。著作权、诽谤这类，从证据里看不出谁对谁错。",
      act: "看得出来的，暂停账号，专门做这个的社群关闭。说自己的著作权被侵犯的，请作者或者他请的人写信来，写明是哪一件作品。拿不准的先隔离文件，再问律师：隔离可以解除，删掉的收不回来。",
    },
    impersonation: {
      look: "名字、头像和简介像谁，有没有写明是玩笑，或者是爱好者建的。",
      act: `冒充熟人或者运营者来要钱、要验证码的，照“${REASON_LABELS.scam}”处理。别的暂停账号，写明为什么。暂停着的改不了名字和头像，所以答应改的，先恢复，过几天再看改了没有。`,
    },
    other: {
      look: "举报的人写了什么，照他说的去看证据。",
      act: `传播木马和病毒的，隔离文件，暂停账号。你的规则里没有说不行的，选“${OUTCOME_LABELS.no_action}”。`,
    },
  },
} as const;

export const EVIDENCE_LABELS = {
  verified: "核对属实",
  failed: "核对失败",
  not_found: "服务器上没有",
  unverified: "未经核实（只有举报人的手机上有）",
} as const;

/** Why a check failed: ``failure`` of EvidenceResult, public-governance.yaml. */
export const FAILURE_LABELS = {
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

// SPDX-License-Identifier: AGPL-3.0-only
// The console's texts in English, under the names of zh.ts. They use the words of the guide
// to running a server (web/site/content/en/self-host.md) and of the app: sign-in link,
// login passphrase, report number.

/** For the dates: the month as a word and the hours up to 24, so nobody misreads them. */
export const LOCALE = "en-GB";

/** ``n`` things, by their name for one of them and for several. */
const count = (n: number, one: string, several = `${one}s`): string =>
  `${n} ${n === 1 ? one : several}`;

export const TEXT = {
  title: "U社 console",
  menu: "Menu",
  checking: "Checking whether you are signed in…",
  signedOutTitle: "Open a sign-in link",
  signedOutBody:
    "The console has no password. On the server, run usir-admin link --name <your name> and open the one-time link that it prints. A link works once, within 15 minutes. You are then signed in for 8 hours, however much you use the console.",
  signedInAs: (actor: string, until: string) => `Signed in as ${actor} until ${until}`,
  logOut: "Sign out",
  loggedOut: "You are signed out.",
  stillSignedIn: (until: string) =>
    `Signing out did not work: this browser is still signed in. Check your connection and press “Sign out” again. Otherwise it stays signed in until ${until}.`,
  notFound: "There is no such page.",
} as const;

/** Above the sign-in page: why it shows (``Notice`` in strings.ts). */
export const NOTICES = {
  linkInvalid:
    "This sign-in link does not work: it is incomplete, or was used already, or is expired or void. Issue a new one on the server.",
  sessionEnded: "Your sign-in has expired or was ended. Open a new sign-in link.",
  rateLimited: "There were too many failed attempts. Try again later.",
  network: "The server cannot be reached. Check your connection and try again.",
  loggedOut: TEXT.loggedOut,
  allEnded:
    "Everybody is signed out of the console now, and the sign-in links issued before are void. Open a new one, then look in the governance log for changes that none of you made.",
  unknown: "Something went wrong. Try again later.",
};

/** The pages that every server has, by their paths (routes.ts). */
export const PAGE_TITLES = {
  "": "Overview",
  reports: "Reports",
  accounts: "Accounts",
  communities: "Communities",
  media: "Files",
  servers: "Blocked servers",
  announcements: "Announcements",
  contact: "Contact",
  invites: "Invite codes",
  retention: "Retention",
  storage: "Storage limits",
  settings: "Settings",
  log: "Governance log",
} as const;

/** The directory's pages, only on the official server. */
export const DIRECTORY_TITLES = {
  directory: "Communities in the directory",
  "directory/review": "Waiting for review",
  "directory/reports": "The directory's reports",
  "directory/servers": "Refused servers",
  "directory/keywords": "Keywords",
  "directory/categories": "Categories",
  "directory/log": "The directory's log",
} as const;

/** Texts of the calls to this server's admin API (admin-governance.yaml). */
export const ADMIN_TEXT = {
  badRequest: "The server does not take this. Check what you entered.",
  notKnown: "It is not there. Another operator may have dealt with it already; reload.",
  conflict: "That cannot be done now. Reload and look again.",
  tooMany: "Too much at once. Try again later.",
} as const;

/** The sections of the guide to running a server that pages link to, by their headings. */
export const GUIDE_SECTIONS = {
  blocking: "Blocking servers, and other Matrix servers",
  reports: "Handling reports and suspending accounts",
} as const;

export const REPORT_TEXT = {
  /** A link to that section of the guide follows. */
  guide: "How to read the evidence, and what you can do:",
  lookup: "Find a report by its number",
  idLabel: "Report number",
  idPlaceholder: "r_…",
  find: "Find",
  badId:
    "This is not a report number. It is r_ followed by 22 letters, digits, - or _, and capital and small letters differ.",
  unknownId:
    "This server has no report with this number. Compare it once more with the one in the reporter's app, capital letters too. If the reporter's account is on another server, only that server can look the number up.",
  backToList: "Back to the list",
  /** The same as in the reporter's app. */
  id: (id: string) => `Report number: ${id}`,
  origin: "From",
  local: "Reported by a user of this server",
  inbound: "Handed over by another server",
  received: (time: string) => `Received ${time}`,
  receivedFrom: (time: string, server: string) => `Received ${time} from ${server}`,
  community: "Report on a community",
  dm: "Report on a private chat",
  communityOn: (server: string) => `created on ${server}`,
  reportedUser: (user: string) => `Reported account: ${user}`,
  /** Names and pictures follow, each with the account's ID. */
  people: "Names and pictures as they are now:",
  /** In front of a name and a picture that they have no longer. */
  backThen: "Back then: ",
  backThenHint:
    "“Back then” is when they sent those messages, and when the report reached this server.",
  /** The name, the description and the picture follow, those of them that are others now. */
  communityThen: "When the report came in (changed since): ",
  listed: "in the directory when it was reported",
  listedSaid: (server: string) => `${server} says it was in the directory when it was reported`,
  counts: (all: number, here: number) =>
    `${count(all, "piece")} of evidence, ${here} confirmed by this server`,
  countsSaid: (said: number, server: string) => `, ${said} more only according to ${server}`,
  noEvidence: "no evidence",
  details: "Show details",
  hideDetails: "Hide details",
  reporter: (user: string) => `Reported by ${user}`,
  reporterGone:
    "The retention is over: who reported it, and what they wrote about it, has been deleted.",
  roomGone:
    "The retention is over, so which private chat it was is not kept either: that would tell who reported it.",
  sourceId: (id: string) => `Its number on the other server: ${id}`,
  handedOver: "Handed over to",
  notHandedOver: "It was not handed over to anybody.",
  showContent: "Show the evidence",
  contentHint:
    "The governance log records that you looked, and when. The confirmed content, who reported it, what they wrote about it, and which private chat it was are kept for some time after the report is resolved (the setting governance.report_retention_days) and then deleted.",
  showNow: "Show",
  noContent:
    "There is no content to show: perhaps nothing was confirmed, the retention is over, or this server has no key for evidence.",
  viewed: (time: string) => `The evidence was last looked at ${time}`,
  outcome: "Outcome",
  resolvedAt: (time: string) => `resolved ${time}`,
  /** The reporter has an account here, and their app shows what was decided. */
  resolveHint:
    "Whoever reported it sees in the app whether it was dealt with and whether something was done, but not the note. “The report is false or an abuse of reports” reads there like “Nothing wrong was found”. No other server is told. The note is kept for good, so do not write in it who reported.",
  resolveHintUntold:
    "The outcome stays on this server: neither the reporter nor another server is told. The note is kept for good, so do not write in it who reported.",
  changeResolution: "Change the outcome",
  onlyAbout: (subject: string) => `Only the reports about ${subject}.`,
  /** Buttons to the pages of what was reported follow. */
  goTo: "Deal with: ",
  goToCommunity: "This community",
  goToAccount: (user: string) => `Account ${user}`,
  goToServer: (server: string) => `Server ${server}`,
  /** What an account has to do with the report. */
  isReported: "reported",
  isOwner: "owner of the community",
  hasSent: (n: number) => `sent ${count(n, "message")} in the evidence`,
} as const;

/** Deleting the messages of a report (message-deletion.tsx). */
export const DELETION_TEXT = {
  open: "Delete reported messages",
  which: "Which ones to delete",
  all: "Select all",
  submit: "Delete",
  forGood: "This cannot be undone. The copy that is kept with the report stays.",
  /** In the words of the app, conversationDeletedByOperator. */
  plain:
    "A message that is not encrypted becomes “The operator of a server deleted a message” on every phone, and the pictures and files in it are deleted too.",
  encrypted:
    "Of an end-to-end encrypted message, what the servers have is deleted, with the pictures and files in it: a phone that has not received it yet never will, but one that has it keeps it.",
  gone: (n: number) =>
    `${count(n, "message was", "messages were")} gone already: taken back by whoever wrote it, deleted by the owner or an admin, or past the retention.`,
  /** In the evidence, beside who sent the message and when. */
  deleted: "deleted by an operator",
  title: "Messages that an operator deleted",
  deletedAt: (time: string) => `deleted ${time}`,
  edit: "Edit the reason and the note",
  dissolved:
    "This community is dissolved: its channels go in about ten minutes, with all their messages.",
  refused:
    "The server did not delete anything: one of these cannot be deleted this way, which is only for messages in the channels of this community.",
  brokeOff:
    "Not all of it was done. What is deleted already is listed above; delete once more to go on with the rest.",
} as const;

/** What an operator sees of a community or an account before they decide (subject.tsx). */
export const SUBJECT_TEXT = {
  unnamed: "(no name)",
  createdHere: "created on this server",
  members: (all: number, here: number) =>
    all === here ? count(all, "member") : `${count(all, "member")}, ${here} of them on this server`,
  created: (time: string) => `created ${time}`,
  listed: "listed by its owner",
  owner: (user: string) => `Owner: ${user}`,
  closing: "Being closed",
  dissolved: "Dissolved",
  blocked: "Blocked",
  unknown: "This server does not know this community: nobody here has joined it, or it is gone.",
  owned: "Communities it owns: ",
  reports: "Reports about it: ",
  actions: "What was done to it before: ",
  count: (n: number, more: boolean) => (more ? `${n} or more` : String(n)),
  none: "none",
  onlyThis: "only this one",
  unavailable: "cannot be read",
  look: "Show",
  ownerAccount: "The owner's account",
  files: "Its files on this server",
} as const;

/** How to get into a community, in the words of the app. */
export const JOIN_MODES = {
  open: "anyone can join",
  approval: "by application",
  invite: "by invitation",
} as const;

export const ACCOUNT_TEXT = {
  lookup: "Look up an account",
  userIdLabel: "Account ID",
  userIdPlaceholder: "@name:server",
  find: "Look up",
  badUserId:
    "This is not an account ID. It has the form @name:server; the name has only small letters, digits and ._=/+-, and the server has no capital letters either.",
  list: "Show",
  suspendedList: "Suspended accounts",
  deactivatedList: "Deactivated accounts",
  /** The name follows. */
  name: "Name (a community may show another one): ",
  created: (time: string) => `registered ${time}`,
  suspendedAt: (time: string) => `suspended since ${time}`,
  appealUntil: (time: string) => `appeal period until ${time}`,
  deactivatedAt: (time: string) => `deactivated ${time}`,
  tierUpgrade: (time: string) => `normal tier from ${time}`,
  suspend: "Suspend",
  unsuspend: "Restore",
  editNote: "Edit the reason and the note",
  deactivate: "Deactivate",
  suspendHints: [
    "A suspended account can still sign in, read, leave rooms and delete its own messages, but not write, join, invite, start private chats or upload files. The appeal period starts now. Until it is over, you can leave the account suspended or restore it, but not deactivate it.",
    "While an account is suspended, its app sends nothing in private chats. A modified app can go on in the chats it already has, though: those messages go straight from phone to phone, past the server. Ask whoever it harasses to block it in the app, which works at once. Once it is deactivated, it cannot send them either.",
  ],
  deactivateHint:
    "Deactivating an account cannot be undone. Nobody can register this account ID again, nor a new account with the email address, the phone number or the Google or Apple account that it used. If it still owns communities, close them first on the page Communities; it can be deactivated once they are dissolved, a few days later.",
  confirmUserId: (userId: string) => `To confirm, enter the account ID ${userId} once more`,
  inAppeal: (time: string) =>
    `The appeal period is not over. The account can be deactivated after ${time}.`,
  final: "Deactivated for good.",
  ownsCommunities: (n: number) =>
    `This account still owns ${count(n, "community", "communities")}. Close ${n === 1 ? "it" : "them"} first on the page Communities; the account can be deactivated once ${n === 1 ? "it is" : "they are"} dissolved, a few days later.`,
  notSuspended: "This account is not suspended. Reload and look again.",
  notLocal: "Only accounts of this server can be dealt with here.",
  invalid:
    "The server does not take this: its service account cannot be suspended or deactivated, or what you entered is wrong.",
  notFound: "There is no such account, or it is deactivated already. Reload and look again.",
  removeGuard: "Remove the login passphrase",
  guardHints: [
    "For someone who forgot it and has no phone left that is signed in. Afterwards whoever receives the codes can sign in to the account, so first make sure that the one asking is its owner, and not somebody who only has the number or the address.",
    "Meet in person or in a video call, or ask somebody who knows the owner to do so. A call or a text message from the number, or an email from the address, proves nothing. If you cannot make sure, do not remove it.",
    "If a number has a new owner who cannot sign in and asks you to remove the passphrase, do not: that would hand them the account of the one who had the number before.",
    "In the note, write only how you made sure, and no names, numbers or email addresses.",
  ],
  guardRemoved:
    "It is removed. Ask the owner to sign in at once and to set a new passphrase in the app.",
  noGuard: "This account has no login passphrase.",
  details: "Its communities and its history",
} as const;

export const ACCOUNT_STATES = {
  active: "Active",
  suspended: "Suspended",
  deactivated: "Deactivated",
} as const;

export const ACCOUNT_TIERS = {
  low: "low tier",
  standard: "normal tier",
} as const;

/** What the owner of an account or of a community, or whoever wrote a message, is told about
 * why (told.tsx). */
export const TOLD_TEXT = {
  noReason: "Do not say",
  /** Buttons with the two languages follow (letters.ts). */
  ready: "Words to begin with:",
  fillIn: "What is in brackets still has to be replaced or deleted before you can go on.",
  /** Instead of those, when the reason is harm to minors. */
  onlyReason:
    "The reason is enough here: do not write which messages it is about, nor whom you reported it to.",
  account: {
    reason: "Tell the owner which rule the account broke",
    message: "To the owner, who reads it in the app (up to 1000 characters)",
    hint: "The owner sees in the app that the account is suspended, how long they can appeal, and these two. Say which content it is about. How to reach you for an appeal is what you left on the page “Contact”, which the app shows below them; if you left nothing there, say it here. Do not say who reported it, or anything that gives them away.",
    why: (rule: string) => `The owner is told why: ${rule}`,
    words: (words: string) => `To the owner: ${words}`,
    nothing: "The owner is not told why the account is suspended.",
  },
  community: {
    reason: "Tell the owner which rule the community broke",
    message: "To the owner, who reads it in the app (up to 1000 characters)",
    hint: "Everybody in the community sees that it is being closed and when it will be dissolved. These two are for its owner alone, who reads them in the app. Say which content it is about. How to reach you for an appeal is what you left on the page “Contact”, which the app shows below them; if you left nothing there, say it here. Do not say who reported it, or anything that gives them away.",
    why: (rule: string) => `The owner is told why: ${rule}`,
    words: (words: string) => `To the owner: ${words}`,
    nothing: "The owner is not told why the community is being closed.",
  },
  message: {
    reason: "Tell whoever wrote it which rule the message broke",
    message: "To whoever wrote it, who reads it in the app (up to 1000 characters)",
    hint: "Everybody in the channel sees that the operator of a server deleted the message. These two are only for whoever wrote it, who reads them in the app if the account is on this server; one on another server does not get them. Say which content it is about. How to reach you for an appeal is what you left on the page “Contact”, which the app shows below them; if you left nothing there, say it here. Do not say who reported it, or anything that gives them away.",
    why: (rule: string) => `Whoever wrote it is told why: ${rule}`,
    words: (words: string) => `To whoever wrote it: ${words}`,
    nothing: "Whoever wrote it is not told why it was deleted.",
  },
  listing: {
    reason: "Tell the owner which rule the community broke",
    message: "To the owner, who reads it in the app (up to 1000 characters)",
    hint: "Within a day the owner sees in the app that an operator of the directory took the community off, and these two. The operators of the community's server see them too, and nobody else does. Say which content it is about and how to reach you for an appeal. Do not say who reported it, or anything that gives them away.",
    why: (rule: string) => `The owner is told why: ${rule}`,
    words: (words: string) => `To the owner: ${words}`,
    nothing: "The owner is not told why the community was taken off.",
  },
} as const;

/**
 * A few words to begin with for whomever an operator tells why (letters.ts). The app shows the
 * reason, the day and how to appeal by itself, so what is left to say is what it is about and
 * what can be done: that is in brackets, for the operator to fill in.
 */
export const LETTERS = {
  account:
    "Your account is suspended because of something that you sent: [what it was and roughly when; if it was in a private chat, do not say with whom]. [What has to happen for it to be restored; or: If it happens again, it will be deactivated.]",
  community:
    "The community is being closed because of what is in it: [what it is, in which channel, and roughly when it was sent]. [If the closing can be taken back, say what has to change; if not, remind the members to export their chats in time.]",
  message:
    "This message was deleted because [what in it breaks the rules]. [If it can be sent again once something is changed, say what.]",
  listing:
    "The community was taken off the directory because of [what in its name, description, picture or channels]. [If it can come back once something is changed, say what, and how to tell us that it is done.]",
} as const;

export const COMMUNITY_TEXT = {
  act: "Deal with a community",
  choose: "Continue",
  close: "Close the community",
  closeHint:
    "First it is frozen for some days (the setting governance.closure_days, 7 by default): nobody can write, invite or change its settings, nobody new gets in, and the directory no longer lists it. Its members can still read it, and leave. During these days you can take that back, and everything is as it was. After them it is dissolved, which cannot be undone: the members are removed, and some ten minutes later the channels are deleted with their messages and files; the server does not set it up again. Reports and evidence stay. Only a community created on this server can be closed; block one created on another server below.",
  spaceIdLabel: "Space ID of the community",
  spaceIdPlaceholder: "a room ID that starts with !",
  badSpaceId:
    "This is not a room ID. It starts with !, followed by letters, digits and ._~+/=:- only.",
  confirmClose: (spaceId: string) => `To confirm, enter the space ID ${spaceId} once more`,
  closed: (time: string) =>
    `It is closed and frozen now, and will be dissolved ${time}. Until then you can take that back below, under “Communities being closed”.`,
  reopen: "Take it back",
  blockedNow: "It is blocked; see “Blocked communities” below.",
  blocked: "Blocked communities",
  blockHint:
    "For communities created on other servers. This server's users leave the space and the channels and cannot join again, invitations are refused in both directions, and a search of the directory through this server no longer finds it. The copies on other servers are not affected.",
  block: "Block",
  unblock: "Unblock",
  unblockHint: "The members who left do not come back by themselves.",
  editNote: "Edit the note",
  blockedAt: (time: string) => `blocked ${time}`,
  createdOn: (server: string) => `created on ${server}`,
  delistToo: "Also take it off the directory",
  delistHint:
    "The directory then no longer lists this community, and does not take it again from its server, until you restore it on the page “Communities in the directory”.",
  delisted: "It is off the directory.",
  notListed: "The directory does not have this community; there is nothing to take off.",
  notLocal:
    "This community was not created on this server, so you cannot close it here. Block it instead.",
  isLocal: "This community was created on this server, so you cannot block it. Close it instead.",
  notFound:
    "There is no such community. Perhaps it is dissolved already, or this is not the space of a community.",
  dissolved: "This community is dissolved already. That cannot be undone.",
} as const;

/** The communities that are being closed (closing-communities.tsx). */
export const CLOSING_TEXT = {
  title: "Communities being closed",
  hint: "They are frozen and not dissolved yet; the next one to be dissolved comes first. After that nothing brings them back. If you take it back before, the members, the messages and the settings are all still there.",
  closedAt: (time: string) => `closed ${time}`,
  dissolvesAt: (time: string) => `will be dissolved ${time}`,
  editNote: "Edit the reason and the note",
  reopenHint:
    "The community is at once as it was: its members can write, its owner and admins can manage it, and if it was listed, it goes back to the directory.",
  notClosing:
    "This community is not being closed: somebody may have taken that back already, or the time is over and nothing brings it back. Reload and look again.",
  line: (time: string) => `, will be dissolved ${time}`,
  more: "There are more; the page Communities has all of them.",
  notYours:
    "Once they are dissolved, nothing brings them back. If it was not you who closed one, or it was a mistake, take it back now, and everything is as it was.",
  open: "See them, or take one back",
  unavailable: "These cannot be read.",
} as const;

/** The communities that their owners list (listed-communities.tsx). */
export const LISTED_TEXT = {
  title: "Listed communities",
  hint: (directory: string | undefined) =>
    `The communities that their owners list, and what the directory${directory === undefined ? "" : ` at ${directory}`} said about them last. A listing takes effect on this server at once; whether the directory takes it is for the directory to decide.`,
  noDirectory:
    "This server is not connected to a community directory: its users cannot search for communities, and owners cannot list theirs.",
  show: "Show",
  problems: "Those the directory has not taken",
  all: "All",
  noProblems:
    "None. The directory has taken every listed community, or is being told about it right now.",
  since: (state: string, time: string) => `${state}, since ${time}`,
  answered: (time: string) => `the directory last answered ${time}`,
  neverAnswered: "the directory has not answered yet",
  next: (time: string) => `it will be told again ${time}`,
  /** What the operators of the directory told the owner of one that they took off. */
  removedAt: (time: string) => `The operators of the directory took it off ${time}.`,
  why: (rule: string) => `They told the owner why: ${rule}`,
  words: (words: string) => `They wrote to the owner: ${words}`,
  noWords: "They did not say why.",
} as const;

/** What the directory said last about a listed community: DirectoryListingState of
 * client-governance.yaml. */
export const LISTING_STATES = {
  waiting: "The directory is being told",
  no_answer: "The directory does not answer",
  taken: "The directory has taken it",
  unreachable: "The directory cannot get its details",
  refused: "The directory did not take it",
} as const;

/** What the operator can do about them. */
export const LISTING_HINTS = {
  no_answer:
    "This server cannot reach the directory, or something went wrong there. The server tries again by itself.",
  taken:
    "If it is new, or was changed just now, the operators of the directory may have to look at it before a search finds it.",
  unreachable:
    "The directory has to get the details of the community from this server, and cannot. On another network, such as the mobile data of a phone, open /_usir/public/v1/version on this server: if nothing shows, nobody outside can reach it. Once that is fixed there is nothing more to do; the server tries again by itself.",
} as const;

/** Why the directory refused one, Rejected of directory.yaml: those that somebody can do
 * something about. */
export const REFUSALS = {
  removed: "The operators of the directory took it off, and only they can restore it.",
  server_rejected: "The directory does not take communities of this server.",
  not_usir_server:
    "The directory does not recognise this as a U社 server. From outside, /_usir/public/v1/version should show something that has the word listing in it.",
  card_invalid:
    "The details of the community are not what the directory asks for: it may have no name, or a tag that is empty or there twice. Its owner has to change them.",
  invite_only: "A community that is by invitation only cannot be listed.",
} as const;

export const REFUSAL_TEXT = {
  noReason: "The directory did not say why.",
  other: (reason: string) => `The directory gave this reason: ${reason}`,
} as const;

export const MEDIA_TEXT = {
  find: "Deal with a file by its address",
  uriLabel: "Address of the file",
  uriPlaceholder: "mxc://server/file ID",
  badUri: "This is not the address of a file, which has the form mxc://server/file ID.",
  choose: "Continue",
  community: "The files of a community on this server",
  communityHint:
    "What this server's users uploaded for the community, also when it was created on another server. The newest come first.",
  list: "List",
  noCommunity: "This server does not know this community, and has no files of it.",
  noFileList: "This server cannot list the files of a community yet.",
  inRoom: (roomId: string) => `in ${roomId}`,
  quarantine: "Quarantine",
  unquarantine: "Release",
  delete: "Delete",
  quarantineHint:
    "This server no longer hands the file out then. You can quarantine its own files and its copies of files from other servers; the copies on other servers are not affected. Every file with exactly the same content is quarantined with it, those uploaded later too, and released with it. When another server sends the same content again, that has another address, and you have to quarantine it again.",
  deleteHint:
    "Deleting a file cannot be undone, and works only for this server's own files. The community gets its file space back. The copy kept for a report is deleted as well, and with it the evidence. If it is enough that users no longer see the file, quarantine it; the same goes for files of other servers.",
  confirmDelete: "Delete it",
  quarantined: "It is quarantined.",
  unquarantined: "It is released.",
  deleted: "It is deleted.",
  quarantinedFlag: "Quarantined",
  uploaded: (user: string, time: string) => `uploaded by ${user} ${time}`,
  notFound:
    "This file is not there any more: its retention is over, the message was taken back, the file was deleted, or the upload never finished.",
  notLocal: "This is a file of another server, so you cannot delete it here. Quarantine it.",
  unreachable: "That server cannot be reached, or did not give the file. Try again later.",
  tooLarge: "This file is larger than what this server takes, so it cannot be fetched.",
} as const;

/** Looking at one file, on the files page and in the evidence of a report. */
export const FILE_TEXT = {
  inMessage: (n: number) => `Files in the message (${n})`,
  inMessageHint:
    "They are fetched only when you choose “Show the content”, and the governance log records every look.",
  keptHint:
    "Of the files that this server had when the report came in, it keeps a copy, which is deleted with the content of the report: you can still see it here after the message was taken back or the file expired.",
  thumbnailHint: "The thumbnail is another file; to quarantine the picture, quarantine both.",
  parts: { file: "File", thumbnail: "Thumbnail" },
  encrypted: "end-to-end encrypted, with its key in the message",
  plain: "not encrypted",
  stated: "The sender says: ",
  badAddress: "This is not the address of a file on a server, so the console does not open it.",
  incomplete:
    "The key to it in the message is incomplete, so the app cannot open this file either.",
  show: "Show the content",
  close: "Hide it",
  /** Of an account or a community (people.tsx). */
  showPicture: "Show the picture",
  pictureHint: "The governance log records every look.",
  loading: "Fetching the file…",
  picture: "This file is a picture",
  notHeld: (server: string) =>
    `This server does not have this file. It can fetch it from ${server}: that server will know that this one asked, and it decides what it gives.`,
  fetch: (server: string) => `Fetch it from ${server}`,
  kept: "This is the copy kept when the report came in. The file itself may be gone.",
  keptForOther: (reportId: string) =>
    `The file itself is gone. This is the copy kept for the report ${reportId}.`,
  notKept: "No copy was kept when the report came in; this is the file as it is now.",
  unchecked:
    "A file of another server that is not encrypted cannot be checked: it may not be the one that was sent.",
  other:
    "What came does not match the checksum in the message. It is not what the sender sent, and the app cannot open it either.",
  broken: "This browser cannot show it. You can save it and look at it then.",
  unknown:
    "It is no picture, sound or video that the console knows, so you can only save it and look at it then.",
  unknownOrEncrypted:
    "It is no picture, sound or video that the console knows, so you can only save it and look at it then. Of an end-to-end encrypted file there is only the ciphertext here; the content of a reported one shows with the evidence of the report.",
  save: (name: string) => `Save as ${name}`,
  saveHint:
    "It may be there to do harm, so it is saved as .bin, which does not run on a double click. Before you rename and open it, scan it for viruses, or use a computer where nothing can go wrong.",
} as const;

export const SERVER_TEXT = {
  add: "Block a server",
  list: "What is blocked",
  entryLabel: "A server name, or *. and a domain",
  entryPlaceholder: "spam.example or *.spam.example",
  badEntry:
    "This is not a server name. Enter one without a port, or *. and a domain, which stands for the servers below the domain but not for the domain itself.",
  block: "Block",
  unblock: "Unblock",
  editNote: "Edit the note",
  blockedAt: (time: string) => `blocked ${time}`,
  hint: "A block takes effect at once. The ingress proxy refuses the federation requests of the server. Its users are removed from the communities created on this server, and what they write elsewhere does not show. This server's users leave the communities created there and their private chats with its users; they cannot join again or invite its users, and invitations from there are refused. Some things cannot be stopped:",
  confirmBlock: (entry: string) =>
    `Block ${entry}: its users are removed from the communities created on this server, and this server's users leave the communities created there and their private chats with its users. When you unblock it later, they do not come back by themselves; they have to join again.`,
  confirm: "Block it",
  unblockHint:
    "Its users can then join the communities of this server again, but nobody who left or was removed comes back by themselves. It sends the messages that piled up, and some of what was written during the block, in communities of other servers, shows only then.",
  own: "You cannot block this server itself, nor add an entry that stands for it.",
  notFound: "This entry is not there; another operator may have unblocked it already.",
} as const;

export const CONFIG_TEXT = {
  current: (value: string) => `now ${value}`,
  byDefault: (value: string) => `default ${value}`,
  range: (min: string, max: string) => `from ${min} to ${max}`,
  atLeast: (min: string) => `at least ${min}`,
  atMost: (max: string) => `at most ${max}`,
  on: "on",
  off: "off",
  save: "Save the changes",
  saveCount: (n: number) => `Save ${count(n, "change")}`,
  discard: "Discard the changes",
  undo: "Leave as it was",
  toDefault: "Back to the default",
  unitOf: (key: string) => `Unit of ${key}`,
  changed: "changed",
  saved: "Saved. It takes effect at once, without a restart.",
  savedForLater:
    "Saved. A shorter retention takes effect only in some days; the date stands below the setting. The other changes take effect at once.",
  waiting: (next: string, from: string, now: string) =>
    `Changed to ${next}, in effect from ${from}. What is older is deleted then, for good. Until then it is still ${now}.`,
  lowering: (days: number) =>
    `A shorter retention deletes what is older for good, so it takes effect only ${count(days, "day")} after you save it. Until then you can change it back.`,
  loweringCount: (n: number) =>
    `${count(n, "change")} for a shorter retention: what is older will be deleted for good. When it takes effect stands below ${n === 1 ? "the setting" : "each setting"}.`,
  takeBack: (value: string) => `Take it back, stay with ${value}`,
  noChanges: "Nothing was changed.",
  fixFirst: "Something is filled in wrong. You can save once that is right.",
  notType: "Enter a number here.",
  notInteger: "Enter a whole number here.",
  tooSmall: (min: string) => `It cannot be less than ${min}.`,
  tooLarge: (max: string) => `It cannot be more than ${max}.`,
  notChoice: "It has to be one of those listed.",
  refused:
    "The server did not take this, and nothing was changed. Reload and look again; another operator may have changed something just now.",
  missing: "This server does not have these settings.",
  retentionIntro:
    "How long this server keeps messages and files. What is past its retention is deleted from this server; the messages on phones stay. A retention is only about the copy on this server: every other server decides about its own. Within the limits set here, owners choose the retention of their chat channels, and the pictures, voice messages and files in these channels go with the messages. Announcements and group files stay until they are deleted. A retention is only about messages: the settings of a room and the last message in it are not deleted. A longer one takes effect at once. A shorter one deletes what is older for good, so it takes effect only in some days, and until then you can change it back.",
  storageIntro:
    "How much an account and a community can store on this server, and how large one file can be. Every upload is checked against this first, and refused if it is too much. A lower limit does not touch the files that are stored already; there is only no room for more. A new key-identity account gets the low tier in its first days: for the totals of an account and of a member it has only a part of what stands here, for as long and as much as the settings governance.low_tier_days and governance.low_tier_percent say. Files that go through the relay are not stored on the server; what stands here is only how large one can be, which server_info tells the app.",
  settingsIntro:
    "Every setting of the server's modules, in groups. Changes take effect at once, except for a shorter retention, which takes effect only in some days because it deletes what is older. Changes last through a restart, and count more than the defaults in the configuration that the server was set up with.",
} as const;

/** What each tunable is; see zh.ts. */
export const TUNABLE_LABELS: Readonly<Record<string, string>> = {
  "auth.code_sends_per_address_per_hour":
    "How many codes one IP address (or a /64 of IPv6) can have sent in an hour; emails and text messages count separately",
  "auth.invite_code_required": "Registering a new account needs an invite code",
  "auth.pow_difficulty_apple":
    "Difficulty of the check against bots when registering with an Apple account: the leading zero bits of the answer; one more doubles the work",
  "auth.pow_difficulty_email":
    "Difficulty of the check against bots when registering with an email address: the leading zero bits of the answer; one more doubles the work",
  "auth.pow_difficulty_google":
    "Difficulty of the check against bots when registering with a Google account: the leading zero bits of the answer; one more doubles the work",
  "auth.pow_difficulty_key":
    "Difficulty of the check against bots when registering with a key identity: the leading zero bits of the answer; one more doubles the work",
  "auth.pow_difficulty_phone":
    "Difficulty of the check against bots when registering with a phone number: the leading zero bits of the answer; one more doubles the work",
  "auth.pow_iterations": "Passes of Argon2id for each try in the check against bots",
  "auth.pow_memory_kib": "Memory for each try in the check against bots",
  "auth.registration_apple":
    "New accounts can register with an Apple account (those that exist can sign in either way)",
  "auth.registration_email":
    "New accounts can register with an email address (those that exist can sign in either way)",
  "auth.registration_google":
    "New accounts can register with a Google account (those that exist can sign in either way)",
  "auth.registration_key":
    "New accounts can register with a key identity (those that exist can sign in either way)",
  "auth.registration_phone":
    "New accounts can register with a phone number (those that exist can sign in either way)",
  "auth.registrations_per_hour":
    "How many accounts one IP address (or a /64 of IPv6) can register in an hour",
  "auth.sms_country_per_hour":
    "How many codes go to the phone numbers of one country or region in an hour; to send none at all, set the daily budget to 0",
  "auth.sms_daily_budget":
    "How many codes go out as text messages in a day (UTC); when they are used up, no more are sent until 0:00 UTC, and the log has an error",
  "auth.takeover_idle_minutes":
    "A new device that is taking an account over is signed out after so many minutes without progress",
  "common.message_burst":
    "How many messages an account can send in a row; after that they come back at the rate per minute",
  "common.messages_per_minute":
    "How many messages an account can send in a minute; state events and the service account do not count; 0: the module does not count",
  "community.check_other_servers":
    "When this server's users change the settings of a community on another server, check here first whether the rules allow it. Leave this on: turning it off is for imitating a server without this step, and the community's own server still undoes what the rules do not allow",
  "community.dissolved_days":
    "How many days the space of a community stays after it is dissolved; for one that was closed, that is after the days it is frozen. Until then members who were offline can still learn that it is dissolved, and report it; the channels are deleted with their messages and files after some ten minutes, whatever stands here",
  "community.full_pass_interval_s":
    "How often every community is checked from scratch, and what differs from its settings is put right",
  "community.max_channels":
    "How many channels a community can have, with the announcements and the group files",
  "community.max_joined":
    "How many communities an account can be in at once, those of other servers too; a new key-identity account gets the low tier in its first days",
  "community.max_members":
    "How many members a community of this server can have; a lower number removes nobody who is in it already",
  "community.max_muted":
    "How many members of a community can be muted at once; every channel has the whole list in one event, which has room for about 900, and every change sends the list to every phone again",
  "community.max_owned":
    "How many communities an account can own, not counting dissolved ones; a new key-identity account gets the low tier in its first days",
  "community.retention_default_days":
    "How many days the chat channels of a new community keep messages, unless its owner changes it",
  "community.retention_max_days":
    "The longest retention that owners can set for their chat channels; where a longer one is set, this counts",
  "community.retention_min_days":
    "The shortest retention that owners can set for their chat channels",
  "governance.appeal_period_days":
    "How long the appeal period is after an account is suspended; only then can it be deactivated. It is fixed at the time, so a change is only for accounts suspended later",
  "governance.backup_days":
    "After how many days without a new backup from bin/backup, or without a new one in the cloud storage where that is set up, the operator is told; 0, for those who back up in another way: never",
  "governance.closure_days":
    "How many days after an operator closes a community it is dissolved. In between nobody can do anything in it, but you can take that back. It is fixed at the time, so a change is only for communities closed later",
  "governance.condition_emails":
    "When the disk is filling up, codes do not go out as text messages, no backup was made for days or a certificate was not renewed, send an email to the operator (the address given to the installer as --operator-email), and again every week until it is dealt with",
  "governance.dm_requests_per_day": "How many private chat requests an account can send in a day",
  "governance.interoperate_with_all_servers":
    "Deal with every Matrix server; when it is off, only with those that run the U社 modules (a matter of compatibility, not a security boundary)",
  "governance.low_tier_days":
    "For how many days after registering a key-identity account has the low tier",
  "governance.low_tier_percent":
    "The low tier in percent of the normal one, rounded up; a limit above 0 stays 1 at least",
  "governance.nudges_per_hour":
    "How many times in an hour an account can call the same person to come online",
  "governance.report_emails":
    "When there are new reports, send an email to the operator (the address given to the installer as --operator-email) that only says how many there are; once a day at most, but one about harm to minors does not wait for the next day",
  "governance.report_files_bytes":
    "The files kept for reports: how much they can take for each reporter, and for each server that hands reports over; 0: none are kept",
  "governance.report_retention_days":
    "How many days the content of the evidence, who reported and what they wrote are kept after a report is resolved; after that only the results of the check and the outcome stay",
  "governance.reports_per_day": "How many reports an account can send in a day",
  "media.account_bytes": "How much an account can store on this server in all its files",
  "media.claim_ttl_s":
    "A file uploaded for a stated purpose is void and deleted when it was not sent within this time",
  "media.community_bytes":
    "The file space of a community on this server, for all its members here together",
  "media.expiry_interval_s": "How often files that are expired or void are deleted",
  "media.max_file_bytes":
    "How large one file uploaded for a stated purpose can be (max_upload_size of Synapse must not be lower)",
  "media.member_bytes": "How much a member can store in one community in all their files",
  "media.system_daily_bytes": "How much an account can upload in a day without stating a purpose",
  "media.system_days": "After how many days a file uploaded without a stated purpose is deleted",
  "media.system_max_file_bytes": "How large one file uploaded without a stated purpose can be",
  "relay.credential_ttl_minutes": "How long the credentials for the relay are valid",
  "relay.daily_mib":
    "How much an account can pass through the relay in a day, both directions between the phone and the relay together; 0 lets nobody use the relay. It counts only when relay.traffic is configured",
  "relay.max_file_mib": "How large one file sent through the relay can be",
  "retention.dm_days": "How many days this server keeps the messages of private chats",
  "retention.interval_s":
    "How often the messages past their retention are deleted; less than 600 seconds is only for tests",
  "retention.other_days":
    "How many days messages are kept in rooms that are neither private chats nor communities (by its rules this server's users cannot get into such rooms)",
  "retention.purge_timeout_s":
    "How long to wait for one room at most; then the next one is done first, and this one again the next time",
};

export const UNIT_LABELS = {
  bytes: "",
  mib: " MiB",
  kib: " KiB",
  days: " days",
  seconds: " seconds",
  minutes: " minutes",
  ms: " ms",
  percent: "%",
} as const;

/** After a single one, where that is another word. */
export const ONE_UNIT = {
  ...UNIT_LABELS,
  days: " day",
  seconds: " second",
  minutes: " minute",
} as const;

/** The sub-packages' prefixes of the tunable keys. */
export const CONFIG_GROUPS: Readonly<Record<string, string>> = {
  auth: "Registering and signing in (auth)",
  common: "Messages (common)",
  community: "Communities (community)",
  governance: "Governance and limits (governance)",
  media: "Files (media)",
  relay: "Relay (relay)",
  retention: "Retention (retention)",
  directory: "Directory (directory)",
};

export const METHOD_LABELS = {
  email: "email address",
  phone: "phone number",
  google: "Google",
  apple: "Apple",
  key: "key identity",
} as const;

export const INVITE_TEXT = {
  required: "Whether registering needs an invite code",
  create: "Issue an invite code",
  maxUses: "How many times it can be used (leave empty for no limit)",
  expires: "Valid until (leave empty for no end)",
  issue: "Issue",
  issued: "New invite code: ",
  issuedHint:
    "Give it to whoever wants to register. It counts as used once somebody has registered with it.",
  badUses: "This has to be a whole number from 1 to 1000000.",
  badExpiry: "This has to be a time to come.",
  list: "All invite codes",
  listHint: "Sorted by code, with those that are revoked, expired or used up.",
  uses: (uses: number) => `used ${count(uses, "time")}`,
  usesOf: (uses: number, max: number) => `used ${uses} of ${count(max, "time")}`,
  expiresAt: (time: string) => `valid until ${time}`,
  createdAt: (time: string) => `issued ${time}`,
  revoke: "Revoke",
  revokeHint:
    "Nobody can register with it any more; the accounts registered with it already stay. You cannot take this back, but you can issue another one when you need it.",
  notFound: "There is no such invite code. Reload and look again.",
} as const;

export const INVITE_STATES = {
  usable: "Usable",
  revoked: "Revoked",
  expired: "Expired",
  used_up: "Used up",
} as const;

export const OVERVIEW_TEXT = {
  intro:
    "What waits on this server now, and how registering is set. Each number is that of the first page of a list; “or more” means that there are more pages.",
  reports: "Open reports",
  minors: "Reports about harm to minors: look at these first",
  directoryReview: "Communities waiting for the directory's review",
  directoryReports: "Open reports in the directory",
  directoryMinors: "Reports in the directory about harm to minors: look at these first",
  suspended: "Suspended accounts",
  blockedServers: "Blocked servers",
  blockedCommunities: "Blocked communities",
  unlisted: "Listed communities that the directory has not taken",
  registration: "Registering",
  count: (n: number, more: boolean) => (more ? `${n} or more` : String(n)),
  methodsOn: (methods: string) => `New accounts can register with: ${methods}`,
  noMethods: "Every way of registering is off, so nobody can register a new account now.",
  inviteRequired: "Registering needs an invite code.",
  inviteNotRequired: "Registering needs no invite code.",
  open: "Open",
  change: "Change how registering is set",
  invites: "Manage invite codes",
  unavailable: "It cannot be read",
  waiting: "Shorter retentions that are not in effect yet",
  waitingHint:
    "When one takes effect, what is older is deleted for good. If it was not you who changed it, or it was a mistake, you can still take it back.",
  waitingLine: (label: string, now: string, next: string, from: string) =>
    `${label}: changed from ${now} to ${next}, in effect from ${from}`,
  waitingOpen: "See them, or take one back",
} as const;

/**
 * The disk, the backups and the certificates (condition.tsx). What to do about them is also
 * in the letter to the operator (usir_synapse/governance/texts/condition_email.en.txt).
 */
export const CONDITION_TEXT = {
  needs: "This server needs you",
  /** About something that somebody else runs, at `place`. */
  cutOff: (place: string) =>
    `Usually the network that the server is in does not get through to them, or the firewall does not let outgoing TCP 443 through. It may also be a fault there, and then you can only wait. To tell which, open ${place} in the browser of your own computer: if that cannot connect either, the fault is there, while a page that says M_UNRECOGNIZED or 404 counts as connected.`,
  behind:
    "There is nothing to change on this server. Whoever runs that service has to put it right.",
  again: "The server tries again within an hour, and once it works, this notice goes away.",
  title: "Disk, backups and certificates",
  hint: "When the disk is filling up, no backup was made for days or none went to the cloud storage, or a certificate was not renewed in time, the top of this page says so. If the installation has your email address and a mail server, you get an email, too.",
  how: "What to do",
  clocks: "The server's clock and this computer's do not agree",
  clocksSay: (server: string, here: string) =>
    `It is ${server} on the server, and ${here} on this computer.`,
  clocksWhy:
    "First look at the date, the time and the time zone of this computer. If these are right, the server's clock is wrong: messages then show the wrong time, people may not get in with their Google or Apple account, and content is deleted too early or too late.",
  clockRun: "Run this on the server, so that it sets its clock by itself:",
  clockCommand: "sudo timedatectl set-ntp true",
  clockHint:
    "If it says “NTP not supported”, run sudo apt install systemd-timesyncd first. Open this page again after a minute or two: once the clocks agree, this notice goes away.",
  disk: (free: string, total: string) => `The disk has ${free} left of ${total}.`,
  diskFull: "The disk is almost full.",
  diskFullWhy:
    "Once it is full, the database stops and nobody can use the server any more. Deal with it today.",
  diskLow: "The disk is filling up.",
  diskLowWhy:
    "Once it is full, the database stops and nobody can use the server any more. Deal with it before that.",
  diskRun: "To see what takes up the space, run this on the server:",
  diskCommand: "sudo du -xh --max-depth=2 /opt/usir | sort -h | tail",
  diskHint:
    "The backups are in backups: once they are copied to another machine, you can delete the old ones. The files that users uploaded are in data/synapse, and the messages in data/postgres. If these are what takes up the space, give the server a larger disk; you can also lower the limits on the “Storage limits” page and shorten how long things are kept on the “Retention” page.",
  certificate: (name: string, time: string) =>
    `The certificate of ${name} expires ${time}; it renews itself before that.`,
  notRenewed: (name: string, time: string) =>
    `The certificate of ${name} expires ${time}; it was not renewed when it should have been.`,
  certificateLate: "A certificate was not renewed.",
  certificateWhy:
    "The ingress proxy should have renewed these long ago, and has not. Once a certificate has expired, neither apps nor other servers can connect to its name:",
  expires: (name: string, time: string) => `${name}: expires ${time}`,
  certificateRun:
    "Often the A record of the domain has changed, or the firewall does not let TCP 80 and 443 through. Run the self-check on the server: it says why it failed this time, and how to try again at once when you have fixed it:",
  certificateCommand: "sudo /opt/usir/bin/selfcheck",
  backup: (time: string) => `The last backup was made ${time}.`,
  backupNever: "No backup was ever made.",
  backupUnwatched:
    "The setting governance.backup_days is 0, so nothing is said when one is missing.",
  backupLate: "No backup was made for days.",
  backupWhy: "If the server breaks or data is deleted by mistake, only a backup brings it back.",
  backupRun: "Run this on the server to make one. If it cannot, it says why:",
  backupCommand: "sudo /opt/usir/bin/backup --keep 7",
  backupDaily:
    "To make one every day, run this with the time that suits you, in the server's time zone:",
  backupDailyCommand: "sudo usir-admin upgrade --backup-daily 03:30",
  backupHint:
    "The backups are in /opt/usir/backups on the server itself, and are lost if it breaks: copy them to another machine, too, or have the server store each one in cloud storage (see “Storing them in the cloud” in “Run your own U社 server” on the U社 website). If you back up in another way, such as with snapshots of your provider, set governance.backup_days to 0 on the “Settings” page to hear no more about backups.",
  copy: (time: string) => `The last one in the cloud storage was made ${time}.`,
  copyNever: "None has gone to the cloud storage yet.",
  copyLate: "No backup went to the cloud storage for days.",
  copyWhy:
    "The backups are made, but they are only on the server itself. If it breaks, only what is in the cloud storage can be brought back.",
  copyRun: "Run this on the server, and it says why:",
  copyCommand: "sudo /opt/usir/bin/backup --copy-check",
  copyChange:
    "Often the key has expired, or there is a bill to pay. To change the key, write the new one to a file and run:",
  copyChangeCommand:
    "sudo usir-admin upgrade --backup-copy-key-id <key ID> --backup-copy-secret-file <file>",
  copyAgain:
    "Once that is put right, the next backup takes those of the last days along. To have that now, make one:",
  copyAgainCommand: "sudo /opt/usir/bin/backup",
} as const;

/**
 * The codes by email and SMS (condition.tsx). What to do when none go out by SMS is also in the
 * letter to the operator (condition_email.en.txt). That no email goes out is only here.
 */
export const CODES_TEXT = {
  title: "Codes",
  hint: "When three in a row do not go out, the top of this page says so. About text messages, the server also writes to the email address given at the installation. It counts from when the server last started.",
  mail: (how: string) => `Email: ${how}`,
  sms: (how: string) => `Text messages: ${how}`,
  mailWorks: (time: string) =>
    `the server tries once an hour. At ${time} it could connect and sign in to the mail server.`,
  mailUntried: "not tried since the server started. It tries within the hour.",
  smsWorks: (time: string) => `the last one went out ${time}.`,
  smsUntried: "none sent since the server started.",
  smsDay: (used: number, budget: number) =>
    `${used} used today (UTC), of at most ${budget} in a day.`,
  smsOff: "the setting auth.sms_daily_budget is 0, so none are sent.",
  failure: (since: string, count: number) =>
    count === 1 ? `one failed ${since}.` : `${count} in a row have failed since ${since}.`,
  refused: (count: number) =>
    `The last ${count} recipients were all refused; most often these are mistyped. If others say that they get none either, check how the server is set up to send.`,
  mailSteps: {
    connect: (detail: string) => `The mail server cannot be reached (${detail}).`,
    login: (detail: string) =>
      `The mail server does not let this server sign in (${detail}). Often the password is wrong or has expired.`,
    sender: (detail: string) =>
      `The mail server does not let it send in the name of this sender (${detail}).`,
    message: (detail: string) => `The mail server did not take the email (${detail}).`,
  },
  smsSteps: {
    connect: (detail: string) => `The SMS gateway cannot be reached (${detail}).`,
    message: (detail: string) => `The SMS gateway did not take it and answered ${detail}.`,
  },
  mailFailing: "No codes go out by email.",
  mailFailingWhy:
    "Nobody can sign in or register with an email address now. And if something else needs you, the server cannot write to you about it.",
  mailRun:
    "If you used the installer, run the self-check on the server. It tries again at once and says which step fails:",
  mailCommand: "sudo /opt/usir/bin/selfcheck",
  mailChange: "If there is a new password, write it to a file and run:",
  mailChangeCommand: "sudo usir-admin upgrade --smtp-password-file <file>",
  mailTry: "Then send an email to an address of your own to see that it works:",
  mailTryCommand: "usir-admin test-email <address>",
  smsFailing: "No codes go out as text messages.",
  smsFailingWhy: "Nobody can sign in or register with a phone number now.",
  smsRun:
    "First see whether you have run out of credit with the SMS provider, and then whether the address and the token of the gateway are right. To change them, write the token to a file and run this on the server:",
  smsCommand: "sudo usir-admin upgrade --sms-url <URL> --sms-token-file <file>",
  smsHint:
    "Then try to sign in with a phone number yourself. Once codes go out again, this notice goes away.",
  smsSpent: "The codes by text message are used up.",
  smsSpentWhy: (budget: number) =>
    `At most ${budget} go out in a day. Nobody can sign in or register with a phone number until the count starts again at 0:00 UTC.`,
  smsSpentHow:
    "If you do not usually have so many sign-ins, somebody is probably making your server send text messages, and you pay for each one: raise auth.pow_difficulty_phone by 2 on the “Settings” page, and a phone has to work 4 times as long for a code, which slows them down. If it really was that many people, raise auth.sms_daily_budget.",
} as const;

/** Whether the server gets the keys with which it checks who logs in with Google or Apple
 * (condition.tsx). What to do is also in the letter to the operator
 * (usir_synapse/governance/texts/condition_email.en.txt). */
export const OIDC_TEXT = {
  title: "Sign-in with Google and Apple",
  hint: "When somebody signs in with such an account, the server checks it with keys that Google or Apple publishes, and fetches these once an hour. When three tries in a row fail, the top of this page says so, and the server writes to the email address given at the installation. It counts from when the server last started.",
  line: (provider: string, how: string) => `${provider}: ${how}`,
  works: (time: string) => `the server last got the keys ${time}.`,
  untried: "keys not fetched since the server started. It does so within the hour.",
  steps: {
    connect: (host: string, detail: string) => `${host} cannot be reached (${detail}).`,
    message: (host: string, detail: string) =>
      `${host} answered with something else than keys (${detail}).`,
  },
  until: (provider: string, time: string) =>
    `The keys that it got before serve until ${time} at the latest. After that, nobody can sign in or register with ${provider}.`,
  none: (provider: string) => `Nobody can sign in or register with ${provider} now.`,
  failing: "The server cannot get the keys for sign-in with Google or Apple.",
  failingWhy:
    "When somebody signs in with such an account, it checks that with keys that Google or Apple publishes.",
  run: "Wait a little first: they may have a fault there. The server tries again every hour, and once it gets the keys, this notice goes away. If it never does, the network that the server is in probably does not reach them, or a firewall is in the way. When you have fixed that, run the self-check, which connects at once:",
  command: "sudo /opt/usir/bin/selfcheck",
  off: "If they stay out of reach, turn this kind of sign-in off, so that nobody tries in vain. Those who have registered that way stay signed in on the phone they use, but cannot change phones or delete their account until it is on again. This is for Google; for Apple, use --apple-client-ids:",
  offCommand: 'sudo usir-admin upgrade --google-client-ids ""',
} as const;

/** Whether the phones hear of new messages (condition.tsx). What to do is also in the letter to
 * the operator (usir_synapse/governance/texts/condition_email.en.txt). The names of the app are
 * those of app/lib/features/me/l10n/me_en.arb. */
export const PUSH_TEXT = {
  title: "Notifications on the phones",
  hint: (gateway: string, ours: boolean) =>
    `When there is a new message, the server asks the push gateway ${gateway} to wake the phone, and the gateway asks Apple, Google or another push service. When nothing goes out for ${ours ? "an hour" : "a day"}, the top of this page says so, and the server writes to the email address given at the installation.`,
  kinds: {
    ios: "iPhones",
    android: "Android phones that Google wakes",
    unifiedpush: "Android phones with UnifiedPush",
  } as Readonly<Record<string, string>>,
  line: (phones: string, people: number, how: string) =>
    `${phones} (${people === 1 ? "1 person" : `${people} people`}): ${how}`,
  works: (time: string) => `the last one went out ${time}.`,
  untried: "none has gone out yet.",
  waiting: (time: string, people: number) =>
    `nothing has gone out since ${time}. People waiting: ${people}.`,
  answers: {
    silent: (detail: string) => `This server cannot reach the push gateway (${detail}).`,
    not_gateway: (detail: string) => `What answers there is not the push gateway (${detail}).`,
    broken: (detail: string) => `The push gateway has a fault of its own (${detail}).`,
    unknown_app: () => "The push gateway does not know this app.",
    taken: () => "The push gateway can be reached, but does not get them out.",
  },
  failing: "No notifications reach the phones.",
  failingWhy: (gateway: string) =>
    `When there is a new message, the server asks the push gateway ${gateway} to wake the phone, and the gateway asks Apple, Google or another push service. Nothing wakes the phones below now, and the people who use them see new messages only once they open the app.`,
  ours: "The push gateway is on this server. Run the self-check first, which says whether it can be reached, and then look at the gateway's log, which has what Apple and Google answer:",
  command: "sudo /opt/usir/bin/selfcheck",
  logCommand: "sudo docker compose -f /opt/usir/compose.yaml logs --tail 50 push",
  tell: "You can tell everybody with an announcement, on the “Announcements” page: until it works again, they have to open the app to see new messages. On Android, they can also open “Notifications” under “Me” and choose “The app stays connected”.",
} as const;

/** Whether what is written here arrives at other servers, and whether the relay and the
 * community directory answer (connections.tsx). What to do is also in the letter to the operator
 * (usir_synapse/governance/texts/condition_email.en.txt), with the names of its button and of
 * the page about blocked servers. The names of the app are those of
 * app/lib/features/messages/l10n/messages_en.arb. */
export const CONNECTIONS_TEXT = {
  title: "Connections",
  hint: "When nothing arrives at any other server for a day, the relay does not answer for an hour, or the community directory does not for a day (an hour if it is on this server), the top of this page says so, and the server writes to the email address given at the installation. If it arrives at others and only one or two cannot be reached, these have probably stopped themselves. Once they are back, what waits is sent by itself.",
  servers: (how: string) => `Other servers: ${how}`,
  noneWaiting: "none is out of reach.",
  waiting: (count: number) =>
    count === 1
      ? "1 cannot be reached, and what is for it waits here."
      : `${count} cannot be reached, and what is for them waits here.`,
  arrived: (time: string) => `The last message that arrived was written ${time}.`,
  nothingArrived: "Nothing has ever arrived.",
  which: "Which ones",
  server: (name: string, since: string, next: string) =>
    `${name}: nothing has arrived since ${since}; the next try is ${next}.`,
  more: (count: number) => `${count} more.`,
  retry: "Try again now",
  trying: (count: number) =>
    count === 0
      ? "They are all being tried already. Those that are reached leave this list in a few seconds."
      : `Trying ${count} again. Those that are reached leave this list in a few seconds.`,
  relay: (how: string) => `Relay: ${how}`,
  relayUntried: "not asked since the server started.",
  relaySteps: {
    connect: (detail: string) => `It does not answer (${detail}).`,
    reports: (detail: string) =>
      `It works as usual, but does not report how much it relays (${detail}), so the daily limit of each account has no effect.`,
  },
  directory: (host: string, how: string) => `Community directory ${host}: ${how}`,
  directoryUntried: "not asked since the server started.",
  directorySteps: {
    connect: (detail: string) => `It cannot be reached (${detail}).`,
    message: (detail: string) => `What answers there is not what the directory says (${detail}).`,
  },
  answered: (time: string) => `it last answered ${time}.`,
  command: "sudo /opt/usir/bin/selfcheck",
  serversFailing: "Nothing arrives at any other server.",
  serversFailingWhy:
    "People there do not see what is written here, and people here cannot join communities there. Between the people of this server, everything works as usual.",
  serversRun:
    "Usually the network that the server is in lets nothing out, the firewall does not let outgoing TCP 443 and 8448 through, or names cannot be resolved. If only one or two cannot be reached, they may also have stopped themselves. Run the self-check on the server to tell which it is, for it tries to reach a few places outside:",
  serversHint:
    "If it reaches them all, open the domain of one on the list in the browser of your own computer: if that cannot connect either, that server itself has stopped, and what waits for it is sent by itself once it is back. Block one that will not come back on the “Blocked servers” page, and it no longer counts.",
  serversAgain:
    "Once that is put right, the server tries all of them again within an hour, and what waits is sent by itself. If you do not want to wait:",
  relayFailing: "The relay does not answer.",
  relayWhy:
    "Private chats go through it when two phones cannot reach each other, or when somebody has turned on “Hide IP”. Now these can only go through the server, and where somebody has turned on “Never through the server”, the messages wait on the phone.",
  relayUncounted: "The relay does not report how much it relays.",
  relayUncountedWhy:
    "Nothing stops somebody who uses it far more than the others, and you pay for the traffic.",
  relayRun:
    "Run the self-check on the server, which looks whether the relay can be reached and whether its traffic is counted:",
  relayRestart:
    "If either fails, start the relay and its statistics again. Private chats that go through it are cut off, and the phones connect again by themselves:",
  relayCommand: "sudo docker compose -f /opt/usir/compose.yaml restart turn-stats turn",
  directoryFailing: "The community directory cannot be reached.",
  directoryWhy:
    "Nobody can find public communities by searching in the app now, and what a listed community on this server changes does not get to the directory. Links, QR codes and invitations work as usual.",
  directoryOurs:
    "The directory is on this server. Run the self-check first, which says whether it can be reached, and then look at the logs of the directory and its database:",
  directoryLogCommand:
    "sudo docker compose -f /opt/usir/compose.yaml logs --tail 50 directory directory-db",
  directoryOff:
    "If you do not want a directory any more, run this on the server, and it no longer asks it. Then nobody finds public communities by searching in the app:",
  directoryOffCommand: 'sudo usir-admin upgrade --directory-url ""',
} as const;

/** Who is logged in to the backend, and the end of every login (logins.tsx). */
export const LOGINS_TEXT = {
  title: "Signed in to the console",
  line: (actor: string, from: string, until: string) =>
    `${actor}: signed in ${from}, until ${until}`,
  own: " (the one you are using)",
  hint: "The name is the one written when the sign-in link was issued. So when somebody else opened your link first, your name shows here, too. Those that are over are in the governance log. If only one of them belongs to none of you, end every sign-in.",
  end: "End every sign-in",
  warning:
    "Everybody is signed out of the console at once, you too, because yours may be just the one that somebody else has. The sign-in links issued before are void. Users stay signed in. To come back, issue a new link on the server: usir-admin link --name <your name>.",
  confirm: "End them all",
} as const;

/**
 * The version of the server (update-notice.tsx). The steps and the address are those of
 * the letter it sends its operator (usir_synapse/auth/texts/update_email.en.txt).
 */
export const UPDATE_TEXT = {
  missing: "This server lacks a security update.",
  missingWhy: (own: number, newest: number, date: string) =>
    `Version ${own} is installed, and version ${newest} (${date}) is the newest. How the hole works is public, so until you upgrade, others may use it to attack this server. Upgrade today.`,
  how: "How to upgrade",
  run: "Log in to the server and run:",
  command: "sudo usir-admin upgrade",
  runHint:
    "It makes a backup before it upgrades. Data and settings stay as they are, and the service is down for less than a minute. Reload this page after the upgrade, and this notice is gone.",
  releases: "What each version changes (in Chinese)",
  releasesUrl: "https://github.com/wmqfl861/usir/blob/main/server/deploy/RELEASES.md",
  title: "Version of the server",
  installed: (release: number, date: string) => `Version ${release} (${date}) is installed.`,
  insecure: "It lacks a security update, see the notice at the top of the page.",
  newer: (release: number, date: string) =>
    `There is a newer one, version ${release} (${date}). It is no security update; upgrade when you have the time.`,
  newest: (time: string) => `There is no newer one; last looked ${time}.`,
  unknown:
    "It is not known yet which one is the newest. The first look is about an hour after the installation. If this stays for long, the server most likely cannot reach GitHub; then keep an eye on new versions yourself.",
  stale: (time: string) =>
    `There was no answer since ${time}; most likely the server cannot reach GitHub. There may have been a security update since, so keep an eye on new versions yourself.`,
  unwatched:
    "This server does not look for new versions, so nothing here tells you when there is a security update; keep an eye on new versions yourself. To have it look once a day, run on the server: sudo usir-admin upgrade --update-check yes.",
} as const;

/** How users reach the operator (contact-page.tsx), on its page and on the overview. */
export const CONTACT_TEXT = {
  title: "Contact",
  hint: "The app sends people to the operator of this server when their account is suspended, their community is being closed, a message of theirs was deleted, or they forgot their login passphrase. Leave an email address or a web page here, and the app shows it there, and in “Me” under “About the server”. The operators of other servers can look it up, too.",
  isPublic:
    "It is public. Even somebody who is not signed in can read it, because those who look for you may be the ones who cannot get in. So do not use the address that you use for yourself. The app says that it comes from the operator; it can be copied there, but not opened.",
  email: "Email address",
  page: "Web page (a page of your website, or the link of a group)",
  save: "Save",
  saved: "Saved. The app shows it in a few minutes.",
  removed: "Removed. When the app sends people to you, it cannot say how to reach you.",
  problems: {
    email: "This is not an email address. Write one like name@example.org, and only one.",
    page: "This is not the address of a page, or it does not start with https://.",
  },
  none: "Nothing is left here. When the app sends people to you, it cannot say how to reach you.",
  atEmail: (email: string) => `Email address: ${email}`,
  atPage: (page: string) => `Web page: ${page}`,
  write: "Write it",
  change: "Change it",
} as const;

export const ANNOUNCEMENT_TEXT = {
  hint: "An announcement shows in every app of this server. The server cannot send its users an email or a text message, so things like an end of the service or a time when it is down belong here, in advance. Announcements are public: people can read them without signing in. The title and the text show as plain text, with their line breaks.",
  publish: "Publish an announcement",
  list: "Announcements there are now",
  titleLabel: "Title (optional, at most 200 characters)",
  bodyLabel: "Text (at most 10000 characters)",
  langLabel: "Language",
  publishNow: "Publish",
  save: "Save",
  edit: "Edit",
  takeDown: "Take down",
  takeDownHint:
    "The app no longer shows this announcement then; an app that has shown it already may keep it.",
  changeHint: "Once you save it, the app shows it again as a new announcement.",
  untitled: "(no title)",
  noBody: "Write the text of the announcement.",
  written: (n: number) => count(n, "character"),
  updatedAt: (time: string) => `updated ${time}`,
  usage: (n: number, kb: string) =>
    `${count(n, "announcement")}, about ${kb} KB; at most 10, and at most 64 KB together.`,
  full: "There can be at most 10 announcements, and at most 64 KB together (as the app downloads them). First take another one down, or make it shorter.",
  gone: "This announcement is not there any more; another operator may have taken it down. Reload.",
} as const;

/** The languages the form offers; an announcement in another one keeps its tag. */
export const LANG_LABELS: Readonly<Record<string, string>> = {
  "": "Any language",
  zh: "中文",
  en: "English",
};

export const LOG_TEXT = {
  hint: "Every change made in the console and with usir-admin, every look at the evidence of a report, and each time somebody signed in or out, the newest first. The commands of usir-admin sign in as well, by default as cli. Only the operators of this server see this log. It is kept for good, and nobody can change it or delete from it here.",
  kind: "Kind",
  when: (time: string, actor: string) => `${time} · ${actor}`,
  newValue: (value: string) => `New value: ${value}`,
  invite: (group: string) => `Invite code that starts with ${group}`,
  directorySession: (id: string) => `Session ${id} in the directory's own log`,
  login: (id: string) => `Sign-in ${id}`,
  tunable: (label: string, key: string) => `${label} (${key})`,
  sessions: (others: string) =>
    others === "0"
      ? "Nobody else was signed in"
      : `${others} other ${others === "1" ? "sign-in" : "sign-ins"}`,
  onlyTarget: (target: string) => `Only what was done to ${target}.`,
} as const;

/** The kinds of the governance log to choose from: an action's name up to its dot. */
export const ACTION_KINDS: Readonly<Record<string, string>> = {
  report: "Reports",
  account: "Accounts",
  community: "Communities",
  media: "Files",
  server: "Blocked servers",
  announcement: "Announcements",
  contact: "Contact",
  invite: "Invite codes",
  config: "Settings",
  directory: "Directory",
  session: "Sign-ins to the console",
};

/** Every action that admin-governance.yaml names; one it does not is shown by its name. */
export const ACTION_LABELS: Readonly<Record<string, string>> = {
  "report.view_evidence": "Looked at the evidence of a report",
  "report.resolve": "Resolved a report",
  "report.reopen": "Reopened a report",
  "report.delete_messages": "Deleted messages of a report",
  "report.note_deletion": "Changed the note on a deleted message",
  "report.tell_sender": "Told whoever wrote a message why it was deleted",
  "account.suspend": "Suspended an account",
  "account.note": "Changed the note on a suspended account",
  "account.tell": "Told an owner why the account is suspended",
  "account.unsuspend": "Restored an account",
  "account.deactivate": "Deactivated an account",
  "account.remove_login_guard": "Removed the login passphrase of an account",
  "community.close": "Closed a community",
  "community.tell": "Told an owner why the community is being closed",
  "community.reopen": "Took the closing of a community back",
  "community.block": "Blocked a community",
  "community.note": "Changed the note on a community that is blocked or being closed",
  "community.unblock": "Unblocked a community",
  "media.view": "Looked at the content of a file",
  "media.quarantine": "Quarantined a file",
  "media.unquarantine": "Released a file from quarantine",
  "media.delete": "Deleted a file",
  "server.block": "Blocked a server",
  "server.note": "Changed the note on a blocked server",
  "server.unblock": "Unblocked a server",
  "announcement.publish": "Published an announcement",
  "announcement.update": "Changed an announcement",
  "announcement.delete": "Took an announcement down",
  "contact.set": "Changed the contact",
  "directory.session": "Got access to the directory",
  "invite.create": "Issued an invite code",
  "invite.revoke": "Revoked an invite code",
  "config.set": "Changed a setting",
  "session.start": "Signed in to the console",
  "session.end": "Signed out of the console",
  "session.end_all": "Ended every sign-in to the console",
};

export const OUTCOME_LABELS = {
  no_action: "Nothing wrong was found",
  action_taken: "Dealt with (write in the note what was done)",
  invalid: "The report is false or an abuse of reports",
} as const;

export const HANDED_OVER_KINDS = {
  community_server: "The server of the community",
  peer_server: "The server of the other account",
  directory: "The directory",
} as const;

export const HANDED_OVER_STATES = {
  pending: "not picked up yet; it is told again for up to 7 days",
  picked_up: "picked up",
  refused: "not handed over: it does not take the report, or this server no longer deals with it",
  expired: "not picked up within 7 days; it is not told again",
} as const;

/** Texts that several pages use. */
export const COMMON_TEXT = {
  /** Between the things of a list, between two sentences, and around what goes with a text. */
  listGap: ", ",
  sentenceGap: " ",
  because: (text: string) => `: ${text}`,
  aside: (text: string) => ` (${text})`,
  /** Around the name that an account chose, next to its ID. */
  called: [" (called ", ")"],
  guide: (section: string) => `“${section}” in the guide to running a server`,
  loading: "Loading…",
  broken: "Something went wrong on this page, so it can't be shown. The other pages still work.",
  drawAgain: "Open it once more",
  noDate: "(a time that can't be right)",
  empty: "None.",
  more: "Load more",
  all: "All",
  showAll: "Show all",
  state: "State",
  reason: "Reason",
  open: "Open",
  resolved: "Resolved",
  noteLabel:
    "Note (only operators see it; at most 1000 characters; no names, numbers or email addresses)",
  confirm: "Save",
  cancel: "Cancel",
  reload: "Reload",
  resolve: "Resolve",
  reopen: "Reopen",
  note: (note: string) => `Note: ${note}`,
  comment: "The reporter wrote: ",
  evidence: (n: number) => `${count(n, "piece")} of evidence`,
  checkedHere: "checked by this server",
  said: (server: string, result: string) => `${server} says: ${result}`,
  notCheckedHere: "not checked by this server",
  directoryCannotCheck: "the directory cannot check it",
  noEvidence: "There is no evidence with it.",
  fromReported: "from the reported account",
  fromReporter: "from the reporter",
  directHint: "Of a picture, a voice message or a file, the report has only the name.",
  /** The ID of the edited message follows. */
  editOf: "This is an edit; what stands below is the text after it. It changes ",
  wholeContent: "Whole content",
  tooLong: "The text is too long.",
  codepoint:
    "The character here does not show, or turns the direction of the text, or is easily taken for another one, so its number stands here instead.",
} as const;

export const DIRECTORY_TEXT = {
  ...COMMON_TEXT,
  group: "Directory",
  checking: "Checking whether this server manages the directory…",
  status: "State",
  remove: "Take off",
  restore: "Restore",
  approve: "Approve",
  editNote: "Edit the note",
  /** Of one that is off already. */
  editRemoval: "Edit the reason and the note",
  heard: (time: string) => `The community's server fetched this ${time}, so the owner can see it.`,
  notHeard:
    "The community's server has not fetched this yet, which it does within a day. A server of a version that is too old does not: the owner there only sees that the community was taken off.",
  removeCommunity: "Take this community off",
  reviewReason: (word: string) => `It has the keyword: ${word}`,
  lastError: (word: string) => `Reason: ${word}`,
  approved: "What it says now is approved",
  /** The community's own server states it; the directory has nothing to check it by. */
  members: (n: number) => `says it has ${count(n, "member")}`,
  since: (time: string) => `since ${time}`,
  submitted: (time: string) => `submitted ${time}`,
  received: (from: string, time: string) => `received ${time} from ${from}`,
  reported: (time: string) => `reported ${time}`,
  noListing: "The directory does not have this community any more.",
  rejectedHint:
    "The server of this community is among the refused servers. You can deal with the community once you take the server off that page.",
  serverHint:
    "From a refused server the directory takes neither communities nor the reports that it hands over. spam.example stands for this server on every port, *.spam.example for every server name below it, but not for spam.example itself.",
  keywordHint:
    "One way of writing a word is enough: letter case, full or half width, and spaces or punctuation in between make no difference, nor does traditional or simplified Chinese. A new keyword is also looked for in the communities that are listed already.",
  add: "Add",
  delete: "Delete",
  save: "Save",
  saved: "Saved.",
  serverPlaceholder: "spam.example or *.spam.example, each on a line of its own",
  keywordPlaceholder:
    "Keyword: a community that has it in its name, description or tags goes to review. Several go on a line each",
  badServer: "This is not a server name. Leave the port out: spam.example or *.spam.example.",
  badKeyword: "A keyword cannot be empty, and has at most 255 characters.",
  badLine: "Nothing was added, as one of the lines is wrong:",
  duplicate: "It is there already.",
  categoriesVersion: (v: number) => `Version ${v} now`,
  categoryKey:
    "Key (starts with a small letter; only small letters, digits and _; at most 32; do not change one that was used)",
  categoryZh: "Name in Chinese",
  categoryEn: "Name in English",
  badCategory:
    "Every category needs a key that no other has, and a name in Chinese and in English, neither empty nor longer than 64 characters.",
  categoriesHint:
    "When you delete a category, the communities that use it stay in the directory. Never change a key that was used: the app and the servers remember a category by its key.",
  categoriesReload:
    "After that, these are the categories as they are now, and you make your changes again.",
  findLabel: "Name, server name or space ID",
  find: "Find",
  onlyFound: (text: string) =>
    `Only those that have “${text}” in their name, or as their server name or space ID.`,
  noMatch: "The directory has no such community.",
  history: "What was done to it",
  communityHistory: "What was done to this community",
  reportHistory: "What was done to this report",
  refuse: (server: string) => `Refuse the server ${server}`,
  onlyReport: (id: string) => `Only the report ${id}.`,
  reportGone:
    "The directory does not have this report any more. Resolved ones are deleted after some time.",
  noDirectory:
    "This server's console does not manage the directory. Only that of the official server has these pages.",
  unreachable:
    "The directory cannot be reached. The network may be down, the address of the directory in the configuration of the module (directory_console_url) may be wrong, or the origins in the section [admin] of the directory's configuration may lack the address of this console.",
  refused:
    "The directory does not take the assertions that this server signs. Check whether the module's assertion key goes with the section [admin] of the directory's configuration.",
  notKnown:
    "The directory does not have this community or this report; another operator may have dealt with it already. Reload.",
  badRequest: "The directory does not take this. Check what you entered.",
  changed: "It has just been changed, so nothing was done. Look at it as it is now, then decide.",
  failed: "Something went wrong in the directory. Try again later.",
} as const;

/** What operators did in the directory (directory-log.tsx). */
export const DIRECTORY_LOG_TEXT = {
  hint: "Every change that an operator makes in the directory is kept here, the newest first. It is kept for good and cannot be changed or deleted here. The directory only knows which sign-in a change came from; this page looks up in this server's governance log who signed in.",
  asking: "Looking up who…",
  failed: "Could not look up who it was; reload",
  /** For a session that this server's governance log does not have. */
  unknown: (session: string) =>
    `Nobody knows who: the governance log does not have the sign-in ${session}`,
  sameSession: "Everything from this sign-in",
  onlySession: (session: string) => `Only what came from the sign-in ${session}.`,
  report: (id: string) => `The directory's report ${id}`,
  keywords: (count: string) => `How many there were then: ${count}`,
  categories: (version: string) => `Version ${version} of the list`,
} as const;

/** Every action that directory.yaml names; one it does not is shown by its name. */
export const DIRECTORY_ACTION_LABELS: Readonly<Record<string, string>> = {
  "listing.remove": "Took a community off",
  "listing.restore": "Restored a community",
  "listing.approve": "Approved a community",
  "listing.note": "Changed the note on a community",
  "listing.tell": "Told an owner why the community was taken off",
  "report.resolve": "Resolved a report",
  "report.reopen": "Reopened a report",
  "report.note": "Changed the note on a report",
  "rejected_server.add": "Refused a server",
  "rejected_server.remove": "Stopped refusing a server",
  "keywords.set": "Changed the keywords",
  "categories.set": "Changed the categories",
};

/** The states of a community in the directory (``ListingStatus`` in directory.ts). */
export const STATUS_LABELS = {
  pending: "Waiting to be fetched",
  listed: "In the directory",
  review: "Waiting for review",
  delisted: "Off the directory (its server no longer lists it, or its details are wrong)",
  unreachable: "Off the directory, because it cannot be reached",
  removed: "Taken off by an operator",
  rejected_server: "Its server is refused",
};

/** client-governance.yaml ReportReason; unknown values show as other. */
/** As the app offers them to whoever reports, and as the rules of use on the website begin. */
export const REASON_LABELS = {
  spam: "Spam or advertising",
  scam: "Fraud",
  harassment: "Harassment or insults",
  hate: "Hatred or discrimination",
  violence: "Violence or threats",
  sexual: "Sexual content",
  minors: "Harm to minors",
  illegal: "Something else that is illegal",
  impersonation: "Posing as somebody else",
  other: "Something else",
};

/** What to look at first and what to do, by the reason of a report (advice.tsx). */
export const ADVICE_TEXT = {
  summary: (reason: string) => `“${reason}”: what to look at, what to do`,
  look: "Look at",
  act: "What to do",
  communityElsewhere: (server: string) =>
    `This community was created on ${server}, and only the operator there can close it or delete messages in it. You can block it on the page “${PAGE_TITLES.communities}” and quarantine files from it on the page “${PAGE_TITLES.media}”. If an account of yours sent the messages, you can suspend it as well.`,
  accountElsewhere: (server: string) =>
    `This account is on ${server}, and only the operator there can suspend it. What you can do is block the whole server on the page “${PAGE_TITLES.servers}”. The reporter can block the other person.`,
  privateChat:
    "You cannot delete messages in a private chat. If it is not bad enough to suspend the account, you can leave it alone: the reporter can block the other person.",
  unconfirmed:
    "None of the evidence is “Confirmed” by your server, so take it as a lead, and do not act on it alone.",
  /** In place of what to do, about a community in the directory. */
  listing: `If it is true, take the community off the directory, and say why and what has to change for it to come back. If it was created on this server, see whether the page “${PAGE_TITLES.reports}” has the same report, and deal with the account and the community there.`,
  minorsListing:
    "Once this is confirmed, take the community off at once. Tell the owner only the reason, not which messages it is about, nor whom you reported it to.",
  reasons: {
    spam: {
      look: "Whether the same thing went to many people, or to a channel again and again, and whether it was reported before.",
      act: "If it is the first time and not much, it is enough to delete the messages and say why. Suspend an account that is only there to advertise, or that goes on after that.",
    },
    scam: {
      look: "Whether it asks for money, codes or keys, and whether there are false links, investments, prizes or jobs.",
      act: `Once it is confirmed, suspend the account and do not wait for a second time: others may be falling for it right now. Close a community that is all about it. Quarantine files such as payment codes and installers on the page “${PAGE_TITLES.media}”.`,
    },
    harassment: {
      look: "Whether it went on after the other person did not want it any more, whether there are threats, and whether it gives away somebody's address, phone number or papers. There are only a few messages here, so you may not see the whole of a quarrel.",
      act: "If a message gives away somebody's address or phone number, delete it first. Suspend an account that keeps pursuing somebody or gets others to join in. A single quarrel can be left alone.",
    },
    hate: {
      look: "Whether it is about people because of their ethnicity, nationality, religion, gender, sexual orientation or a disability, and whether it is their own view or a quote that they object to.",
      act: "Delete the messages and say why. Suspend an account that goes on with it or stirs up others. Close a community that is all about it.",
    },
    violence: {
      look: "Whether it names a person, a time or a place.",
      act: "If somebody's life or safety is in danger, call the police first. Once it is confirmed, suspend an account that threatens to hurt somebody or calls for violence. Somebody who speaks of hurting themselves breaks no rule. Do not suspend them: that would cut them off from help. If you can tell where they are and it is urgent, call the emergency services or the police there.",
    },
    sexual: {
      look: `Whether anybody in it may be a minor. If there is any chance of that, deal with it as “${REASON_LABELS.minors}”.`,
      act: "Intimate pictures and videos that are shared without consent, generated ones too: quarantine the file, delete the message and suspend the account at once. For anything else, go by your own rules; often it is enough to delete the message.",
    },
    minors: {
      look: "Look only until you can tell. Do not download it, take a screenshot of it or show it to anybody: in many places, that is a crime in itself.",
      act: "Once it is confirmed, quarantine the file and suspend the account at once. If it is a community, close it and take it off the directory. Do not delete the file yet, because it is evidence. Tell them only the reason, not which messages it is about, nor whom you reported it to. In many places, the law obliges operators to report this to the police or to a special body. Once a report is resolved, the evidence is only kept for some time (the setting governance.report_retention_days), so resolve it when the case is over.",
    },
    illegal: {
      look: "Trading in drugs, guns, forged papers or personal data is mostly plain to see. With copyright or libel, the evidence does not show who is right.",
      act: "If it is plain, suspend the account, and close a community that is there for it. Somebody who says that their copyright was infringed should write to you, as the author or for them, and name the work. If you are not sure, quarantine the file first and ask a lawyer: a file can be released again, but a deleted one does not come back.",
    },
    impersonation: {
      look: "Whose name, picture or description it looks like, and whether it says that it is a joke or made by fans.",
      act: `If it poses as a friend or an operator to get money or codes, deal with it as “${REASON_LABELS.scam}”. Otherwise suspend the account and say why. A suspended account cannot change its name or picture, so if they agree to change it, restore the account first and look again after a few days.`,
    },
    other: {
      look: "What the reporter wrote, and what the evidence shows of it.",
      act: `If it spreads malware, quarantine the file and suspend the account. If your rules do not forbid it, choose “${OUTCOME_LABELS.no_action}”.`,
    },
  },
} as const;

export const EVIDENCE_LABELS = {
  verified: "Confirmed",
  failed: "The check failed",
  not_found: "Not on the server",
  unverified: "Not verified (only on the reporter's phone)",
} as const;

/** Why a check failed: ``failure`` of EvidenceResult, public-governance.yaml. */
export const FAILURE_LABELS = {
  redacted: "this message was deleted before the report",
  encrypted: "this message is encrypted, and the report does not have its key",
  not_encrypted: "the report takes this message for encrypted, but it is not",
  not_megolm: "it is encrypted in another way, which cannot be checked",
  bad_session_id: "the number of the session in the message is wrong",
  bad_signature:
    "the signature of the message is wrong: it does not come from the session that it names",
  bad_mac: "the key in the report is not that of this message",
  bad_ciphertext: "the ciphertext is incomplete and cannot be opened",
  bad_padding: "the ciphertext is incomplete and cannot be opened",
  plaintext_not_json: "what is inside is not a proper message",
  plaintext_not_event: "what is inside is not a proper message",
  other_room: "what is inside names another room",
  not_base64: "the ciphertext has the wrong form",
  message_: "the ciphertext has the wrong form",
};

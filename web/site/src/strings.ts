// SPDX-License-Identifier: AGPL-3.0-only
// The words of the pages with a script, in both languages. The pages that work with the
// app (/u, /c, /oidc) are one file each, so their script picks the language the browser
// asks for; the account deletion page is built once per language, like the ordinary
// pages, whose words are in tools/pages.ts and content/.

import type { Where } from "./where.ts";

export type Language = "zh" | "en";

/** The browser's first preference decides: Chinese of any region, otherwise English. */
export function pickLanguage(preferences: readonly string[]): Language {
  const first = preferences[0];
  return first !== undefined && /^zh\b/i.test(first) ? "zh" : "en";
}

/** The lang attribute of each language. */
export const LANG_TAG: Readonly<Record<Language, string>> = { zh: "zh-CN", en: "en" };

/** Where each language's home page is. */
export const HOME_PATH: Readonly<Record<Language, string>> = { zh: "/", en: "/en/" };

/** Where each language's download page is. */
export const DOWNLOAD_PATH: Readonly<Record<Language, string>> = {
  zh: "/download",
  en: "/en/download",
};

export interface LandingWords {
  /** Before the script has read the link, and without JavaScript. */
  linkTitle: string;
  linkText: string;
  userTitle: string;
  userText: string;
  communityTitle: string;
  communityText: string;
  invalidTitle: string;
  invalidText: string;
  /** What to do first, by what shows the page; nothing in a browser on a phone. */
  first: Readonly<Record<Exclude<Where, "browser">, string>>;
  /** On a computer, above the QR code of the link, and what that is for whoever does not see it. */
  scan: string;
  code: string;
  open: string;
  download: string;
  copy: string;
  /** In a browser on a phone, where the link need not have led to this page. */
  noApp: string;
  /** In place of it, when the app does not open. */
  stuck: string;
  /** What to do with the link once it is copied. */
  copied: string;
  copiedOnComputer: string;
  /** Above the link, when the browser does not let the page copy it. */
  copyByHand: string;
}

export interface OidcWords {
  title: string;
  text: string;
  open: string;
  emptyTitle: string;
  emptyText: string;
}

export const LANDING: Readonly<Record<Language, LandingWords>> = {
  zh: {
    linkTitle: "U社 链接",
    linkText: "这是一个 U社 的链接，要用 U社 App 打开。",
    userTitle: "U社 联系人链接",
    userText: "这是下面这个账号的链接。装好 U社 以后，用 App 打开它，就能向对方发起私聊。",
    communityTitle: "U社 社群链接",
    communityText:
      "这是下面这台服务器上的一个社群。装好 U社 以后，用 App 打开它就能查看社群的资料。",
    invalidTitle: "链接不完整",
    invalidText:
      "这个链接少了一段，或者格式不对。在聊天里点开的，回去把那条消息里的整个链接复制下来，在 U社 的“扫一扫”里点“粘贴链接”。还是不行的，请对方再发一次。",
    first: {
      wechat: "微信里打不开 U社。点右上角的 ⋯（更多），选在浏览器里打开。",
      qq: "QQ 里多半打不开 U社。点右上角的 ⋯（更多），选在浏览器里打开。",
      app: "这个网页是在别的 App 里打开的，那里多半打不开 U社。点屏幕角上的 ⋯（更多），选在浏览器里打开。",
      computer: "U社 是手机上的 App，iPhone 和安卓手机都能用。把这个链接发到手机上，在手机上打开。",
    },
    scan: "U社 是手机上的 App，iPhone 和安卓手机都能用。用手机的相机，或者用 U社 的“扫一扫”，扫下面的二维码。",
    code: "这个链接的二维码",
    open: "在 U社 里打开",
    download: "下载 U社",
    copy: "复制链接",
    noApp: "手机上装了 U社 时，这个链接会直接在 App 里打开。",
    stuck:
      "U社 没有打开？还没装的，先点“下载 U社”，装好以后回到这里再点一次。已经装了的，点“复制链接”，到 U社 里粘贴。",
    copied: "复制好了。装了 U社 的，打开它的“扫一扫”，点“粘贴链接”。",
    copiedOnComputer: "复制好了。发到自己的手机上，在那里打开。",
    copyByHand: "这里不让网页复制。长按下面的链接，自己复制下来：",
  },
  en: {
    linkTitle: "U社 link",
    linkText: "This is a U社 link, for the U社 app.",
    userTitle: "U社 contact link",
    userText:
      "This is a link to the account below. Once U社 is installed, open it in the app to start a private chat with them.",
    communityTitle: "U社 community link",
    communityText:
      "This is a community on the server below. Once U社 is installed, open it in the app to see the community.",
    invalidTitle: "Incomplete link",
    invalidText:
      "Part of this link is missing, or it is not in the right format. If you opened it in a chat, go back and copy the whole link from the message, then open “Scan a QR code” in U社 and tap “Paste a link”. If that does not help, ask for the link once more.",
    first: {
      wechat:
        "WeChat does not open U社. Tap ⋯ (More) in the top right corner and choose to open this page in your browser.",
      qq: "QQ may not open U社. Tap ⋯ (More) in the top right corner and choose to open this page in your browser.",
      app: "This page is open inside another app, which may not open U社. Tap ⋯ (More) in a corner of the screen and choose to open this page in your browser.",
      computer:
        "U社 is an app for phones, both iPhone and Android. Send this link to your phone and open it there.",
    },
    scan: "U社 is an app for phones, both iPhone and Android. Scan the code below with your phone's camera, or with “Scan a QR code” in U社.",
    code: "The QR code of this link",
    open: "Open in U社",
    download: "Get U社",
    copy: "Copy the link",
    noApp: "On a phone with U社 installed, this link opens in the app straight away.",
    stuck:
      "U社 did not open? If you do not have it yet, tap “Get U社”, then come back here and tap again. If you have it, tap “Copy the link” and paste the link in U社.",
    copied: "Copied. If you have U社, open “Scan a QR code” there and tap “Paste a link”.",
    copiedOnComputer: "Copied. Send it to your phone and open it there.",
    copyByHand: "This page may not copy here. Touch and hold the link below to copy it yourself:",
  },
};

export const OIDC: Readonly<Record<Language, OidcWords>> = {
  zh: {
    title: "回到 U社",
    text: "正在把登录结果交回 U社。如果 App 没有自动打开，请点下面的按钮。",
    open: "回到 U社",
    emptyTitle: "没有登录结果",
    emptyText: "这个页面只用于在 U社 里用第三方账号登录。请回到 App 重新登录。",
  },
  en: {
    title: "Back to U社",
    text: "Handing the login result back to U社. If the app does not open by itself, tap the button below.",
    open: "Back to U社",
    emptyTitle: "No login result",
    emptyText:
      "This page is only for logging in to U社 with a Google or Apple account. Go back to the app and log in again.",
  },
};

/**
 * The words of the account deletion page (/delete-account, /en/delete-account). The
 * page is built once per language: the build writes the fixed words into it, and its
 * script takes the rest from here, by the page's lang.
 */
export interface DeletionWords {
  title: string;
  /** What the page is, for whoever sees a link to it. */
  summary: string;
  intro: string;
  /** What deleting does, as contracts/http/client-auth.yaml (deactivate) says. */
  effects: readonly string[];
  inApp: string;
  chooseTitle: string;
  choose: string;
  method: Readonly<Record<"email" | "phone" | "google" | "apple" | "key", string>>;
  /** Shown when the build has no Google or Apple client ID: those accounts use the app. */
  noProvider: string;
  emailLabel: string;
  phoneLabel: string;
  phoneNote: string;
  send: string;
  providerText: (provider: string) => string;
  providerGo: (provider: string) => string;
  /** Inside another app, where Google lets nobody sign in. */
  googleInApp: string;
  keyText: readonly string[];
  codeLabel: string;
  verify: string;
  resend: string;
  resendIn: (seconds: number) => string;
  /** The login passphrase, asked for once the code is right. */
  guardText: string;
  guardNote: string;
  guardLabel: string;
  guardShow: string;
  guardForgotten: string;
  confirmTitle: string;
  confirmText: string;
  confirmGo: string;
  cancel: string;
  doneTitle: string;
  /**
   * After an account that was verified at Google or Apple is gone: the server keeps no
   * token of Apple's to revoke, so only its owner can take U社 off Apple's list. Apple
   * asks for exactly this (TN3194), with the address of its own instructions.
   */
  doneApple: string;
  doneAppleLink: string;
  doneAppleUrl: string;
  noScript: string;

  working: (tries: number) => string;
  sending: string;
  codeSent: (address: string) => string;
  checking: string;
  leaving: (provider: string) => string;
  returning: string;
  validUntil: (time: string) => string;
  deleting: string;
  done: (userId: string) => string;

  emailInvalid: string;
  phoneInvalid: string;
  codeFormat: string;
  methodDisabled: string;
  challengeFailed: string;
  challengeUnsupported: string;
  deliveryLimit: (wait: string) => string;
  deliveryFailed: string;
  emailRefused: string;
  phoneRefused: string;
  codeInvalid: (left: number) => string;
  codeExpired: string;
  guardMissing: string;
  guardInvalid: string;
  guardWait: (wait: string) => string;
  /** After Google or Apple the page no longer knows which of the two it was. */
  wrongAccount: Readonly<Record<"email" | "phone" | "provider", string>>;
  providerFailed: string;
  providerCancelled: string;
  callbackBroken: string;
  alreadyDeleted: string;
  tooFast: (wait: string) => string;
  ownsCommunities: (count: number, time: string) => string;
  credentialInvalid: string;
  network: string;
  unexpected: (code: string) => string;
  /** A wait of `ms`, rounded up: "30 秒", "2 minutes". */
  wait: (ms: number) => string;
}

const PROVIDER_NAMES: Readonly<Record<string, string>> = { google: "Google", apple: "Apple" };

/** Google or Apple, by its method name. */
export function providerName(method: string): string {
  return PROVIDER_NAMES[method] ?? method;
}

function roundUp(ms: number, unit: number): number {
  return Math.max(1, Math.ceil(ms / unit));
}

export const DELETION: Readonly<Record<Language, DeletionWords>> = {
  zh: {
    title: "注销账号",
    summary: "不用打开 App，在这里也能注销 U社 账号。注销以后，账号不能恢复。",
    intro: "注销以后，账号不能恢复：",
    effects: [
      "账号在所有设备上退出登录，离开所有的聊天和社群，名字和头像被清空。",
      "它发过的消息，当时在聊天里的人仍然看得到，以后加入的人看不到；其他服务器上已有的副本删不掉。",
      "账号 ID 以后不能再注册。注册时用的邮箱、手机号或者 Google、Apple 账号可以再注册，得到的是一个新的账号；账号被暂停期间注销的除外。",
      "名下还有社群时不能注销，要先在 App 里转让或者解散。",
    ],
    inApp:
      "也可以在 App 里注销：打开 U社，在“我的”里选“注销账号”。在 App 里注销时，可以选择保留还是清除手机上的聊天记录。",
    chooseTitle: "先验证是你本人",
    choose: "选你注册时用的方式：",
    method: {
      email: "邮箱",
      phone: "手机号",
      google: "Google",
      apple: "Apple",
      key: "密钥身份",
    },
    noProvider: "用 Google 或 Apple 注册的账号，请在 App 里注销。",
    emailLabel: "邮箱地址",
    phoneLabel: "手机号",
    phoneNote: "带上国家或地区代码，以 + 开头，比如中国大陆的手机号写成 +86 加 11 位号码。",
    send: "发送验证码",
    providerText: (provider) =>
      `接下来会打开 ${provider} 的登录页面。用注册 U社 时的 ${provider} 账号登录，然后会回到这一页。`,
    providerGo: (provider) => `用 ${provider} 验证`,
    googleInApp:
      "这个网页是在别的 App 里打开的，Google 不让在那里登录。先点屏幕角上的 ⋯（更多），选在浏览器里打开。",
    keyText: [
      "用密钥身份（12 个助记词或者密钥文件）注册的账号只能在 App 里注销：打开 U社，在“我的”里选“注销账号”，用这台手机上的密钥确认。",
      "这个网页不会让你输入助记词或者密钥文件。任何网页要你输入它们，都不要输入。",
    ],
    codeLabel: "验证码",
    verify: "验证",
    resend: "重新发送",
    resendIn: (seconds) => `${seconds} 秒后可以重新发送`,
    guardText: "验证码是对的。这个账号设了登录保护口令，注销也要用它。",
    guardNote:
      "要填的是在 App 里设的登录保护口令，不是助记词。任何网页要你输入助记词，都不要输入。",
    guardLabel: "登录保护口令",
    guardShow: "显示口令",
    guardForgotten:
      "忘了口令：如果还有登录着的手机，在那台手机上打开 U社，在“我的”里点“账号与备份”，用验证码换一个新的。没有的话，联系这台服务器的运营者，核实是你本人以后可以关掉它。",
    confirmTitle: "确认注销",
    confirmText: "要注销的是这个账号：",
    confirmGo: "注销这个账号",
    cancel: "不注销了",
    doneTitle: "账号已经注销",
    doneApple:
      "用 Apple 注册的，还有一步要你自己做：Apple 那边仍然记着你在 U社 用过“通过 Apple 登录”，服务器去不掉。在 iPhone 上打开“设置”，点你的名字，点“通过 Apple 登录”，选 U社，再点“删除”。",
    doneAppleLink: "Apple 的说明",
    doneAppleUrl: "https://support.apple.com/zh-cn/102571",
    noScript:
      "这个页面要用 JavaScript 和服务器核对身份。也可以在 App 里注销：打开 U社，在“我的”里选“注销账号”。",

    working: (tries) => `正在做人机验证，在你的浏览器里计算，一般几秒钟……已经算了 ${tries} 次`,
    sending: "正在发送验证码……",
    codeSent: (address) => `验证码已经发到 ${address}，10 分钟内有效。`,
    checking: "正在核对……",
    leaving: (provider) => `正在打开 ${provider} 的登录页面……`,
    returning: "正在核对 Google 或 Apple 的验证结果……",
    validUntil: (time) => `这次验证在 ${time} 之前有效，过了时间要重新验证。`,
    deleting: "正在注销……",
    done: (userId) => `${userId} 已经注销，在所有设备上都退出了登录。`,

    emailInvalid: "请填写完整的邮箱地址。",
    phoneInvalid: "请填写带国家或地区代码的手机号，以 + 开头。",
    codeFormat: "验证码是 6 位数字。",
    methodDisabled: "这台服务器没有开放这种方式。",
    challengeFailed: "人机验证没有通过，请再试一次。",
    challengeUnsupported: "这台服务器要求的人机验证，这个页面算不了。请在 App 里注销。",
    deliveryLimit: (wait) => `发送验证码的次数太多了，请 ${wait}后再试。`,
    deliveryFailed: "验证码没有发出去，请稍后再试。",
    emailRefused: "这个邮箱地址用不了，请检查一下。",
    phoneRefused: "这个号码收不到短信验证码，请检查一下。",
    codeInvalid: (left) => `验证码不对，还能再试 ${left} 次。`,
    codeExpired: "验证码已经过期或者作废了，请重新获取。",
    guardMissing: "请输入登录保护口令。",
    guardInvalid: "口令不对，请再试一次。",
    guardWait: (wait) =>
      `口令不对，错的次数太多了，要等 ${wait}才能再试，在这之前对的口令也不行。验证码 10 分钟内有效，等得更久就要重新获取。`,
    wrongAccount: {
      email: "这个邮箱在这台服务器上没有账号。",
      phone: "这个手机号在这台服务器上没有账号。",
      provider: "这个 Google 或 Apple 账号在这台服务器上没有 U社 账号。",
    },
    providerFailed: "Google 或 Apple 的验证没有通过，请重新验证。",
    providerCancelled: "没有完成 Google 或 Apple 的验证。",
    callbackBroken: "回到这一页的链接不完整，请重新验证。",
    alreadyDeleted: "这个账号已经注销了。",
    tooFast: (wait) => `请求太频繁了，请 ${wait}后再试。`,
    ownsCommunities: (count, time) =>
      `这个账号名下还有 ${count} 个社群，要先在 App 里转让或者解散。这次验证在 ${time} 之前仍然有效，处理完以后回到这里再点一次“注销这个账号”。`,
    credentialInvalid: "这次验证已经过期或者用过了，请重新验证。",
    network: "连不上服务器，请检查网络以后再试。",
    unexpected: (code) => `出了问题（${code}），请稍后再试。`,
    wait: (ms) =>
      ms < 60_000
        ? `${roundUp(ms, 1000)} 秒`
        : ms < 3_600_000
          ? `${roundUp(ms, 60_000)} 分钟`
          : `${roundUp(ms, 3_600_000)} 小时`,
  },
  en: {
    title: "Delete your account",
    summary: "Delete your U社 account here, without the app. This cannot be undone.",
    intro: "Deleting your account cannot be undone:",
    effects: [
      "The account is logged out on every device and leaves every chat and community; its name and picture are cleared.",
      "People who were in a chat when it sent a message can still see that message; people who join later cannot. Copies on other servers cannot be deleted.",
      "The account ID can never be registered again. The email address, phone number, or Google or Apple account it was registered with can register again and gets a new account, unless the account was suspended when it was deleted.",
      "An account that still owns communities cannot be deleted: hand them over or dissolve them in the app first.",
    ],
    inApp:
      "You can also delete your account in the app: open U社, go to Me and choose Delete account. In the app you can choose whether the chat history on your phone stays or goes.",
    chooseTitle: "First, show that it is you",
    choose: "Choose how you registered:",
    method: {
      email: "Email",
      phone: "Phone number",
      google: "Google",
      apple: "Apple",
      key: "Key identity",
    },
    noProvider: "If you registered with Google or Apple, delete your account in the app.",
    emailLabel: "Email address",
    phoneLabel: "Mobile number",
    phoneNote:
      "With its country or region code, starting with +: for mainland China, +86 and the 11 digits.",
    send: "Send code",
    providerText: (provider) =>
      `This opens ${provider} sign-in. Sign in with the ${provider} account you registered U社 with, and you come back to this page.`,
    providerGo: (provider) => `Verify with ${provider}`,
    googleInApp:
      "This page is open inside another app, where Google does not let people sign in. First tap ⋯ (More) in a corner of the screen and choose to open this page in your browser.",
    keyText: [
      "An account registered with a key identity (12 words or a key file) can only be deleted in the app: open U社, go to Me, choose Delete account and confirm with the key on your phone.",
      "This website never asks for your 12 words or your key file. Never enter them on any website.",
    ],
    codeLabel: "Code",
    verify: "Verify",
    resend: "Send again",
    resendIn: (seconds) => `Send again in ${seconds} s`,
    guardText:
      "The code is right. This account has a login passphrase, and deleting the account needs it too.",
    guardNote:
      "This is the login passphrase set in the app, not the 12 words of a key identity. Never enter those words on any website.",
    guardLabel: "Login passphrase",
    guardShow: "Show the passphrase",
    guardForgotten:
      "Forgot it? If a phone is still logged in, open U社 there, go to Me and Account and backup, and set a new one with a code. If none is, ask the operator of this server, who can remove it after making sure that it is you.",
    confirmTitle: "Confirm",
    confirmText: "This is the account that will be deleted:",
    confirmGo: "Delete this account",
    cancel: "Keep my account",
    doneTitle: "Account deleted",
    doneApple:
      "If you registered with Apple, one step is left that only you can take: U社 is still on Apple's list of the apps you sign in to with Apple, and the server cannot take it off. On your iPhone, open Settings, tap your name, tap Sign in with Apple, choose U社 and tap Delete.",
    doneAppleLink: "Apple's instructions",
    doneAppleUrl: "https://support.apple.com/en-us/102571",
    noScript:
      "This page needs JavaScript to check with the server that it is you. You can also delete your account in the app: open U社, go to Me and choose Delete account.",

    working: (tries) =>
      `Running the anti-spam check in your browser, usually a few seconds… ${tries} tries so far`,
    sending: "Sending the code…",
    codeSent: (address) => `We sent a code to ${address}. It is valid for 10 minutes.`,
    checking: "Checking…",
    leaving: (provider) => `Opening ${provider} sign-in…`,
    returning: "Checking the result from Google or Apple…",
    validUntil: (time) => `This verification is valid until ${time}; after that, verify again.`,
    deleting: "Deleting…",
    done: (userId) => `${userId} has been deleted and logged out on every device.`,

    emailInvalid: "Enter your full email address.",
    phoneInvalid: "Enter your mobile number with its country code, starting with +.",
    codeFormat: "The code is 6 digits.",
    methodDisabled: "This server does not offer this method.",
    challengeFailed: "The anti-spam check did not pass. Try again.",
    challengeUnsupported:
      "This page cannot run the anti-spam check this server asks for. Delete your account in the app instead.",
    deliveryLimit: (wait) => `Too many codes were sent. Try again in ${wait}.`,
    deliveryFailed: "The code could not be sent. Try again later.",
    emailRefused: "This email address cannot be used. Check it and try again.",
    phoneRefused: "This number cannot receive text messages. Check it and try again.",
    codeInvalid: (left) => `That code is not right. ${left} ${left === 1 ? "try" : "tries"} left.`,
    codeExpired: "The code has expired or can no longer be used. Get a new one.",
    guardMissing: "Enter the login passphrase.",
    guardInvalid: "That passphrase is not right. Try again.",
    guardWait: (wait) =>
      `That passphrase is not right, and there were too many wrong ones: wait ${wait} before the next try. Until then not even the right one works. The code is valid for 10 minutes; if the wait is longer, get a new code.`,
    wrongAccount: {
      email: "There is no account with this email address on this server.",
      phone: "There is no account with this phone number on this server.",
      provider: "This Google or Apple account has no U社 account on this server.",
    },
    providerFailed: "The verification with Google or Apple did not pass. Verify again.",
    providerCancelled: "The verification with Google or Apple was not completed.",
    callbackBroken: "The link back to this page is incomplete. Verify again.",
    alreadyDeleted: "This account has already been deleted.",
    tooFast: (wait) => `Too many requests. Try again in ${wait}.`,
    ownsCommunities: (count, time) =>
      `This account still owns ${count} ${count === 1 ? "community: hand it over or dissolve it" : "communities: hand them over or dissolve them"} in the app first. This verification stays valid until ${time}; come back and choose Delete this account again.`,
    credentialInvalid: "This verification has expired or was already used. Verify again.",
    network: "Cannot reach the server. Check your connection and try again.",
    unexpected: (code) => `Something went wrong (${code}). Try again later.`,
    wait: (ms) => {
      if (ms < 60_000) {
        const n = roundUp(ms, 1000);
        return `${n} ${n === 1 ? "second" : "seconds"}`;
      }
      if (ms < 3_600_000) {
        const n = roundUp(ms, 60_000);
        return `${n} ${n === 1 ? "minute" : "minutes"}`;
      }
      const n = roundUp(ms, 3_600_000);
      return `${n} ${n === 1 ? "hour" : "hours"}`;
    },
  },
};

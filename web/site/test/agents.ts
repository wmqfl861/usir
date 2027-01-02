// SPDX-License-Identifier: AGPL-3.0-only
// What browsers say about themselves, on phones, tablets and computers, and the browsers
// inside other apps: the forms of 2024 to 2026, with made-up models and numbers.

import type { Device } from "../src/where.ts";

const ANDROID = "Mozilla/5.0 (Linux; Android 14; A1 Build/UKQ1.230804.001; wv)";
const CHROMIUM = "AppleWebKit/537.36 (KHTML, like Gecko)";
const IPHONE = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X)";
const WEBKIT = "AppleWebKit/605.1.15 (KHTML, like Gecko)";

const onPhone = (userAgent: string): Device => ({ userAgent, maxTouchPoints: 5 });
const onComputer = (userAgent: string, maxTouchPoints = 0): Device => ({
  userAgent,
  maxTouchPoints,
});

export const CHROME = onPhone(
  `Mozilla/5.0 (Linux; Android 10; K) ${CHROMIUM} Chrome/130.0.0.0 Mobile Safari/537.36`,
);
export const SAFARI = onPhone(`${IPHONE} ${WEBKIT} Version/18.1 Mobile/15E148 Safari/604.1`);

export const BROWSERS: Readonly<Record<string, Device>> = {
  "Chrome on Android": CHROME,
  "Safari on an iPhone": SAFARI,
  "Chrome on an iPhone": onPhone(
    `${IPHONE} ${WEBKIT} CriOS/130.0.6723.90 Mobile/15E148 Safari/604.1`,
  ),
  "Safari on an iPad, which calls itself a Mac": onPhone(
    `Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) ${WEBKIT} Version/18.1 Safari/605.1.15`,
  ),
  "an Android tablet that asks for desktop pages": onPhone(
    `Mozilla/5.0 (X11; Linux x86_64) ${CHROMIUM} Chrome/130.0.0.0 Safari/537.36`,
  ),
  "Firefox on Android": onPhone(
    "Mozilla/5.0 (Android 14; Mobile; rv:133.0) Gecko/133.0 Firefox/133.0",
  ),
  "QQ Browser on Android": onPhone(
    `Mozilla/5.0 (Linux; U; Android 14; zh-cn; A1 Build/UKQ1) ${CHROMIUM} Version/4.0 Chrome/109.0.5414.118 MQQBrowser/14.9 Mobile Safari/537.36 COVC/046809`,
  ),
  "UC Browser on an iPhone": onPhone(
    "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X; zh-CN) AppleWebKit/537.51.1 (KHTML, like Gecko) Mobile/22B83 UCBrowser/16.5.8.2406 Mobile AliApp(TUnionSDK/0.1.20.4)",
  ),
  "the browser of HarmonyOS NEXT": onPhone(
    `Mozilla/5.0 (Phone; OpenHarmony 5.0) ${CHROMIUM} Chrome/114.0.0.0 Safari/537.36 ArkWeb/4.1.6.1 Mobile HuaweiBrowser/5.0.4.300`,
  ),
  "one that says nothing": onPhone(""),
};

export const WECHAT = onPhone(
  `${ANDROID} ${CHROMIUM} Version/4.0 Chrome/116.0.0.0 Mobile Safari/537.36 XWEB/1160117 MMWEBSDK/20240301 MMWEBID/1234 MicroMessenger/8.0.48.2580(0x28003036) WeChat/arm64 Weixin NetType/WIFI Language/zh_CN ABI/arm64`,
);
export const INSIDE_WECHAT: Readonly<Record<string, Device>> = {
  Android: WECHAT,
  "an iPhone": onPhone(
    `${IPHONE} ${WEBKIT} Mobile/15E148 MicroMessenger/8.0.49(0x18003130) NetType/WIFI Language/zh_CN`,
  ),
};

export const QQ = onPhone(
  `${IPHONE} ${WEBKIT} Mobile/15E148 QQ/9.0.35.603 V1_IPH_SQ_9.0.35_1_APP_A Pixel/1170 MiniAppEnable SimpleUISwitch/0`,
);
export const INSIDE_QQ: Readonly<Record<string, Device>> = {
  Android: onPhone(
    `${ANDROID} ${CHROMIUM} Version/4.0 Chrome/109.0.5414.86 MQQBrowser/6.2 TBS/046907 Mobile Safari/537.36 V1_AND_SQ_9.0.30_6062_YYB_D QQ/9.0.30.16330 NetType/WIFI`,
  ),
  "an iPhone": QQ,
};

export const WEIBO = onPhone(
  `${IPHONE} ${WEBKIT} Mobile/15E148 Weibo (iPhone14,5__weibo__14.11.0__iphone__os18.1)`,
);
export const INSIDE_OTHERS: Readonly<Record<string, Device>> = {
  "Weibo on an iPhone": WEIBO,
  "Alipay on Android": onPhone(
    `Mozilla/5.0 (Linux; U; Android 14; zh-CN; A1 Build/UKQ1) ${CHROMIUM} Version/4.0 Chrome/100.0.4896.58 UWS/5.10.3.0 Mobile Safari/537.36 UCBS/3.22.2.35 AliApp(AP/10.5.60.8000) AlipayClient/10.5.60.8000 Language/zh-Hans`,
  ),
  "Instagram on Android": onPhone(
    `${ANDROID} ${CHROMIUM} Version/4.0 Chrome/130.0.6723.86 Mobile Safari/537.36 Instagram 355.1.0.44.103 Android`,
  ),
  "Facebook on an iPhone": onPhone(
    `${IPHONE} ${WEBKIT} Mobile/22B83 [FBAN/FBIOS;FBAV/489.0.0.42.72;FBDV/iPhone14,5]`,
  ),
  "LINE on an iPhone": onPhone(`${IPHONE} ${WEBKIT} Mobile/15E148 Safari Line/14.18.0`),
};

export const WINDOWS = onComputer(
  `Mozilla/5.0 (Windows NT 10.0; Win64; x64) ${CHROMIUM} Chrome/130.0.0.0 Safari/537.36`,
);
export const COMPUTERS: Readonly<Record<string, Device>> = {
  "Chrome on Windows": WINDOWS,
  "one with a touch screen": { ...WINDOWS, maxTouchPoints: 10 },
  "WeChat on Windows": onComputer(
    `Mozilla/5.0 (Windows NT 10.0; Win64; x64) ${CHROMIUM} Chrome/122.0.0.0 Safari/537.36 NetType/WIFI MicroMessenger/7.0.20.1781(0x6700143B) WindowsWechat(0x63090a1b) XWEB/9129 Flue`,
  ),
  "Safari on a Mac": onComputer(
    `Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) ${WEBKIT} Version/18.1 Safari/605.1.15`,
  ),
  "Firefox on Linux": onComputer(
    "Mozilla/5.0 (X11; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0",
  ),
};

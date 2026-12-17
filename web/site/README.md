<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# 官网

U社 的官网，归 WP10。全部是静态页面，构建到 `dist/`，不需要服务器上的程序。现在有和 App 配合的三个页面、两个应用关联文件，以及首页、下载页和找不到页面时的提示；使用规则、隐私说明、封号理由和申诉、公告、自建服务器的部署文档和注销账号的网页入口接着做。

## 页面

| 地址 | 文件 | 内容 |
| --- | --- | --- |
| `/u` | `u.html` | 用户链接的跳转页 |
| `/c` | `c.html` | 社群链接的跳转页 |
| `/oidc` | `oidc.html` | 第三方登录的回调页 |
| `/`、`/en/` | `index.html`、`en/index.html` | 首页（建设中） |
| `/download`、`/en/download` | `download.html`、`en/download.html` | 下载页（还没有发布的内容） |
| 其余 | `404.html` | 找不到页面，状态码 404 |
| `/.well-known/assetlinks.json` | 同名 | Android 的应用关联，值到位后才有 |
| `/.well-known/apple-app-site-association` | 同名 | iOS 的应用关联，值到位后才有 |

普通页面每种语言一份，中文在根目录，英文在 `/en/` 下。和 App 配合的三个页面只有一份，由页面里的脚本按浏览器的首选语言显示中文或英文。

## 和 App 配合的页面

做法照 [contracts/formats/links.md](../../contracts/formats/links.md)。三个页面都只在浏览器本地读井号后面的内容，不发请求、不存东西、不打印；井号后面的内容本来也不会随请求发给官网。

- `/u` 和 `/c`：手机上装了 App 时，系统按这两个路径直接把链接交给 App，看到页面的是没装 App 或者在浏览器里打开的人。页面按 links.md 的解析顺序读链接（`src/links.ts`），和核心库对 `contracts/testvectors/links/links.json` 里 46 条网页链接的结果逐条一致；读得出的显示账号 ID 或服务器名，给出“在 U社 里打开”（同样的井号后面的内容，换成 `usir://u#`、`usir://c#`）和下载；读不出的只给下载。页面按自己的种类（`<body data-kind>`）读，不看部署在哪个主机和路径上；井号后面单独变了也重新读。
- `/oidc`：先用 `history.replaceState` 把井号后面的内容从地址栏和历史里去掉，再原样打开 `usir://oidc#<井号后面的全部内容>`；系统没有自动打开 App 时，页面上的按钮做同样的事。页面不解析这些内容，`state` 由 App 核对。

## 内容安全策略

每个页面是一个 HTML 文件，样式和脚本都写在页面里，打开页面是它唯一的一次请求。页面开头的 `<meta http-equiv="Content-Security-Policy">` 只放行页面自带的那一份样式和脚本（按 SHA-256）：

```
default-src 'none'; style-src 'sha256-…'; script-src 'sha256-…'; img-src data:;
base-uri 'none'; form-action 'none'; require-trusted-types-for 'script'; trusted-types 'none'
```

没有脚本的页面没有 `script-src`；没有 `connect-src`，所以脚本什么也连不上。页面里写不了 `frame-ancestors`，这一项由服务器的响应头给出（见下）。构建时检查内联的样式和脚本里没有 `</style`、`</script` 和 `<!--`。

## 上线

任何静态文件服务器都行，但要照 `tools/rules.ts` 的规则，`npm run serve` 和测试用的就是它：

- 地址和文件一一对应，见上表。`/u`、`/c`、`/oidc`、`/download` 这些地址直接给出对应的 `.html`，不跳转到带斜杠或带 `.html` 的地址（App 登记的是 `/u`、`/c`、`/oidc` 这三个整段路径）；`/u/`、`/u.html`、`/index` 都是 404。`/en` 和 `/en/` 都给 `en/index.html`。
- 每个响应都带：`Content-Security-Policy: frame-ancestors 'none'`、`Referrer-Policy: no-referrer`、`X-Content-Type-Options: nosniff`、`Cross-Origin-Opener-Policy: same-origin`。不要再加带 `script-src` 或 `style-src` 的策略，两份策略同时生效时页面的脚本和样式会被挡住。
- `/.well-known/` 下的两个文件按 `application/json` 给出，不跳转。
- 不设 Cookie。HTTPS 和 HSTS 由前面的 TLS 入口负责。

## 应用关联文件

`tools/well-known.ts` 从 `contracts/constants.yaml` 生成的 `web/shared/constants.ts` 读值：包名 `app_id` 现在就有；签名证书的 SHA-256 指纹和 Apple 的 Team ID 由 WP9 定下后加进去，这里读的名字是 `android_cert_sha256`（一组 `AA:BB:…` 写法的指纹，商店版和官网版的证书都放进去）和 `apple_team_id`。哪个值没有，哪个文件就不生成，免得手机去找一个还不存在的 App。

- `assetlinks.json` 只写包名和证书指纹，路径的限制在 App 的清单里（`android:path`）。
- `apple-app-site-association` 用 `components` 写 `/u`、`/c`、`/oidc` 三个整段路径，不用通配符。

## 开发

需要 `.nvmrc` 写的 Node 版本（26.15.0），工具和 `web/admin` 一样，版本也一样。

```sh
cd web/site
npm ci                # 按 package-lock.json 安装
npm run check         # tsc 类型检查（页面和 tools/ 各一遍）和 Biome
npm test              # Vitest
npm run build         # 构建到 dist/
npm run serve         # 在 http://127.0.0.1:8080/ 按上线的规则提供 dist/
npm run licenses      # 依赖的许可都要在宽松名单里（用 web/admin 的检查）
npm run format        # Biome 改格式
```

`src/` 是浏览器里运行的部分，`tools/` 是构建时运行的部分，Node 直接运行 `tools/` 下的 `.ts` 文件：

| 文件 | 内容 |
| --- | --- |
| `src/links.ts` | 读用户链接和社群链接 |
| `src/landing.ts`、`src/oidc.ts` | `/u`、`/c` 和 `/oidc` 的脚本，`src/entries/` 是它们在页面里的入口 |
| `src/strings.ts` | 这三个页面的中英文 |
| `src/styles.css` | 所有页面共用的样式 |
| `tools/pages.ts` | 页面的内容和外框、内容安全策略 |
| `tools/html.ts` | 构建 HTML 时转义插入的内容 |
| `tools/build.ts` | 用 Vite 把每个脚本打成一个函数，写出全部页面和应用关联文件 |
| `tools/rules.ts`、`tools/serve.ts` | 上线的规则，以及按这些规则在本机提供 `dist/` |
| `tools/well-known.ts` | 应用关联文件 |

## 测试

- `test/links.test.ts`：46 条网页向量，原样的和浏览器改写过的（WHATWG 网址解析会改协议和主机名的大小写、给一些字符加百分号编码）结果都和核心库一致；只认本官网的 `/u` 和 `/c`；长度按 UTF-8 字节算。
- `test/landing.test.ts`、`test/oidc.test.ts`：在 happy-dom 里用构建写出的同一份页面内容跑脚本：显示什么、给出什么链接、语言；`/oidc` 先改地址再打开 App，交还的内容和收到的一字不差，页面上看不到令牌；46 条向量逐条在页面上显示对。每个测试都把 `fetch`、`XMLHttpRequest`、`WebSocket`、`EventSource`、`sendBeacon`、图片、存储和控制台换成拒绝并记录的替身，最后检查一次都没用过。
- `test/build.test.ts`：构建出的每个页面，策略在样式和脚本之前，哈希和内联的内容一致，没有 `unsafe-*`、`'self'`、通配和网址；页面里没有 `src`、外部的 `<link>`、框架、表单、图片和事件属性，样式里没有 `@import` 和 `url()`；站内链接都指向存在的页面；只有三个和 App 配合的页面有脚本，脚本里没有发请求、存东西、打印和写 HTML 的写法。
- `test/rules.test.ts`、`test/well-known.test.ts`：地址和文件的对应、响应头、不跳转、`HEAD` 和 405；应用关联文件的内容和值的检查。
- 真的浏览器：`tests/e2e/wp10/browser/site.mjs`，见 [tests/e2e/wp10/README.md](../../tests/e2e/wp10/README.md#浏览器里的检查)。

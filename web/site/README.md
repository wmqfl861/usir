<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# 官网

U社 的官网，归 WP10。全部是静态页面，构建到 `dist/`，不需要服务器上的程序。正式的官网和官方服务器装在一起，见“上线”。现在有和 App 配合的三个页面、注销账号的网页入口、两个应用关联文件、首页、下载页、七个文字页（帮助和联系、公告、使用规则、隐私说明、封号的理由和申诉、儿童安全标准、自建服务器的部署文档）和找不到页面时的提示。

## 页面

| 地址 | 文件 | 内容 |
| --- | --- | --- |
| `/u` | `u.html` | 用户链接的跳转页 |
| `/c` | `c.html` | 社群链接的跳转页 |
| `/oidc` | `oidc.html` | 第三方登录的回调页 |
| `/`、`/en/` | `index.html`、`en/index.html` | 首页：U社 是什么，下载的按钮和一张图；App 的四个页面；下面一节一块，写建群、私密、没有后顾之忧和自建服务器 |
| `/download`、`/en/download` | `download.html`、`en/download.html` | 下载页（见“下载页”） |
| `/help`、`/en/help` | `help.html` 等 | 帮助和联系：常见的问题，写信给谁。App Store 的支持网址填它，不能变 |
| `/announcements`、`/en/announcements` | `announcements.html` 等 | 公告 |
| `/rules`、`/en/rules` | `rules.html` 等 | 使用规则 |
| `/privacy`、`/en/privacy` | `privacy.html` 等 | 隐私说明。英文页的标题是 Privacy policy，应用商店认这个名字 |
| `/appeals`、`/en/appeals` | `appeals.html` 等 | 封号的理由和申诉 |
| `/child-safety`、`/en/child-safety` | `child-safety.html` 等 | 儿童安全标准。这个地址要填进 Google Play 的后台，不能变 |
| `/self-host`、`/en/self-host` | `self-host.html` 等 | 自建服务器的部署文档 |
| `/delete-account`、`/en/delete-account` | `delete-account.html` 等 | 注销账号的网页入口 |
| `/android/release.json` | 同名 | 带签名的安卓版本清单，发布以后才有 |
| `/android/usir-<版本名>.apk` | 同名 | 安卓安装包，发布以后才有 |
| `/preview.png` | 同名 | 别人在聊天里看到官网的链接时，旁边的那张图（见“链接的预览”） |
| 其余 | `404.html` | 找不到页面，状态码 404 |
| `/.well-known/assetlinks.json` | 同名 | Android 的应用关联，值到位后才有 |
| `/.well-known/apple-app-site-association` | 同名 | iOS 的应用关联，值到位后才有 |

普通页面每种语言一份，中文在根目录，英文在 `/en/` 下，页头的语言链接打开另一种语言的同一页，页脚列出全部文字页和注销账号的页面，最后是源代码的地址（`tools/pages.ts` 的 `SOURCE`，和安装脚本取代码的是同一处）。和 App 配合的三个页面只有一份，由页面里的脚本按浏览器的首选语言显示中文或英文。

## 文字页

帮助和联系、公告、使用规则、隐私说明、封号的理由和申诉、儿童安全标准、自建服务器的部署文档这七页的文字在 `content/zh/` 和 `content/en/` 下，每页一个 Markdown 文件，构建时由 `tools/markdown.ts` 转成 HTML，套上页头和页脚。首页的文字也在这里（`home.md`），页面把第一个小节以前的放在最上面，加上去下载页的按钮和图，`{#look}` 的一节占满一行，其余的小节各占一块，页脚不列它。改文字只要改这些文件，合并以后在官方服务器上换上去（见“上线”）。

- 只认 Markdown 的一小部分：开头一行 `# 标题`；`## 小节 {#id}`（`id` 必须写，用小写字母、数字和连字符）和 `### 小小节`；段落；`-` 和 `1.` 的列表，列表项的后续行缩进到它的文字处；`>` 引文；`` ``` `` 代码块；表格；`` `代码` ``、`**加粗**` 和链接。写了别的就构建失败，并指出文件和行号，不会悄悄显示成别的样子。段落里换行时，两边都是拉丁字母才变成空格，挨着中文就去掉，所以中文可以随意换行。
- 链接只能指向官网自己的页面和小节：`[隐私说明](/privacy)`、`[举报会交给谁](/privacy#reports)`、`[还没有的部分](#not-yet)`，英文页指向 `/en/` 下的页面。写进去的 HTML 当作文字显示。
- 图片只有 App 的页面：`![图里有什么](名字) 图下面的一句话`，名字是 `src/pictures/<语言>/` 下面的文件名，不带后缀；连着的几行并排放，手机上左右滑。方括号里的是给看不见图的人听的，不能省。图整个写进页面里，所以文字页同样只有对自己的一次请求，内容安全策略不用改。
- 小节的 `id` 是对外的地址，App 和别的页面可以链接到某一节，改名时只改标题、不改 `id`。中英文两份的小节和 `id` 要一一对应，链接也要对应，测试会检查。
- 文件开头写了 `draft: true`（夹在两行 `---` 之间）的是草稿：页面上方注明“草稿”，并且不让搜索引擎收录。没有定的地方写成 `（待定：……）`，英文写 `(To be decided: …)`，两种语言一处对一处，只有草稿里能有：删掉 `draft` 这一行而还留着一处，就构建失败。
- 使用规则、隐私说明、封号的理由和申诉、儿童安全标准、帮助和联系五页的文字已经定稿（2026-12-24，项目方交给 WP10 定），里面写着谁负责、怎样联系的地方要另外填，见“写在文字里的事实”。没有填好以前，这五页自己就是草稿。
- 这五页照 App、服务器和后台现在的样子写，下面这些由测试对照，一边改了就提醒另一边跟着改：
  - `test/content.test.ts`：各种期限和上限和模块的默认值一样，比如私聊的消息留几天、申诉期几天、关闭的社群冻结几天；两个应用商店要看的几节都在。官方服务器改了哪个数，页面写改后的数，测试里也跟着改；
  - `test/app-words.test.ts`：App 里的名称和 App 一样，使用规则里不允许的十类就是 App 里举报的十个原因。
- 隐私说明必须如实写明的要点见 [docs/privacy/points.md](../../docs/privacy/points.md)。要点改了，正文的两种语言跟着改。
- 这五页里也有几样是官方服务器自己答应的，哪个设置都不管，比如举报 24 小时以内处理、来信处理完 90 天以后删掉、改动以前提前 30 天说明。改了哪一样，中英文、几页之间和[上线的步骤](../../docs/launch.md#上线以后)都要一起改，测试会对照。
- 公告页：新的公告加在“目前没有公告”的位置，写成 `## 标题 {#年-月-日-简称}`，下面一段写日期和内容，新的在上面，中英文都加，再上线。App 里的公告由服务器的运营者在网页后台发布（`web/admin` 的公告页），两处要各发一次。
- 自建服务器的部署文档照 WP1 的 [server/deploy/README.md](../../server/deploy/README.md) 写给部署的人看。测试检查页面里写到的安装选项都是 `server/deploy/install.sh` 有的，备份的选项都是 `backup.sh` 有的，`usir-admin` 的命令、选项和可调数值都是模块里有的，下载安装脚本的那一行和每天备份的那一行和 WP1 的说明一字不差，升级的命令和版本记录的地址和服务器发给运营者的信一字不差，最低配置和各项用多少磁盘的数字和它一样；WP1 改了这些，测试就会提醒这里跟着改。
- 两行 `::: 名字` 和 `:::` 之间的，只有这次构建知道那件事时才有，里面的 `{名字}` 换成它的值；都有哪些在 `tools/pages.ts` 的 `knownTo`。现在只有 `server-release`，都在自建服务器的一页里，没有签过名的版本时就没有这几处：“先核对安装脚本”一节，写着官方服务器装的是第几版、那一版 `install.sh` 的 SHA-256，给第一次安装的人比对用，所以要从签过名的清单里读（见“构建”）；升级时不要重新下载安装脚本的提醒；“连不上 GitHub 的服务器”一节。
- 首页的文字照需求文档的介绍和目标写：建群、私密（哪些加密、哪些不加密、服务器仍然看得到什么）、没有后顾之忧的三项首版承诺、自建服务器。项目方要改说法时直接改 `home.md`，中英文的小节要一一对应。上面的图和 Google Play 的宣传图（`docs/stores/google/banner.png`，WP9）画的是同一张；每个小节前面的小图按小节的 `id` 取，在 `src/drawings/` 下，加了新的小节没有画图也照样构建。
- 首页上 App 的四个页面（频道、公开的社群、私聊、私聊和隐私的设置）是 App 自己画出来的，和[两个商店的截图](../../docs/stores/README.md#截图图标和宣传图)是同样的几页、同一批编的人和社群。App 的这几页改了样子，或者官方服务器的名字定了（找社群的那一页印着它），运行 `tools/pictures.sh` 重画，中英文各四张，看过再提交；要装 Flutter 和 `cwebp`（Debian 和 Ubuntu 的 `webp` 包）。没有测试盯着它们旧不旧，所以[上线的第 1 步](../../docs/launch.md#第-1-步名字写进仓库)写着重画。图不能用 `publish-site --text` 换，跟着服务器的下一版到官方服务器上；给的 `home.md` 里写了那一版没有的图，官网构建不成，还是原来的。
- 加一个文字页：在 `tools/pages.ts` 的 `TEXT_PAGES` 里加上名字，再写 `content/zh/<名字>.md` 和 `content/en/<名字>.md`。

### 写在文字里的事实

以谁的名义、在哪里、联系的邮箱这些，只写在一个文件里，文字里要用的地方写 `{{名字}}`（`tools/facts.ts`）。以后换邮箱，或者从个人改成公司，只改这一个文件。

仓库里的 `content/facts.json` 每一样都写着“待定”，用到它们的页面因此都是草稿。真的那一份不放进仓库：仓库是公开的，历史抹不掉，一个人的姓名和邮箱写进去就收不回来。它由运营者放在官方服务器上，`sudo /opt/usir/bin/publish-site --facts facts.json`（见“上线”），以后每次构建都用它，备份里也有。测试看着仓库里的这一份，填了真的就不通过。

| 名字 | 填什么 |
| --- | --- |
| `operator` | 谁负责：个人的真实姓名，或者公司的全名。和两个应用商店的开发者账号一样；公司的，后面写上地址 |
| `operator_place` | 他在哪个国家或地区。规则适用那里的法律 |
| `server_place` | 官方服务器在哪个国家或地区 |
| `server_host` | 官方服务器是向哪家公司租的 |
| `backup_storage` | 官方服务器的备份另外存在哪家公司的云存储里 |
| `mail` | 联系的邮箱，五页都用它：申诉、儿童安全、请求删除、隐私和别的事。中英文一样，页面上可以点 |
| `mail_host` | 这个邮箱是哪家公司的，比如“谷歌的 Gmail” |
| `mail_sender` | 发验证码邮件的是哪家公司 |
| `sms_sender` | 发验证码短信的是哪家公司。没有的写“还没有，所以现在不能用手机号注册” |
| `rules_in_force`、`privacy_in_force` | 使用规则、隐私说明从哪天起生效，写成 `2027-02-01` |

- 每一样写成 `{ "zh": "……", "en": "…" }`，两种语言一样的写一段文字就行。只能是一行，不超过 200 个字，照原样显示，里面的符号没有别的意思。
- 少一样、多一样、邮箱或者日期写得不对，都构建失败，并指出是哪一样。
- 要多写一样事实：在 `tools/facts.ts` 的 `FACTS` 里加上名字，在 `content/facts.json` 里写上“待定”，再写进两种语言的文字。官方服务器上的那一份也要加，不然它的官网停在旧的一版。

## 下载页

App 发布以前，页面只说还没有发布。发布一个版本时，把签好的版本清单、安装包和商店里的编号交给构建（见“构建”），页面就有 App Store 和 Google Play 的链接、安装包的下载、版本、要哪一版安卓（清单里写了 `min_sdk` 才有）、更新说明和 SHA-256；哪一样没有，就说那一种手机的版本还没有。文字在 `tools/download.ts`。

清单的格式和怎样更换发布密钥见 [contracts/formats/android-release.md](../../contracts/formats/android-release.md)，由 WP9 定义。官网版的 App 按清单更新，不认签名不对的清单，也不装哈希不对的安装包，所以构建先照同样的步骤核对一遍（`tools/release.ts`、`tools/signed.ts`）：签名、每个字段、两种语言的更新说明、安装包的字节数和 SHA-256。有一样不对就构建失败，什么也不写。清单一字不改地写到 `/android/release.json`，这个地址写在每个版本的 App 里，以后不能变；安装包的 `url` 指着官网自己时，安装包一起写进 `dist/`，指着别处时要另外传上去。

页面没有脚本。去商店的链接点了才打开，页面自己不向它们发任何请求。

U社 是手机上的 App，所以在电脑上看时，最前面有这一页自己地址的二维码，用手机的相机扫了就在手机上打开。码在构建时画好写进页面（`src/qr.ts`），有鼠标、窗口又宽的才显示，由样式表判断。

## 链接的预览

把官网的链接发到聊天里，很多软件会替看的人先取一次页面，显示标题、一句话和一张图；搜索引擎在标题下面显示同一句话。这些写在页面开头的 `<meta>` 里（`tools/pages.ts` 的 `previewTags`），浏览器打开页面时不去取。

- 文字页和首页用自己的第一段，下载页和注销页的一句话在 `tools/download.ts` 和 `src/strings.ts`。所以每一页的第一段要单独读得懂。
- `/u` 和 `/c` 的写明是联系人还是社群的链接，中英文都写：替人取页面的软件不知道看的人用哪种语言，也收不到井号后面的内容，每个链接得到的都一样。
- 图是 `src/preview.png`，和 Google Play 的宣传图是同一个文件，测试看着两份一字节不差。地址写全，用 `contracts/constants.yaml` 的官网域名。
- 不写 `og:url`，也不写 `canonical`：照它们重写链接的软件会丢掉井号后面的内容，联系人和社群的链接就打不开了。

## 和 App 配合的页面

做法照 [contracts/formats/links.md](../../contracts/formats/links.md)。三个页面都只在浏览器本地读井号后面的内容，不发请求、不存东西、不打印；井号后面的内容本来也不会随请求发给官网。

- `/u` 和 `/c`：手机上装了 App 时，系统按这两个路径直接把链接交给 App，看到页面的是没装 App、自己在浏览器里打开，或者在微信这样的 App 里点开链接的人。页面按 links.md 的解析顺序读链接（`src/links.ts`：先去掉首尾的五种空白；密钥身份的用户链接有三段，最后一段是当前密钥，别的账号两段；服务器名只认小写；段首的字节序标记不丢），和核心库对 `contracts/testvectors/links/links.json` 里 65 条网页链接的结果逐条一致；读得出的显示账号 ID 或服务器名，给出“在 U社 里打开”（同样的井号后面的内容，换成 `usir://u#`、`usir://c#`）、下载和“复制链接”；读不出的写明怎样拿到整个链接，只给下载。页面按自己的种类（`<body data-kind>`）读，不看部署在哪个主机和路径上；井号后面单独变了也重新读。
- `/u` 和 `/c` 上先做什么，看页面开在哪里（`src/where.ts`，只看浏览器自己报的标识和触摸屏，不发给谁）。聊天软件用自己的网页打开别人发来的链接，微信只让名单里的几个 App 被打开，别的也多半不让：在它们里面，页面最前面写明点右上角的 ⋯、选在浏览器里打开，到了那里系统才把链接交给 App；微信里“在 U社 里打开”肯定没有用，就不放。电脑上写明 U社 是手机上的 App：社群的链接画成一个二维码，用手机的相机或者 App 的“扫一扫”扫了就到手机上；联系人的链接，请人发到手机上打开。
- 二维码由页面自己画（`src/qr.ts`，不用别人的代码），链接不发给谁；超过 412 字节画不下的，也是请人发到手机上。联系人的链接不画：App 的“当面核对”只认相机扫到的二维码，而相机分不出屏幕上是对方的手机还是一个网页（links.md 的“当面核对和迁移的页面只用相机”）。把别人发来的链接在官网上变成二维码，扫了就成了“已当面核对”。
- 网页问不到手机上装没装 App，也听不到打没打开，只看得出自己还在不在。点了“在 U社 里打开”两秒半以后页面还在的，写明下一步：没有装的先下载，装了的复制链接，到 App 里粘贴。“复制链接”用浏览器的剪贴板，没有或者不让用的换成老办法（`execCommand`），再不行就显示整个链接，请用户自己复制；复制的是官网的链接，聊天软件加在问号后面的内容不带。
- `/oidc`：先用 `history.replaceState` 把井号后面的内容从地址栏和历史里去掉，再把它原样交还 App；系统没有自动打开 App 时，页面上的按钮做同样的事。安卓上用写明包名的链接 `intent://oidc#Intent;scheme=usir;package=<app_id>;S.fragment=<再编码一次的全部内容>;end`，系统只交给这个包名的 App，别的登记了 `usir://` 的应用拿不到登录结果；别的系统没有这种链接，用 `usir://oidc#<井号后面的全部内容>`。网址里问号后面的内容一律不转交。页面不解析这些内容，`state` 由 App 核对。是不是安卓看三样（`src/oidc.ts` 的 `onAndroid`）：Chromium 报的平台，浏览器标识里的 Android，或者带触摸屏的 Linux，因为要求桌面版页面的平板只说自己是 Linux。

## 注销账号的网页入口

Google Play 要求网页上也能注销账号（需求文档 R04-16）。页面照 WP1 的接口（[contracts/http/client-auth.yaml](../../contracts/http/client-auth.yaml) 的 `reauth/start`、`reauth/verify` 和 `deactivate`）做，脚本是 `src/deletion.ts`：

1. 选注册时用的方式。邮箱和手机号：浏览器先向服务器要一道人机验证的题（`challenge`），在本地算出答案（`src/pow.ts`，Argon2id，见下），连同地址或号码交给 `reauth/start`（`purpose` 是 `deactivate`，不带账号 ID，账号由地址或号码找到），再把收到的 6 位验证码交给 `reauth/verify`。手机号要带 `+` 和国家或地区代码，页面不猜；全角字符、空格、横线和括号都可以。
   账号设了登录保护口令时，服务器在验证码对了以后答 `USIR_AUTH_LOGIN_GUARD_REQUIRED`，页面这才问口令，再把同一个验证码连同口令发一次（`login_guard`，照输入的原样，空格不去掉）；这个验证码只留在内存里，验证通过、过期或者换一种方式就清掉。口令不对时留在这一步，页面说再试一次，或者说要等多久；默认遮住，可以勾选“显示口令”。忘了口令的人只能在登录着的手机上换一个，或者找服务器的运营者关掉，页面上这样写着。
2. Google 和 Apple：`reauth/start` 给一个 32 字节的 `reauth_id`，页面用它算出二次验证的随机数（[contracts/formats/oidc-nonce.md](../../contracts/formats/oidc-nonce.md)，`src/reauth.ts`），按 [links.md](../../contracts/formats/links.md) 的网页流程打开 Google 或 Apple 的登录页（Google 另带 `prompt=select_account`，让人自己选账号）；登录后带着身份令牌回到这一页的井号后面。页面先用 `history.replaceState` 把它从地址栏和历史里去掉，再按核心库的读法读出来，交给 `reauth/verify`。页面不存东西，离开的这一会儿什么也记不住，所以 `state` 就是 `reauth_id` 本身：回来时用它核对；它只是服务器给的一次性随机数，没有用这个 `reauth_id` 算出随机数的身份令牌，拿到它也没用，凭证最后还要本人看过账号、点了确认才会用掉。
   页面开在微信这样的 App 里时（`src/where.ts`），Google 那一栏先写明到浏览器里打开：Google [不接受从别的 App 自带的网页里登录](https://developers.google.com/identity/protocols/oauth2/policies)，点过去只看到一页报错。认错了也只是多一句话，按钮还在。
3. 验证通过后，页面显示要注销的账号 ID 和这次验证的有效时间（10 分钟），本人确认后带凭证调 `deactivate`。名下还有社群时服务器拒绝（`USIR_AUTH_OWNS_COMMUNITIES`），页面说有几个社群、验证到几点仍然有效；在 App 里转让或解散以后回来再点一次就行，凭证没有用掉。
4. 密钥身份的账号只能在 App 里注销：选这一项只看到回 App 注销的指引。页面上能输入的只有邮箱、手机号、验证码和登录保护口令，没有可以输入助记词或选密钥文件的地方；问口令的那一步写明口令不是助记词，任何网站上都不要输入助记词。
5. 注销以后，用 Google 或 Apple 验证的人多看到一段：用 Apple 注册的，还要自己在 iPhone 的设置里把 U社 从“通过 Apple 登录”里删掉，后面是 Apple 的说明，这是页面上唯一指向别的网站的链接。Apple 要求没有令牌可以撤销的 App 这样告诉用户（[TN3194](https://developer.apple.com/documentation/technotes/tn3194-handling-account-deletions-and-revoking-tokens-for-sign-in-with-apple)），而服务器核对完身份令牌就不再留着它。从 Google 或 Apple 回来以后页面不知道是哪一家，所以这段话写明是说给谁的；没有配 Apple 的构建没有这一段。

这几步都不登录，所以注销的过程不产生新的设备。服务器的每种拒绝都有对应的说明（验证码错了还能试几次、发送太频繁要等多久、这个邮箱在这台服务器上没有账号等），服务器自己的 `error` 文字只供调试，不显示。没有 JavaScript 时，页面只说怎样在 App 里注销。

把什么发给谁：页面只连构建时定下的那台服务器的客户端接口（内容安全策略里唯一的 `connect-src`），发去邮箱地址或手机号、人机验证的答案、验证码和登录保护口令（账号设了才问），或者 Google、Apple 的身份令牌，再加上验证得到的凭证；请求不带 Cookie 和 Referer，不用缓存，不跟随跳转。Google 和 Apple 收到的是登录请求本身：客户端 ID、回到哪一页、随机数和 `state`。官网自己只收到打开页面的那一次请求，井号后面的内容不会发给它。页面不往存储里放东西，不打印。

人机验证：Argon2id 用 [@noble/hashes](https://github.com/paulmillr/noble-hashes)（MIT），纯 JavaScript，不用 WebAssembly，所以内容安全策略不用放宽。按 WP1 现在的默认值（8 MiB，难度 5，平均 32 次）在电脑上不到一秒，手机上要几秒；每算一次就让页面喘口气，显示算了多少次。服务器给的参数超出约定时页面不算，请人在 App 里注销；一道题算了 5 分钟还没有算出来就换一道，最多三道（服务器给 10 分钟）。题目什么时候过期写的是服务器的时间，页面不拿电脑的钟去比：钟快了十分钟的电脑，以前每一道都当成已经过期，注销不了。

上线前项目方要做的：在 Google 的网页版 OAuth 客户端里登记 `https://<官网域名>/delete-account` 和 `https://<官网域名>/en/delete-account` 两个回调地址，在 Apple 的 Services ID 里登记同样的两个 Return URL，安装官网时用 `--site-google-client-id` 和 `--site-apple-client-id` 给出这两个客户端 ID（见“上线”）。没给的那一种不出现在页面上，页面改说用它注册的账号请在 App 里注销。

## 构建

`npm run build` 从环境变量读这一份官网是为哪台服务器构建的（`tools/config.ts`），值不对就构建失败：

| 变量 | 内容 | 不填时 |
| --- | --- | --- |
| `USIR_SITE_SERVER_NAME` | 服务器名，账号 ID 的后半段，也用来算随机数 | `contracts/constants.yaml` 的官方服务器名 |
| `USIR_SITE_API` | 它的客户端接口的源（协议、主机和端口，不带路径） | `https://<服务器名>` |
| `USIR_SITE_GOOGLE_CLIENT_ID` | Google 网页版 OAuth 客户端的 ID | 页面上没有 Google |
| `USIR_SITE_GOOGLE_AUTHORIZE` | Google 的登录页 | `https://accounts.google.com/o/oauth2/v2/auth` |
| `USIR_SITE_APPLE_CLIENT_ID` | Apple 的 Services ID | 页面上没有 Apple |
| `USIR_SITE_APPLE_AUTHORIZE` | Apple 的登录页 | `https://appleid.apple.com/auth/authorize` |
| `USIR_SITE_APP_STORE_ID` | App 在 App Store 里的编号（一串数字） | 下载页说 iPhone 版还没有发布 |
| `USIR_SITE_GOOGLE_PLAY` | App 上了 Google Play 以后填 `yes`，地址由包名得出 | 下载页没有 Google Play |
| `USIR_SITE_ANDROID_RELEASE` | 一个文件：签好的安卓版本清单 | 下载页没有安装包 |
| `USIR_SITE_ANDROID_PACKAGE` | 一个文件：清单指着的安装包，和清单一起给 | 同上 |
| `USIR_SITE_SERVER_RELEASE` | 一个文件：这台服务器装着的那一版签好的清单（[格式](../../contracts/formats/server-release.md)），官方服务器上是安装脚本留下的 `signed-release.json` | 自建服务器的一页没有“先核对安装脚本”和“连不上 GitHub 的服务器”两节 |

核对安卓清单的公钥是 `contracts/constants.yaml` 的 `android_release_key`，由 WP9 在有了发布密钥以后加；核对服务器清单的是 `server_release_keys`。没有公钥时给了清单，构建失败。

地址都要是 `https`，只有本机（`127.0.0.1`、`localhost`、`[::1]`）可以用 `http`，给开发环境用。这些值放进注销页 `<body>` 的 `data-*` 属性和它的内容安全策略，脚本本身每次构建都一样。服务器要回答跨域的预检（`OPTIONS`）：Synapse 对所有路径都这样回答，不用另外配置。

## 内容安全策略

每个页面是一个 HTML 文件，样式、脚本、图标和首页的图都写在页面里，打开页面是它唯一的一次请求。首页因此有两百 KB，测试看着它不超过三百。图标是 `web/shared/icon.svg`，和后台用同一个，形状和颜色由 App 的 `app/lib/design/app_mark.dart`（WP7）定。页面开头的 `<meta http-equiv="Content-Security-Policy">` 只放行页面自带的那一份样式和脚本（按 SHA-256）：

```
default-src 'none'; style-src 'sha256-…'; script-src 'sha256-…'; img-src data:;
base-uri 'none'; form-action 'none'; require-trusted-types-for 'script'; trusted-types 'none'
```

没有脚本的页面没有 `script-src`；除了注销账号的页面都没有 `connect-src`，所以脚本什么也连不上。注销账号的页面多一项 `connect-src <服务器的接口>`，只能连那一个源。页面里写不了 `frame-ancestors`，这一项由服务器的响应头给出（见下）。构建时检查内联的样式和脚本里没有 `</style`、`</script` 和 `<!--`。

## 上线

正式的官网装在官方服务器上，`server/deploy/install.sh --site-domain <域名>` 装好它，之后用那台服务器上的 `bin/publish-site` 换文字、放 App 的新版本，怎样用见[部署说明的“官网”](../../server/deploy/README.md#官网)，为什么这样见 [ADR 0025](../../docs/adr/0025-official-website.md)。

- 页面在那台服务器上构建，用 `Dockerfile` 的镜像：Node 和网页后台的一样，里面有 `content/`、`src/`、`tools/`、从 `../shared/` 引用的几个文件，和 `package.json` 的 `dependencies`。构建要用的包放在 `dependencies`，只有检查和测试用的放在 `devDependencies`，后者不进镜像。引用了新的文件或者包，测试会提醒改 `Dockerfile` 和 `Dockerfile.dockerignore`。
- 页面由入口代理给出，规则写在 `server/deploy/ingress/website.caddy`，和 `tools/rules.ts` 是同一套：测试逐个地址对照，改一边就要改另一边。

用别的静态文件服务器也行，但要照 `tools/rules.ts` 的规则，`npm run serve` 用的就是它：

- 地址和文件一一对应，见上表。`/u`、`/c`、`/oidc`、`/download` 这些地址直接给出对应的 `.html`，不跳转到带斜杠或带 `.html` 的地址（App 登记的是 `/u`、`/c`、`/oidc` 这三个整段路径）；`/u/`、`/u.html`、`/index` 都是 404。`/en` 和 `/en/` 都给 `en/index.html`。
- 每个响应都带：`Strict-Transport-Security: max-age=31536000`、`Content-Security-Policy: frame-ancestors 'none'`、`Referrer-Policy: no-referrer`、`X-Content-Type-Options: nosniff`、`Cross-Origin-Opener-Policy: same-origin`、`Cache-Control: no-cache`（浏览器每次都来问有没有变，不会有人还看着旧的页面、App 也不会拿到旧的清单；没有变时答 304）。不要再加带 `script-src` 或 `style-src` 的策略，两份策略同时生效时页面的脚本和样式会被挡住；例外只有下一条的 `/oidc`。
- `/oidc`、`/delete-account` 和 `/en/delete-account` 的响应换成 `Cache-Control: no-store`：打开着的页面里有登录结果、邮箱地址或验证码，哪里都不留副本。`/oidc` 的 `Content-Security-Policy` 换成写全的一份（`tools/rules.ts` 的 `PAGE_HEADERS`，links.md 要求写在响应头里）：不许任何连接、表单和嵌入，只放行写在页面里的脚本和样式；页面自带的策略同时生效，再收窄到这次构建的那一份，所以这个响应头不用随构建改。
- `/.well-known/` 下的两个文件按 `application/json` 给出，不跳转。
- `/android/release.json` 按 `application/json` 给出，安装包按 `application/vnd.android.package-archive` 给出。两个一起换上去，或者先传安装包、再换清单，这样谁也不会按新的清单去下载一个还不在的文件。
- `/preview.png` 按 `image/png` 给出。
- 不设 Cookie。HTTPS 由前面的 TLS 入口负责，80 端口只转到同一个地址的 https。`Strict-Transport-Security` 让来过一次的浏览器一年内只用 HTTPS 打开官网，中途的人没有机会在 80 端口上替它回答；不带 `includeSubDomains`，这个域名下面的别的名字由各自的服务决定。

## 应用关联文件

`tools/well-known.ts` 从 `contracts/constants.yaml` 生成的 `web/shared/constants.ts` 读值：包名 `app_id` 现在就有；签名证书的 SHA-256 指纹和 Apple 的 Team ID 由 WP9 定下后加进去，这里读的名字是 `android_cert_sha256`（一组 `AA:BB:…` 写法的指纹，商店版和官网版的证书都放进去）和 `apple_team_id`。哪个值没有，哪个文件就不生成，免得手机去找一个还不存在的 App。

- `assetlinks.json` 只写包名和证书指纹，路径的限制在 App 的清单里（`android:path`）。
- `apple-app-site-association` 用 `components` 写 `/u`、`/c`、`/oidc` 三个整段路径，不用通配符。

## 开发

需要 `.nvmrc` 写的 Node 版本（26.15.0），工具和 `web/admin` 一样，版本也一样。

```sh
cd web/site
npm ci                # 按 package-lock.json 安装
npm run check         # tsc 类型检查（页面、src/ 和 tools/ 各一遍）和 Biome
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
| `src/where.ts` | 页面开在哪里：手机的浏览器、微信、QQ、别的 App，还是电脑 |
| `src/qr.ts` | 画二维码，`/c` 的脚本和下载页的构建都用 |
| `src/deletion.ts` | 注销账号的页面的脚本 |
| `src/auth-api.ts` | 注销页对服务器接口的四个调用 |
| `src/pow.ts` | 人机验证（Argon2id 的工作量证明） |
| `src/reauth.ts` | Google、Apple 二次验证的随机数、登录页地址和回来时的读法 |
| `src/strings.ts` | 有脚本的页面的中英文 |
| `src/styles.css` | 所有页面共用的样式 |
| `src/drawings/` | 首页的图，SVG，写进页面里 |
| `src/pictures/` | 首页上 App 的页面，中英文各一套，写进页面里（见“文字页”） |
| `src/preview.png` | 链接的预览图（见“链接的预览”） |
| `content/zh/`、`content/en/` | 文字页的文字（见“文字页”） |
| `content/facts.json` | 文字里写的谁负责、怎样联系（见“写在文字里的事实”） |
| `tools/pages.ts` | 页面的内容和外框、内容安全策略 |
| `tools/config.ts` | 构建的环境变量（见“构建”） |
| `tools/download.ts` | 下载页的文字和链接 |
| `tools/release.ts` | 读安卓版本清单，核对它和安装包 |
| `tools/signed.ts` | 规范 JSON 和 Ed25519 的严格核对（[contracts/formats/signing.md](../../contracts/formats/signing.md)） |
| `tools/markdown.ts` | 把文字页的 Markdown 转成 HTML |
| `tools/facts.ts` | 读 `content/facts.json`，检查有没有写错 |
| `tools/html.ts` | 构建 HTML 时转义插入的内容 |
| `tools/drawings.ts` | 把图标、首页的图和二维码放进页面 |
| `tools/pictures.ts` | 读 App 的页面的图 |
| `tools/pictures.sh` | 重画 App 的页面的图 |
| `tools/build.ts` | 用 Vite 把每个脚本打成一个函数，写出全部页面和应用关联文件 |
| `tools/rules.ts`、`tools/serve.ts` | 上线的规则，以及按这些规则在本机提供 `dist/` |
| `tools/well-known.ts` | 应用关联文件 |

## 测试

- `test/links.test.ts`：65 条网页向量，原样的和浏览器改写过的（WHATWG 网址解析会改协议和主机名的大小写、去掉首尾的空白、给一些字符加百分号编码）结果都和核心库一致；只认本官网的 `/u` 和 `/c`；长度按 UTF-8 字节算；首尾只去掉五种空白；密钥身份带当前密钥、别的账号不带；服务器名带大写的不合格；段首带字节序标记的不合格；很长的一串空白也只扫一遍。
- `test/landing.test.ts`、`test/oidc.test.ts`：在 happy-dom 里用构建写出的同一份页面内容跑脚本：显示什么、给出什么链接、语言；`/oidc` 先改地址再打开 App，交还的内容和收到的一字不差，页面上看不到令牌；65 条向量逐条在页面上显示对；开在手机的浏览器、微信、QQ、别的 App 和电脑上，先写什么、给哪几个按钮；点了打开 App 的按钮以后页面还在、不在各写什么；复制链接的三种办法；浏览器是英文的，页面上没有一个汉字。每个测试都把 `fetch`、`XMLHttpRequest`、`WebSocket`、`EventSource`、`sendBeacon`、图片、存储和控制台换成拒绝并记录的替身，最后检查一次都没用过。
- `test/where.test.ts`：各家浏览器和 App 里的网页报的标识（`test/agents.ts`），认出来是开在哪里。
- `test/qr.test.ts`：每一种大小的二维码，装满的和刚好要这么大的，都由测试自己的读码程序（`test/qr-reader.ts`，照标准里的表写，不用画的那一边的代码）从画出来的图读回原文；错一格就不认，读码程序自己也这样试过；有一个和别的程序画的逐格一样。`landing.test.ts` 和 `download.test.ts` 用它读页面上的二维码。
- `test/build.test.ts`：构建出的每个页面，策略在样式和脚本之前，哈希和内联的内容一致，没有 `unsafe-*`、`'self'`、通配和网址（注销页的 `connect-src` 正好是服务器的接口，别的页面没有这一项）；页面里没有外部的图片和 `<link>`、框架、表单和事件属性，样式里没有 `@import` 和 `url()`；站内链接都指向存在的页面，带 `#` 的指向那一页上存在的小节；有脚本的只有三个和 App 配合的页面和注销页，脚本里没有存东西、打印、写 HTML、WebAssembly 的写法，只有注销页的脚本能 `fetch`；不让搜索引擎收录的只有和 App 配合的三页、找不到页面时的提示和草稿；首页是 `home.md` 的文字、去下载页的按钮和图，App 的页面用自己语言的一套，其余的小节各占一块；图里只有形状，没有脚本、链接和读屏会念的东西；每个会被人发出去的页面都有预览，图的地址写全，没有 `og:url`；为别的服务器构建时，注销页 `<body>` 里的值和策略跟着变，脚本不变；配了 Apple 的，注销页上指向别的网站的链接只有 Apple 的说明那一个；填好了以谁的名义的，变的只有这五页中英文的十个文件，里面没有一处“待定”，除了写信的邮箱和源代码没有别的站外链接。
- `test/deletion.test.ts`：在 happy-dom 里用构建写出的注销页，服务器换成替身：四种方式各走一遍，每个请求带什么（`reauth/start` 不带账号 ID，请求不带 Cookie、Referer，不用缓存、不跟随跳转）；Google 和 Apple 的登录页地址和随机数，回来时先去掉地址栏里的答复、不在页面上显示令牌；取消、答复不完整时什么也不发；名下有社群时同一张凭证可以再试；服务器的每种拒绝显示的说明；人机验证的题算得太久就换、三道为止，电脑的钟快一小时、慢一小时照样算得了，超出约定的参数不算；重新发送要等服务器说的时间；连点两下只发一次，等答复的时候别的按钮和框也都等着；选了哪种方式，光标就落在要填的框里，在框里按回车和点按钮一样；开在微信、QQ 和别的 App 里的，Google 一栏先请人到浏览器里打开；设了登录保护口令的账号在验证码对了以后才问口令，同一个验证码连同口令再发一次，口令错了、要等、验证码过期时各回到哪一步，离开这一步就忘掉验证码和口令；密钥身份只有指引，页面上没有能输入助记词的地方；经 Google 或 Apple 验证、注销以后才说 Apple 那边还剩一步，别的方式和没有配 Apple 的构建不说；中英文。
- `test/app-words.test.ts`：注销页和联系人链接的页面请人去 App 的哪里、点什么，用的名字和 App 自己的文字（`app/lib/features/` 下面的 `*.arb`）一样，中英文都是。
- `test/pow.test.ts`：人机验证对照约定里解好的样例（`client-auth.yaml` 的 `x-usir-solved-example`，从约定文件里读），找到的第一个答案、哈希、每一次尝试；超出约定的参数一次也不算。
- `test/reauth.test.ts`：二次验证的随机数对照 `contracts/testvectors/oidc-nonce/reauth.json` 的全部样例；Google 和 Apple 的登录页地址；回来时的读法对照 `contracts/testvectors/links/links.json` 里全部 19 条回调的样例，和核心库一致。
- `test/config.test.ts`：构建的环境变量，默认值、开发环境的值和让构建失败的值。
- `test/signed.test.ts`：规范 JSON 和签名的核对对照 `contracts/testvectors/signing/` 的全部样例，和服务器、核心库一致。
- `test/release.test.ts`：安卓版本清单：读出页面要的内容，每一种不对的字段都让构建失败；改过的、别人签的清单不认；换过一次、两次发布密钥都跟得上，换过以后旧密钥签的不认；要求和约定的 Schema 一样；安装包的长度和哈希。
- `test/download.test.ts`：下载页在还没有发布、只有一种、几种都有时各写什么、链接到哪里，更新说明里的 HTML 当作文字，中英文一样。
- `test/markdown.test.ts`：Markdown 的每一种写法转成什么，以外的写法都构建失败（包括指向别的网站、`javascript:` 和 `mailto:` 的链接），图片只能是给它的那几张；以及不论写什么，结果里只有那几种标签和 `href`、`id`、`class` 三种属性，没有脚本、样式和别处的图片。
- `test/content.test.ts`：七个文字页和首页中英文都有，同为草稿或同不为草稿，小节和 `id` 一一对应，App 的页面是同样的几张，文件夹里也没有多的，链接各指向自己语言的同一处，带 `#` 的链接指向存在的小节，英文页里除了 U社 这个名字没有汉字；官方服务器自己答应的几样，中英文、几页之间一样；部署文档里的安装选项、备份的选项、`usir-admin` 的命令和可调数值都存在，下载安装脚本的一行和每天备份的一行和 WP1 的说明一致，升级的命令和服务器发给运营者的信一致，卸载时停掉、删掉哪些东西和 WP1 的说明一致。
- `test/facts.test.ts`：写事实的文件，哪种写法都不对就指出来；仓库里的那一份每一样都还是“待定”；没有填的时候五页是草稿，填好以后不是，也没有一处“待定”；每一样事实都用在哪一页上，要写信的地方都有邮箱。
- `test/rules.test.ts`、`test/well-known.test.ts`：地址和文件的对应、响应头、不跳转、`HEAD` 和 405，入口代理的 `website.caddy` 对每个地址给出同样的文件和头；应用关联文件的内容和值的检查。
- `test/image.test.ts`：构建用的镜像里有页面和工具引用的每个文件、每个包，Node 和网页后台的一样。镜像的名字、安装的选项和 `publish-site` 的测试在 `server/synapse-modules/tests/deploy/`（`test_images.py`、`test_site.py`），真的装一遍、从外面访问在 `tests/e2e/wp1/two_servers.sh`。
- 真的浏览器：`tests/e2e/wp10/browser/site.mjs`（每个页面，不需要开发环境）和 `tests/e2e/wp10/browser/delete-account.mjs`（在开发环境里用四种方式各注销一个账号），见 [tests/e2e/wp10/README.md](../../tests/e2e/wp10/README.md#浏览器里的检查)。

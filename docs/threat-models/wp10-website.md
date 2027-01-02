# WP10 威胁模型：官网

- 负责方：wp10
- 范围：官网（`web/site`）的全部页面，注销账号的网页入口，安卓版本清单和安装包的发布，应用关联文件，页面怎样在官方服务器上构建和换上去（`bin/publish-site`、入口代理的 `website.caddy`）。链接的格式、它们在 App 里能做什么、第三方登录的结果被截走会怎样，见 [wp4-links](wp4-links.md)；注销的接口见 [wp1-login](wp1-login.md)；清单的签名和 App 怎样更新归 wp9，见 [android-release.md](../../contracts/formats/android-release.md)
- 依据：需求 R04-16、R10-09；[ADR 0025](../adr/0025-official-website.md)；`contracts/formats/links.md`；页面和规则写在 [web/site/README.md](../../web/site/README.md)
- 日期：2026-12-24

## 要保护的资产

| 编号 | 资产 | 为什么要紧 |
| --- | --- | --- |
| E1 | 第三方登录的结果，经过 `/oidc` | 里面有身份令牌和邮箱 |
| E2 | 人们在注销页输入的东西：邮箱、手机号、验证码、登录保护口令 | 合起来能注销账号，不能撤销 |
| E3 | 官网说的话：下载哪个安装包、安装服务器运行哪条命令、规则和公告 | 第一次来的人只能信它 |
| E4 | 谁来看过什么 | 点开一个链接，就看得出对哪个社群有兴趣 |
| E5 | 同一台机器上的服务器，同名时还有同源的网页后台 | 官网的漏洞不能变成服务器的漏洞 |

## 参与方和信任边界

```text
浏览器 ──HTTPS──> 入口代理：只给出 data/site/www/current 里的文件
  ├ 只有注销页 ──HTTPS──> 官方服务器的客户端接口
  ├ 只在本人点了以后 ──> Google、Apple 的登录页 ──结果在 # 后面──> 注销页
  └ /u、/c、/oidc ──系统──> App
运营者（root）──> bin/publish-site ──> 构建的容器，没有网络 ──> 新的一份页面 ──换链接──> current
```

- 官方服务器和它的运营者：可信。页面的代码跟着服务器那一版来，由那一版的签名管着（[0022](../adr/0022-signed-server-releases.md)）；文字、安装包和写在文字里的事实（以谁的名义、联系的邮箱这些）由运营者给。
- 官网这一头：没有程序，只有文件，不收任何数据。
- 浏览器：可信。链接里 `#` 后面的内容由发链接的人写，不可信。
- 写文字的人：可以写错，也可能把别处的东西粘进来，所以文字里写不进脚本。
- 构建用的 npm 包：不可信到不给它网络和别的文件的程度。

## 攻击者和他们的能力

| 编号 | 攻击者 | 能做什么 | 假设做不到的 |
| --- | --- | --- | --- |
| W | 互联网上的任何人，也包括别的网站 | 发任何链接给人点，把官网嵌进自己的网页，请求任何地址 | 改官网的文件 |
| N | 网络上的人 | 拦下和改掉连接，看流量的大小 | 伪造证书 |
| G | 手机上别的 App | 登记 `usir://`，抢着打开链接 | 冒充 App 的包名和签名 |
| D | npm 包的作者，或者偷到他账号的人 | 发布一个带恶意代码的新版本 | 改仓库里的锁文件 |
| H | 控制了官网域名、它的 DNS 或者官方服务器的人 | 换掉官网的一切 | 伪造发布密钥的签名 |

## 威胁、应对和测试

`*.test.ts` 在 `web/site/test/`，Python 的测试相对于 `server/synapse-modules/tests/`，“真浏览器”是 `tests/e2e/wp10/browser/` 的 `site.mjs` 和 `delete-account.mjs`。

| 编号 | 威胁 | 攻击者 | 应对 | 测试 |
| --- | --- | --- | --- | --- |
| T1 | 用链接里的内容让页面运行别人的脚本 | W | 内容只当文字显示。页面不从任何地方加载东西，只运行构建时写进去的那一份脚本（内容安全策略写着它的散列），再加 Trusted Types | `build.test.ts`“lets in exactly its inline style and script”“loads nothing: no external picture or link, no frame, form, font or import”；真浏览器“/oidc: nothing breaks its content security policy” |
| T2 | 登录的结果留在地址栏、历史、缓存或日志里，或者被别的 App 拿走 | W、G | 先从地址栏去掉，再交给 App；安卓上写明包名，只有我们的 App 收得到；页面连不出去，不缓存，不显示它的内容。`#` 后面的内容浏览器本来就不发出去。截走了也登录不了（[wp4-links](wp4-links.md) 的 T8） | `oidc.test.ts`“leaves the address bar before the app is opened with all of it”“goes to the app by its package name on Android”“never shows it in the page's text or title”；`rules.test.ts`“the callback page's policy lets in what is written in the page, and nothing else”；真浏览器“no request ever carried what was after #” |
| T3 | 把注销页嵌进别的网页，骗人点 | W | 每个应答都带 `frame-ancestors 'none'`，404 也带 | 真浏览器“another site cannot show /u in a frame”；`rules.test.ts`“answers a page with its file and the headers, without redirecting” |
| T4 | 注销别人的账号 | W | 要有寄到那个邮箱或手机的验证码，设了登录保护口令的还要口令；Google 和 Apple 的令牌只对这一次验证有效。验证以后先显示是哪个账号，本人再点一次才注销。带着别人的登录结果的链接，最多注销发链接的人自己的账号 | `deletion.test.ts`“is asked for it once the code is right, and the same request goes again with it”“refuses an answer that is not one, and sends nothing”“asks to verify again when the token does not pass”“deletes nothing when the person keeps the account” |
| T5 | 注销页把输入的东西发给别人，或者留下来 | W、D | 只能连构建时写定的那一台服务器；请求不带 Cookie 和来源页，不缓存、不跟随跳转；东西都在正文里，不进网址；页面什么都不存，离开就没有了 | `build.test.ts`“tells the deletion page its server and providers, and lets it connect only there”；`deletion.test.ts`“sends JSON and nothing else: no cookies, referrer, cache or redirects”；真浏览器“no address, number, code, token or credential in any URL”“nothing is kept in web storage” |
| T6 | 有人照着官网骗助记词，说“在网页上注销要输入它” | W | 官网上没有任何可以输入助记词或选密钥文件的地方，密钥身份只能在 App 里注销；页面写明任何网站上都不要输入助记词 | `deletion.test.ts`“has nowhere to enter a recovery phrase or a key file”“gives a key identity only the way to delete in the app” |
| T7 | 发出去的是假的或者装错的安装包 | H、失误 | 构建时照 App 的步骤核对：清单由发布密钥签名，安装包的大小和 SHA-256 和清单一样，不对就不换；清单一字不改地发布，App 更新时自己再核对一遍（[wp9-updates](wp9-updates.md)） | `release.test.ts`“is refused when another key signed it, or when it was changed”“go together, and the list is published as it was signed”；`deploy/test_site.py::test_nothing_changes_when_something_is_wrong` |
| T8 | 自建服务器的说明写错，让人运行了不该运行的命令 | 失误 | 页面上的命令、选项、数字和安装脚本、部署说明逐条对照。有了签过名的版本以后，页面写出那一版安装脚本的 SHA-256，读的是核对过签名的清单 | `content.test.ts`“downloads the installer the way the deployment's README does”“names only options that the script has”“runs only commands, options and settings that usir-admin has”；`server-release.test.ts`“stops without keys to check it with, or when they have not signed it” |
| T9 | 文字里带进脚本、图片或者别处的链接 | 失误 | 只认 Markdown 的一小部分，写进去的 HTML 当文字显示，链接只能指向官网自己的页面，图片只能是仓库里 App 的那几张，整个写进页面，写了别的就构建失败。写在文字里的事实照原样显示，里面的符号没有别的意思，只有一个邮箱点得开 | `markdown.test.ts`“shows raw HTML as text”“links nowhere else”“gives only these tags, and of their attributes only these”“is refused without what it shows or its text, and when there is none of that name”“stand in the text as they are, whatever is in them”“are a link to write to only when they are an email address” |
| T10 | 构建用的 npm 包里有恶意代码 | D | 在容器里构建：没有网络，根文件系统只读，没有权能，用谁也不是的用户，看得到的只有这次要用的几个文件。依赖写死版本和散列，检查和测试用的不进镜像。最多改坏页面，拿不走也碰不到服务器上的东西 | `deploy/test_site.py::test_the_build_gets_nothing_but_what_it_needs`；`image.test.ts`“has the packages” |
| T11 | 构建出来的东西里放一个指到证书私钥的链接，让入口代理把它给出去 | D | 里面有链接就不换上去；入口代理只看得到放页面的目录 | `deploy/test_site.py::test_nothing_changes_when_something_is_wrong`、`test_the_ingress_proxy_reads_the_pages_and_nothing_else_of_the_website` |
| T12 | 更新到一半：新的清单指着还没有的安装包，或者网站坏了 | 失误 | 整份写好再换链接，出了错还是原来的；构建不成也不挡服务器的安装、升级和恢复 | `deploy/test_site.py::test_the_pages_are_put_in_place_and_replaced_as_a_whole`、`test_pages_that_cannot_be_built_do_not_stop_the_server` |
| T13 | 从官网碰到服务器的接口和网页后台 | W、D | 单独的域名上没有服务器的任何接口；服务器的域名上只有根地址转到官网的首页，去哪里由配置写死，不看请求。和服务器同名时，服务器的规则排在前面，官网只得到其余的地址；两者同源，靠 T1 和 T10 守住（[wp10-console](wp10-console.md) 的 T5） | `deploy/test_site.py::test_a_website_of_its_own_name_reaches_nothing_of_the_server`、`test_the_servers_name_leads_to_a_website_elsewhere`、`test_under_the_servers_name_it_gets_what_is_none_of_the_servers` |
| T14 | 在不加密的连接上换掉页面 | N | 80 端口只跳转到 HTTPS；来过一次的浏览器一年内只用 HTTPS | `rules.test.ts`“after a visit only HTTPS will do, for a year, on this name and none below it” |
| T15 | 看出谁来过、点开了哪个链接 | 官网自己、第三方 | 不用 Cookie、统计和任何第三方的东西，没有访问日志；链接里的账号和社群在 `#` 后面，不会发给官网。聊天软件替人取预览时也一样，每个链接得到的预览都相同 | 真浏览器“no page set a cookie”“no request ever carried what was after #”；`build.test.ts`“says in both languages what a link to somebody or to a community is”；`deploy/test_deploy_files.py` 核对入口代理不写访问日志 |
| T16 | 页面读链接比 App 松，让人看到的和 App 打开的不是同一个 | W | 和核心库读同一套样例，逐条一致；服务器名只认小写 | `landing.test.ts`、`links.test.ts` 对 `contracts/testvectors/links/links.json`；真浏览器对全部样例 |
| T17 | 应用关联文件写宽了，别的地址也交给 App，或者别的 App 也能认领 | 失误 | 只写三个整段路径，只写我们的包名和证书；值还没有时不生成 | `well-known.test.ts`“gives iOS the three whole paths, no wildcards”“names the Android app by its package and certificates only” |
| T18 | 换着写法取到不该给的文件 | W | 一个地址对一个文件，按收到的原样比对，不解码；其余的都是 404 | `rules.test.ts` 把同一批地址拿去问两边：“answers what it does not have with the 404 page”，和入口代理的规则逐个一致 |
| T19 | 项目方的真实姓名和邮箱进了公开的仓库，历史里抹不掉；以后换成公司，旧的还查得到 | 失误 | 单独放在官方服务器上的一个文件里（`publish-site --facts`），仓库里的那一份每一样都只写着“待定”，填了真的测试就不过。没有填好的页面注明是草稿，每次放上官网时都列出来 | `facts.test.ts`“has none of them: its history is public, and who runs a server is up to that server”“are drafts while a fact in them is to be decided, and not once it is there”；`deploy/test_site.py::test_the_facts_are_kept_apart_from_the_texts`、`test_the_pages_that_are_still_drafts_are_named` |
| T20 | 发来一个带假主公钥的联系人链接，让人在官网上把它变成二维码，再用 App 的“当面核对”去扫：隔着网络就算当面核对过了（相机分不出屏幕上是对方的手机还是网页，见 [links.md](../../contracts/formats/links.md) 的“当面核对和迁移的页面只用相机”） | W | 电脑上只给社群的链接画二维码，联系人的链接不画，只请人发到手机上打开：点开的链接不改变核对状态 | `landing.test.ts`“the link of an account has no code: scanned in person it would pass for the account's own” |

## 接受的剩余风险

- R1 控制了官网域名或者官方服务器的人（H）能换掉所有页面：给第一次来的人假的安装包和命令，看到经过 `/oidc` 的邮箱，在注销页上骗到验证码。已经装了 App 的人不受影响，App 只认发布密钥签过的清单；登录的结果拿到了也登录不了。
- R2 官网和服务器同名时，和网页后台同源：官网的代码要是坏的，就能以正在用后台的运营者的名义做事。两者从同一份签过名的源码、在同一台机器上构建，能改一个的人就能改另一个。在意的话用单独的域名。
- R3 页面上的 SHA-256 和安装命令写在同一个网站上，挡得住 GitHub 那一头被换掉，挡不住 H。要更放心的人，拿它和别处（比如 GitHub 的发布页）比对。
- R4 iPhone 上，或者安卓的浏览器不认写明包名的链接时，登录的结果经 `usir://` 交给 App，别的 App 可能先拿到（[wp4-links](wp4-links.md) 的 R3）。
- R5 `Strict-Transport-Security` 只管来过的浏览器，第一次打开时写 `http://` 的人仍然可能被拦下。
- R6 浏览器的扩展和被人控制的电脑，看得到注销页上输入的一切。
- R7 官方服务器停了，官网也打不开，见 [0025](../adr/0025-official-website.md) 的“代价和风险”。

## 后续工作

- 官网的域名和两份应用关联文件要的值（证书指纹、Apple 的 Team ID）定下来以后，在真机上试一遍链接（wp9）。
- 签过名的服务器版本有了以后，页面上写出 SHA-256（T8）。做法已经合并，等第一份签名。
- 可以把官网的域名加进浏览器预装的 HTTPS 名单，补上 R5；要等域名定下来，而且加进去以后很难撤销。

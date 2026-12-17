# WP10 的端到端检查

`usir-cli` 还不能驱动这里的步骤，所以先用只依赖 Python 标准库的脚本，直接调用两台开发服务器的 Matrix 客户端接口。等 `usir-cli` 支持了，再改写成它的测试。

| 脚本 | 检查什么 | 对应 |
| --- | --- | --- |
| `directory_loop.py` | 目录的闭环：hs1 上的社群上架后经 hs1 和 hs2 的转发都搜得到，卡片内容正确，改名后更新；另一台服务器冒名提交不被收录；下架后搜不到、上架资料接口答 404；两台服务器的日志里没有搜索词，目录服务的日志和数据库里没有账号和地址。共 27 项 | 验收标准第 1、2、5 条 |
| `server_blocking.py` | hs1 的运营者经管理接口屏蔽 hs2 以后挡得住和挡不住的情形：本服务器的用户退出 hs2 的房间和与它的私聊、留在自己的社群；解除后恢复，退出的不拉回。共 33 项 | 验收标准第 8 条，[ADR 0004](../../../docs/adr/0004-server-blocking.md) |
| `accounts.py` | hs1 的运营者经管理接口暂停、恢复和停用账号：暂停后 Synapse 和模块都拒绝她的操作，她仍能阅读和撤回自己的消息，申诉期内不能停用，名下有社群的不能停用，停用后令牌失效、不能再暂停或恢复，日志里没有备注。共 25 项 | 验收标准第 12 条 |
| `closure.py` | 两台服务器的运营者经管理接口关闭社群：hs1 关不了建在 hs2 上的社群，关闭本服务器的社群以后 hs2 上的成员被移出、不能再关一次，群主随后可以停用；日志里没有备注。共 15 项 | 验收标准第 12 条 |
| `media.py` | 两台服务器的运营者经管理接口隔离和删除文件：隔离只影响本服务器，另一台的副本照常；只能删本服务器的文件，删后再删答 404，另一台已有的副本仍在（挡不住）；没有后台会话什么都改不了；日志里没有备注。共 25 项 | 验收标准第 12 条 |
| `community_blocking.py` | hs1 的运营者经管理接口屏蔽建在 hs2 上的社群：hs1 的用户退出它的空间和频道、不能再加入，hs2 邀请 hs1 的用户进去被拒，经 hs1 的搜索找不到它；hs2 不受影响，经 hs2 照常搜到；hs1 的社群和别处的频道屏蔽不了；解除后退出的不拉回，但能重新加入；日志里没有备注，清扫只记数目。共 29 项 | 验收标准第 12 条，R10-07，[ADR 0004](../../../docs/adr/0004-server-blocking.md) 第 5 条 |
| `reports.py` | hs1 的用户举报建在 hs2 上的已上架社群和私聊里的骚扰：被举报的加密消息在 hs1 上用她交的会话密钥解开核对，导出位置之前的和另一批会话的消息核对失败，明文消息对照 hs1 自己的副本；引用自己的消息被拒，社群的频道不能当私聊举报；直连消息标为未经核实；举报的去向（社群所在的服务器、对方账号所在的服务器、目录）和选择不转交时的去向；运营者看得到举报和核对结果，内容只在解密时给出并留下记录，处理、按状态列出和重新打开；hs1 的数据库和日志里没有会话密钥和内容，日志里也没有说明和备注。共 25 项 | 验收标准第 6 条，第 7 条的去向，R10-04，R10-05，[ADR 0003](../../../docs/adr/0003-report-evidence-decryption.md) |
| `handover.py` | hs2 扮演官方服务器，举报从 hs1 转交过去：hs1 的用户举报建在 hs2 上、没有上架的社群，带三条加密消息和一条明文消息，hs2 的后台收到举报和证据，来源是 hs1，有举报人的说明、没有她的账号；证据由 hs2 对照自己的副本重新核对，加密消息用转交过来的会话密钥解开，hs2 的运营者解密看到原文；hs1 记下 hs2 取走了。她举报 hs2 上的账号在私聊里骚扰，hs2 的后台也收到。选择不转交时 hs2 两条都收不到。冒用 hs1 名义的转交通知因为在 hs1 取不到详情被丢弃。bob 的第二个社群上架后，她对它的举报和选择不转交的举报都进了目录的举报队列，来源是 hs1，带着 hs1 核对过的证据，没有她的账号；hs1 记下 hs2 和目录都取走了；冒用 hs1 名义发给目录的通知也被丢弃。发送前的收件方预览和这几份举报实际的去向一致。hs2 的数据库里没有举报人的账号、会话密钥和内容，三个服务的日志里没有会话密钥、内容和说明，目录的日志里没有账号。取件口令只能用一次由模块的 `tests/governance/test_handover.py` 和目录的 `server/directory/tests/reports.rs` 检查。共 27 项 | 验收标准第 7 条，R10-04，[ADR 0003](../../../docs/adr/0003-report-evidence-decryption.md) |
| `directory_admin.py` | hs2 扮演官方服务器，目录只信它签的身份断言：hs2 的运营者凭后台会话取一份断言（不点名账号，5 分钟内有效，同一个会话的会话编号不变），用它调目录的管理接口。把 hs1 上 alice 已上架的社群下架（带备注），下架期间她改资料也回不来，恢复后重新收录、搜得到；加一个她的简介里有的关键词，社群进入审核队列、搜不到，批准后又搜得到；拒收 hs1 整台服务器，它的社群立刻离开索引，放回后重新拉取；替换分类，公开的分类表有了新的一项和新的版本，再换回来；alice 对这个社群的举报进了目录的队列，来源是 hs1、没有她的账号，处理和重新打开都留着备注。hs1 签的断言、改过签名的和没有断言的都被拒，没有后台会话 hs2 什么都不签；跨域只对 hs2 的后台开放，不带 Cookie。目录按断言的会话依次记下每一项操作，记录里没有账号和备注；hs2 的治理日志把这个会话和运营者对上，只记一次；三个服务的日志里没有断言和备注。关键词、拒收名单和分类用完就放回原样，中途失败时退出前也放回；结束后社群下架。过期的断言由目录的单元测试检查。共 33 项，本机约 20 秒 | 验收标准第 11 条（目录只认官方断言）和第 4 条，R10-08，R03-15 |

## 浏览器里的检查

`browser/console.mjs` 用真的浏览器（Playwright 驱动的 Chromium）对开发环境的 hs1 走一遍管理后台的登录（验收标准第 11 条）：用 `tools/dev/env.sh admin hs1 link` 为这一次签发的一次性链接登录，链接马上从地址栏和历史里去掉；脚本读不到会话的 Cookie（HttpOnly、SameSite Strict、只对 `/_usir/admin/`），网页不往存储里放东西，请求里没有令牌，只调后台接口的 `session`，每次载入另问一次目录的断言（hs1 也有断言密钥，网页凭这一问知道后台管不管目录）；在后台里换页、刷新都保持登录；用过的链接和格式不对的链接被拒，后者不发请求；别的页面嵌不进后台；退出后会话结束；没有违反内容安全策略、控制台里没有错误；另外查文件的缓存头、找不到的文件答 404、`/admin` 308 到 `/admin/`。共 24 项，本机约 6 秒。不打印链接和 Cookie，不重启服务器。

```sh
tools/dev/env.sh up
cd tests/e2e/wp10/browser
npm ci
npx playwright install chromium    # 流水线里加 --with-deps
node console.mjs
```

`browser/directory.mjs` 用同一个浏览器对开发环境走一遍后台里目录的几页（验收标准第 11 条，R10-08，R03-15）。hs2 扮演官方服务器：它的后台的内容安全策略放行目录的地址（模块配置 `governance.directory_console_url`，开发环境里是 `http://127.0.0.1:8092`），导航里有“目录”；依次读目录里的社群（再按状态筛选）、待审核、目录的举报、拒收的服务器和分类，页面上没有出错的提示；在关键词页加入一个这一次现编的词，刷新后在目录的名单里，删掉后又没有了，别的不动。浏览器自己调目录，断言作为 Bearer 令牌，不带 Cookie 和 Referer；对 hs2 只问会话和一份断言，整个过程用这一份，发给 hs2 的请求都不带令牌；网页不往存储里放东西，只有后台会话的 Cookie；没有违反内容安全策略，控制台里没有错误。hs1 也有断言密钥，但目录只对 hs2 的后台开放跨域：浏览器拦下 hs1 的后台对目录的调用，页面说连不上目录；之后脚本自己给目录发一份编造的断言，从 hs1 那段开始，目录的日志里只有这一份被拒，说明 hs1 的断言没有到达目录。共 21 项，本机约 10 秒。不打印链接和断言，不重启服务器。开发环境的两台服务器都配了 `directory_console_url`（WP0，#257）。

```sh
tools/dev/env.sh up
cd tests/e2e/wp10/browser
npm ci
npx playwright install chromium
npm run directory
```

`browser/governance.mjs` 用同一个浏览器对开发环境的 hs1 走一遍后台的账号、文件、社群和屏蔽的服务器几页（验收标准第 12 条，R10-06，R10-07，R03-15）。脚本先用开发环境的登录建两个这一次的新账号：一个被暂停、恢复、再停用，另一个建一个社群、传一个文件。运营者用一次性链接登录，只在页面上操作；页面旁边用两个账号自己的 Matrix 调用核对每一步的效果：暂停后 Synapse 拒绝它发消息（`M_USER_SUSPENDED`），申诉期内停用按钮不能点，恢复后又能发；申诉期临时改成 0（另开一个后台会话改可调数值，不论成败结束时改回原值）以后停用，要把账号 ID 再输入一遍按钮才能点，停用后它的令牌失效；社群的文件列得出来；文件隔离后 hs1 不再提供、解除后又提供，确认后删除就没有了；关闭社群也要把空间 ID 再输入一遍，关闭后群主不在空间里了。再提前屏蔽一个这一次现编的空间 ID，屏蔽一个现编的域名（输入大写，名单里是小写，带备注，再改备注），都在 hs1 的名单里，确认解除后都不在了，不影响真实的服务器。网页只调 hs1 的后台接口，请求里没有令牌，不往存储里放东西，没有违反内容安全策略，控制台里没有错误；hs1 的日志里没有运营者写的备注。共 24 项，本机约 8 秒。不打印令牌、链接和 Cookie，不重启服务器。

```sh
tools/dev/env.sh up
cd tests/e2e/wp10/browser
npm ci
npx playwright install chromium
npm run governance
```

`browser/site.mjs` 用同一个浏览器检查官网（验收标准第 13、15 条），不需要开发环境：它用 `web/site/tools/serve.ts`（上线的服务器也要照它的规则）在本机一个空闲端口上提供 `web/site/dist`，逐页打开。每个页面只发出对自己的一次请求，`/oidc` 另外只有交还 App 的 `usir://oidc`；没有一个请求带着井号后面的内容；没有页面违反内容安全策略、设置 Cookie 或往存储里放东西；别的网站嵌不进 `/u`；`/u` 和 `/c` 读 `contracts/testvectors/links/links.json` 里 46 条网页链接的结果和核心库一致，井号后面单独变了也重新读；`/oidc` 先从地址栏去掉登录结果，按钮原样交还全部内容，页面上看不到令牌；`/u/`、`/u.html` 不跳转、答 404。共 54 项，本机约 5 秒。`USIR_SITE_DIST=<目录>` 检查别处的构建。

```sh
(cd web/site && npm ci && npm run build)
cd tests/e2e/wp10/browser
npm ci
npx playwright install chromium
node site.mjs
```

依赖只有 `playwright`（Apache-2.0），版本写死在 `package.json` 和 `package-lock.json` 里，Node 的版本在 `.nvmrc`，和 `web/admin` 一样。`npm run licenses` 用 `web/admin/tools/check-licenses.ts` 检查 lockfile 里的许可。已经装好别的 Chromium 时，`USIR_E2E_CHROMIUM=<可执行文件>` 让脚本用它，不用 Playwright 下载的。

`devenv.py` 是几个脚本共用的部分：两台开发服务器和目录服务的地址、开发环境的登录、后台会话、请求、加密消息的生成和发送、`docker compose` 和结果的输出。

运行：

```sh
tools/dev/env.sh up
python3 tests/e2e/wp10/directory_loop.py
python3 tests/e2e/wp10/server_blocking.py
python3 tests/e2e/wp10/accounts.py
python3 tests/e2e/wp10/closure.py
python3 tests/e2e/wp10/media.py
python3 tests/e2e/wp10/community_blocking.py
python3 tests/e2e/wp10/reports.py
python3 tests/e2e/wp10/handover.py
```

全部通过时打印 `ALL PASS`，退出码为 0。本机分别约 20 秒、30 秒、10 秒、20 秒、12 秒、16 秒、15 秒和 40 秒。

- `server_blocking.py` 开始时重启一次 hs1，让它重新探测 hs2（探测结果记 1 天），也让它跑这份代码里的模块。屏蔽和解除都经 hs1 的管理接口，后台会话用 `tools/dev/env.sh admin hs1 link` 签发的一次性链接换来，脚本不打印链接和 Cookie；结束时不论成败都移除这条屏蔽，开始时也先清掉上次没清的。
- 每次运行都建新的账号，账号名带时间戳，不用真实的个人信息。社群的简介里带一个每次不同的字母串，搜索只找这一次建的社群；结束时不论成败都下架。
- `accounts.py` 开始时也重启一次 hs1。后半段把申诉期设为 0，结束时不论成败都改回原值，carol 也恢复；dave 被停用，这不能撤销，所以每次都是新账号。
- `closure.py` 开始时重启 hs1 和 hs2，hs1 的申诉期在最后设为 0，结束时改回原值。
- `media.py` 开始时重启 hs1 和 hs2。每次上传一个新的 1×1 像素的图片，最后在 hs1 上删掉，hs2 留着它的副本。
- `community_blocking.py` 开始时重启 hs1 和 hs2。社群甲上架目录，结束时不论成败都下架、解除屏蔽。紧接着它运行 `directory_loop.py` 时，有一次 hs1 的第一次搜索在 30 秒里没等到目录收录，重跑通过。
- `reports.py` 开始时重启 hs1 和 hs2。它要 hs1 的证据密钥（模块配置 `governance.evidence_key_path`），`tools/dev/env.sh up` 给 hs1 和 hs2 各生成一把（#145）；没有时 hs1 只留核对结果、不留内容，解密那几项不通过。加密消息在 hs1 的容器里用 `megolm_sender.py` 生成（容器里有 `cryptography`），脚本不打印会话密钥。被举报的社群结束时不论成败都下架。
- `handover.py` 开始时重启 hs1 和 hs2。它和 `reports.py` 一样要证据密钥，hs1 和 hs2 各用自己的那把；没有时 hs2 收到的只有核对结果，看原文那一项不通过。第一个被举报的社群一开始就设为不上架；第二个上架目录，结束时不论成败都下架。加密消息同样在 hs1 的容器里生成，会话密钥不打印。
- `server_blocking.py`、`accounts.py`、`closure.py`、`media.py`、`community_blocking.py`、`reports.py` 和 `handover.py` 要重启服务器。
- `reports.py`、`handover.py`、`directory_admin.py`、`browser/console.mjs` 和 `browser/directory.mjs` 由 WP0 接进了每晚的端到端流水线（#145、#156、#251、#124、#271），`browser/governance.mjs` 已经请 WP0 接上，别的现在手动运行。

# 03 系统组成

需求文档“需求”页“系统组成”一节的逐条列表，来源是第 268 版。列的含义和填写规则见 [README.md](README.md)。

| 编号 | 需求 | 范围 | 负责 | 测试或验收记录 |
| --- | --- | --- | --- | --- |
| R03-01 | 系统由六部分组成，技术上以开源协议 Matrix 为基础，评估见 Matrix 评估。 | 说明 | - |  |
| R03-02 | （图）系统组成 · 手机 App、三类服务器、目录和推送网关 | 说明 | - |  |
| R03-03 | 两台手机同时在线时直连，开启“隐藏 IP”后改经中继转发。其余情况下消息经过各自账号所在的服务器，官方服务器和自建服务器之间互通。 | 首版 | wp5, wp1 |  |
| R03-04 | 组成部分：手机 App；作用：所有人使用社群和私聊的统一入口，首版只有一个版本；由谁运营：项目方发布 | 首版 | wp9, wp7 |  |
| R03-05 | 组成部分：官方服务器；作用：默认承载账号、社群和直连不成时的私聊，首版部署在中国大陆以外；由谁运营：项目方 | 首版 | wp1 | 计划：第三阶段用一键安装脚本在中国大陆以外部署官方服务器，以安装后的自检和 `server_info` 作为验收，记进 `docs/status/wp1.md` |
| R03-06 | 组成部分：自建服务器；作用：群主或个人自己部署，承载建在它上面的账号和这些账号建立的社群，与官方服务器互通；由谁运营：群主或个人 | 首版 | wp1 | `tools/dev/smoke.py` 的 federation 一项（两台服务器的账号同在一个房间，双向收到消息）；计划：一键安装脚本第一版在公网测试环境的两台服务器上各装一台，两边的账号互相加入社群、发起私聊 |
| R03-07 | 组成部分：公开社群目录；作用：收录上架社群的名称、简介和兴趣标签，供 App 内搜索；由谁运营：项目方 | 首版 | wp10, wp6 | `server/directory/tests/directory_loop.rs::listing_loop`；`server/directory/tests/fetch_safety.rs`；`server/synapse-modules/tests/directory/test_listing.py`（上架资料）、`test_submitter.py`（变更时通知目录）、`test_forwarder.py`（转发分类和搜索）；`tests/e2e/wp10/directory_loop.py`（开发环境里两台服务器和目录服务连起来：上架、经两台服务器都搜得到、改名后更新、下架后消失）；计划：App 内搜索的界面测试由 WP6 写 |
| R03-08 | 组成部分：推送网关；作用：把“有新消息”的信号送到手机，不含消息内容；由谁运营：项目方 | 首版 | wp9, wp1 |  |
| R03-09 | 组成部分：中继服务器；作用：实时转发私聊的加密数据，不保存消息。用户开启“隐藏 IP”时使用，直连打不通时也用它兜底；由谁运营：项目方运营官方中继，自建服务器的一键部署自带中继 | 首版 | wp1, wp5 | `server/synapse-modules/tests/relay/test_relay.py`；`server/synapse-modules/tests/integration/test_synapse.py::test_relay_credentials`；`tools/dev/smoke.py` 的 coturn 和 relay 两项（两台中继之间转发数据）；一键安装自带 coturn（`server/deploy/coturn/turnserver.conf`），安装后的自检用模块签发的凭据实际分配中继，并确认拒绝转发到内网和本机地址（`server/deploy/selfcheck.py`）；计划：隐藏 IP 和直连不成时兜底的用法见 WP5 的“中继”验证 |
| R03-10 | 私聊双方同时在线时直连，直连的消息不在以上任何服务器上存放，只在建立连接时由双方账号所在的服务器“牵线”。 | 首版 | wp5 |  |
| R03-11 | 除了这六部分，系统还需要几项配套服务，这是补充的说明。 | 说明 | - |  |
| R03-12 | 配套服务：登录服务；作用：处理邮箱、手机号、第三方账号和密钥身份的登录；由谁运营：每台服务器各自部署 | 首版 | wp1 | `docs/verification/01-login-architecture.md`；`tests/e2e/wp1/login_architecture.py`；`server/synapse-modules/tests/auth/test_email.py`；`server/synapse-modules/tests/auth/test_keys.py`；`server/synapse-modules/tests/auth/test_logins.py`；计划：第二阶段的手机号、Google、Apple 对着开发环境的替身测试，系统组件和网页流程在 G3 的真机走查里确认 |
| R03-13 | 配套服务：短信通道；作用：向手机号发送验证码；由谁运营：项目方。自建服务器需要时自行接入 | 首版 | wp1 | `server/synapse-modules/tests/auth/test_sms.py::test_the_webhook_posts_json`；`server/synapse-modules/tests/auth/test_sms.py::test_a_provider_that_does_not_take_it`；`server/synapse-modules/tests/integration/test_synapse.py::test_sms_codes_register_and_log_in`；`docs/verification/13-sms-mainland.md`；计划：第三阶段接一家能发大陆号码的服务商，接入参数可配置，自建服务器填自己的凭据 |
| R03-14 | 配套服务：地址探测服务；作用：帮助手机发现自己的网络地址，用于建立直连，与中继一起部署；由谁运营：与中继相同 | 首版 | wp1, wp5 | `tools/dev/smoke.py` 的 coturn 一项（分配中继时 coturn 回答映射地址）；一键安装的 coturn 同时做地址探测，`server_info.relay` 给出地址，安装后的自检确认它有应答（`server/deploy/selfcheck.py`）；计划：直连里的用法见 WP5 的“直连的成功率和建立时间”验证 |
| R03-15 | 配套服务：治理后台；作用：处理举报，封停账号、关闭社群、屏蔽服务器；由谁运营：每台服务器的运营者。项目方管理官方服务器和目录 | 首版 | wp10 | 管理接口的模块测试，都要后台会话：`server/synapse-modules/tests/governance/test_admin.py`（屏蔽名单）、`server/synapse-modules/tests/governance/test_accounts.py`（账号的暂停、恢复和停用）、`server/synapse-modules/tests/governance/test_communities.py`（关闭社群）、`server/synapse-modules/tests/governance/test_media.py`（文件的隔离和删除）、`server/synapse-modules/tests/governance/test_blocked_communities.py`（屏蔽别的服务器上的社群）；模块在 /admin/ 提供后台网页，`server/synapse-modules/tests/governance/test_console.py`（只答构建结果里的文件，安全头和缓存，按路径路由）；网页的登录，`web/admin/test/app.test.tsx` 和 `web/admin/test/session.test.ts`（登录链接先从地址栏去掉再发请求，格式不对的不发，会话到期和退出后回到登录提示）；真浏览器里对开发环境的登录，`tests/e2e/wp10/browser/console.mjs`（一次性链接登录后从地址栏和历史里去掉，Cookie 是 HttpOnly、SameSite Strict，网页不存东西、请求里没有令牌、只调后台接口，用过的和格式不对的链接被拒，退出后会话结束，不能被别的页面嵌入，没有违反内容安全策略）；举报的管理接口，`server/synapse-modules/tests/governance/test_reports_admin.py`（列出、详情、解密内容并留下记录、处理和重新打开）和开发环境里的 `tests/e2e/wp10/reports.py`；目录的管理接口只认官方服务器签的身份断言，项目方经它管理目录：`server/directory/tests/admin.rs`；计划：第三阶段后台页面的端到端测试放在 tests/e2e/wp10/，覆盖验收标准第 12 条：暂停后恢复、停用不可逆、关闭社群、隔离文件和屏蔽服务器各做一次；官方服务器签发目录的身份断言后，后台里目录的页面也走一遍 |
| R03-16 | 配套服务：官网；作用：提供安卓安装包、社群链接的跳转页、注销账号的网页入口、使用规则和隐私说明；由谁运营：项目方 | 首版 | wp10, wp9 | 计划：第三阶段官网的端到端测试（tests/e2e/wp10/）：下载页和带签名的版本清单（与 WP9）；两种链接的跳转页不加载第三方资源、井号后面的标识不发出去、解析结果与核心库一致（验收标准第 13 条）；注销的网页入口（第 14 条）；使用规则和隐私说明页可以打开，中英文齐全 |

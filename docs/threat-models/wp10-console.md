# WP10 威胁模型：网页后台

- 负责方：wp10。登录链接和会话、邀请码、可调数值的接口归 wp1，见 [wp1-login](wp1-login.md) 的 T20 和 T57，这里不重复
- 范围：每台服务器的网页后台：`/admin/` 的网页，`/_usir/admin/v1` 下治理的接口，治理日志，运营者看举报的内容和文件，有新的举报时给运营者的信；官方服务器的后台调目录管理接口的那一段。举报、封停和屏蔽的规则本身见 [wp10-governance](wp10-governance.md)，目录见 [wp10-directory](wp10-directory.md)
- 依据：需求 R03-15、R10-05、R10-06、R10-10、R10-11、R10-16；技术方案“治理后台”；[ADR 0003](../adr/0003-report-evidence-decryption.md)、[0007](../adr/0007-admin-console.md)、[0025](../adr/0025-official-website.md)；`contracts/http/admin-auth.yaml`、`admin-governance.yaml`
- 日期：2026-12-25

## 要保护的资产

| 编号 | 资产 | 为什么要紧 |
| --- | --- | --- |
| C1 | 运营者的权限 | 能停用账号、关闭社群、删除被举报的消息、屏蔽服务器、改可调数值，官方服务器的还能管目录。停用和删除不能撤销，关闭了的社群过了几天也收不回来 |
| C2 | 举报的内容和文件，还有举报人是谁 | 内容是别人私聊和社群里的话；举报人暴露了，会遭到报复 |
| C3 | 治理日志 | 几个运营者共用一个后台，靠它查得出谁做了什么、看过什么 |
| C4 | 登录链接和后台会话 | 拿到一个，在它到期以前就是运营者 |
| C5 | 给目录签断言的密钥（只有官方服务器有） | 有了它就能管整个目录 |
| C6 | 运营者的浏览器和电脑 | 他的工作就是打开陌生人发来的内容和文件，其中有的正是用来害人的 |

## 参与方和信任边界

```text
运营者的浏览器 ──HTTPS──> 入口代理 ──> Synapse 里的模块（/admin/ 的网页，/_usir/admin/v1 的接口）──> 数据库、媒体库
      │                                                          └──运营者点了才去──> 文件所在的服务器
      └──HTTPS，带模块签的断言，只有官方服务器──> 目录的 /admin/v1

Synapse 里的模块 ──STARTTLS 或 TLS──> 邮件服务商 ──> 运营者的邮箱（只写有几条举报在等）
      └──HTTPS，带自己签的断言，只有官方服务器──> 目录的 /admin/v1/waiting（只问有几条在等）
```

- 运营者：可信，几个人的权限一样大。看得到举报的内容，每看一次、每改一次都留下记录。
- 有服务器 shell 的人：完全可信（[wp1-login](wp1-login.md) 的 R5）。登录链接由他签发，链接上写谁的名字，日志里就是谁。
- 运营者的浏览器：可信，用来隔开图片和视频里的恶意数据；页面里显示的外来文字和文件一律不可信。
- 普通用户、别的服务器和它们的运营者、目录里的社群：不可信，后台显示的大多是他们写的。
- 邮件服务商和运营者的邮箱：看得到寄给运营者的信。邮件不加密，谁都能冒充寄信的人。

## 攻击者和他们的能力

| 编号 | 攻击者 | 能做什么 | 假设做不到的 |
| --- | --- | --- | --- |
| W | 互联网上的任何人，也包括别的网站 | 往后台的地址发任何请求；让运营者打开他做的网页 | 拿到运营者的 Cookie 和登录链接 |
| R | 写后台里显示的东西的人：用户、别的服务器的运营者 | 名字、消息、说明的文字和文件的每个字节都由他定；他的服务器可以随时换掉一个文件 | 改后台的代码 |
| N | 网络上的人 | 看流量的大小和时间，拦下和改掉连接 | 伪造证书 |
| O | 一个有坏心的运营者，或者拿着他的会话的人 | 后台里能做的一切 | 进服务器的 shell |
| E | 读得到日志、备份或磁盘上一般文件的人 | 读，不能改；备份是加密的（[wp1-login](wp1-login.md) 的攻击者 E） | 读只有模块读得到的密钥文件 |
| D | 网页用到的第三方包的作者，或者偷到他账号的人 | 发布一个带恶意代码的新版本 | 改仓库里的锁文件 |

## 威胁、应对和测试

测试的路径相对于 `server/synapse-modules/tests/`，`*.test.ts`、`*.test.tsx` 在 `web/admin/test/`，“真浏览器”是 `tests/e2e/wp10/browser/console.mjs`（Chromium，对开发服务器）。

| 编号 | 威胁 | 攻击者 | 应对 | 测试 |
| --- | --- | --- | --- | --- |
| T1 | 没有登录就调后台的接口 | W | 会话由路由统一核对，接口自己漏不掉；用户的访问令牌不算 | `governance/test_contracts.py::test_no_route_of_the_backend_answers_without_a_session`（逐个调每一个登记的接口，以后加的也管得到）；`common/test_router.py::test_admin_user_tokens_do_not_count` |
| T2 | 别的网站借运营者的浏览器做事，或者把他的浏览器登录进别人的会话 | W | Cookie 是 `SameSite=Strict`，只发往 `/_usir/admin/`；写操作只收 JSON，并核对 `Origin` 和 `Sec-Fetch-Site`，换会话的那个接口也一样。同一个主域名下的别的网页，浏览器会替它带上 Cookie，但是读的接口什么都不改，应答也不许别的来源带着 Cookie 读 | `common/test_router.py::test_state_changes_from_other_sites_are_refused`、`test_state_changes_must_be_json`；`auth/test_admin.py::test_other_sites_cannot_log_a_browser_in`；真浏览器“a page under a sibling name cannot read the API or change anything, though the cookie goes along” |
| T3 | 把后台嵌进别的网页，骗运营者点 | W | `frame-ancestors 'none'` 和 `X-Frame-Options: DENY` | `governance/test_console.py::test_the_page_answers_with_strict_headers_and_is_never_cached`；真浏览器“another page cannot frame the console” |
| T4 | 名字、消息、说明里的文字被浏览器当成网页或脚本 | R | 一律按文本显示，不渲染消息里的 HTML；内容安全策略不许内联脚本，再加 Trusted Types，浏览器自己拒绝把文字当网页写进去 | `report-pages.test.tsx`“render what reporters and senders wrote as text”、`announcement-pages.test.tsx`“shows titles and bodies as text, never as markup”；`governance/test_console.py::test_no_script_of_the_page_can_turn_text_into_markup`；真浏览器“the browser refuses to turn text into markup in the console” |
| T5 | 后台所在的地址上，别的网页有漏洞：Synapse 自带的网页、别人发来的文件、官网 | W、R | 同一个地址上的网页是同源的，能以运营者的名义做事。入口代理只放行用到的几组地址，Synapse 自带的网页从外面打不开；除了 `/admin/`，放行的都关进沙盒，客户端接口里剩下的几页和别人发来的文件当网页打开时，脚本不运行，也不算同源。官网和后台同名时，每一页只放行构建时写进去的那份脚本（[0025](../adr/0025-official-website.md)） | `deploy/test_deploy_files.py::test_nothing_else_of_synapse_is_passed_on`、`test_no_page_but_the_back_end_runs_a_script`；`tests/e2e/wp10/media.py` 经入口代理取一个真的文件；冒烟的入口一项；`tests/e2e/wp1/two_servers.sh` 从外面换着写法去要 |
| T6 | 名字里夹着看不见的字符、改变方向的字符，或者长得像的字母，让运营者认错人 | R | 夹在页面自己的话中间的外来文字（社群和文件的名字、账号、举报人写的说明）各在自己的元素里，这些字符写成编号；账号和地址里不是 ASCII 的也写成编号 | `foreign.test.tsx`、`evidence.test.tsx`“cannot turn, hide or imitate anything”；`report-pages.test.tsx`、`directory-pages.test.tsx`“show what the reporter wrote apart from the page's own words” |
| T7 | 骗运营者停用、关闭错了对象，或者他自己点错 | R，失误 | 从举报直接打开要处理的账号、社群或服务器，不用抄 ID；处理以前写明是哪个社群：名称、群主、人数、建在哪台服务器上，建在本服务器上的只能关闭，别处的只能屏蔽（[0007](../adr/0007-admin-console.md) 的第 13 条）。不能撤销的、影响很大的操作先写明后果。停用账号、关闭社群要把 ID 再输入一遍。停用还要等申诉期过了；关闭的社群先冻结几天，这几天里点一下就能撤销，成员、消息和设置都还在，概况页一直列着正在关闭的是哪几个、什么时候解散。删除消息的按钮在解开的证据下面，先看过内容才按得到；有几条的，要自己勾是哪几条，旁边写着删掉以后会怎样。删除文件、屏蔽服务器要再点一次 | `report-pages.test.tsx`“leads to the community, its owner and who sent the messages, and back to it”、`community-pages.test.tsx`“decides what can be done with it”、`account-pages.test.tsx`“needs the account ID typed again, and cannot be undone”、`community-pages.test.tsx`“closes a community of this server only once the space ID is typed again”、`closing-communities.test.tsx`“are given back once the operator confirms it”、`overview-page.test.tsx`“names the communities that are being closed, while they can still be given back”、`message-deletion.test.tsx`“comes with the content of the evidence”、“says what becomes of what is picked”；`governance/test_accounts.py::test_deactivation_must_repeat_the_account_id`、`test_deactivation_waits_for_the_end_of_the_appeal_period`；`governance/test_communities.py::test_the_community_is_given_back` |
| T8 | 被举报的文件一打开就害人：网页、脚本、程序，或者冒充成图片 | R | 模块给出的只是字节，写明是附件、不许当网页打开。网页按字节认类型，只在内存里显示认得的图片、声音和视频；别的只能保存，名字固定以 `.bin` 结尾，双击不会运行 | `governance/test_media.py::test_the_operator_gets_the_bytes_and_nothing_that_says_what_they_are`；`governance/test_console.py::test_a_reported_file_can_be_shown_from_memory_and_never_run`；`file-entry.test.tsx`“of no kind the page knows can only be saved, under a name that runs nothing” |
| T9 | 让被举报的人知道有人在查他：运营者一看，他的服务器就收到请求 | R | 本服务器没有的文件不自动去取，先说明对方会知道，再点一次才取。消息里的网址不是链接，网页的内容安全策略也只许连本站，所以运营者的浏览器哪里都不去 | `governance/test_media.py::test_another_server_is_asked_only_when_the_operator_says_so`；`file-entry.test.tsx`“is asked for there only when the operator says so”；`evidence.test.tsx`“are no link when the address is another's: the operator's browser goes nowhere” |
| T10 | 给运营者看的和当初发的不是同一个：换掉文件，编造证据 | R | 证据的核对结果如实写出，没有核对的写明只是线索（[0003](../adr/0003-report-evidence-decryption.md)）。收到举报时在本服务器上的文件当时就留下一份；加密的文件由网页核对 SHA-256，对不上的不显示；没有加密、又不是留下的，写明核对不了 | `file-entry.test.tsx`“is said to be another one when it is not what the message was sent with”；`governance/test_kept.py::test_the_file_kept_for_the_report_comes_first`；`report-pages.test.tsx`“say in words why a check failed” |
| T11 | 运营者翻看别人的私聊，不留痕迹 | O | 举报的详情里没有内容。内容和文件都要点了、确认了才给，每次都记进治理日志，记不下来就不给 | `governance/test_reports_admin.py::test_a_report_shows_the_check_results_without_content`、`test_decrypting_shows_the_content_and_is_recorded`；`governance/test_media.py::test_nothing_is_shown_that_is_not_in_the_log` |
| T12 | 做了事不认账，或者进来过没人知道 | O | 每次改动都写进治理日志：时间、谁、对什么、做了什么、备注，记不下来就不做：举报、屏蔽名单、公告这些，改动和记录在同一个事务里；要 Synapse 做的，还有邀请码、可调的数值和登录保护口令，先记再做。每次登录和退出后台也写，记不下来就不让进。经命令行来的一样，所以拿着签链接的密钥从哪里登录都看得见。接口里没有改和删，日志一直保留。在目录里做的由目录自己记，见 [wp10-directory](wp10-directory.md) 的 T22 | `governance/test_actions.py::test_the_log_says_who_did_what_and_when_newest_first`、`test_the_contract_names_every_action_of_governance`；`governance/test_logged_changes.py::test_what_cannot_be_logged_is_not_done`、`test_no_operation_is_left_out`；`auth/test_admin.py::test_what_cannot_be_logged_is_not_done`、`test_no_change_is_left_out`、`test_changes_go_into_the_governance_log`、`test_who_logs_in_and_out_is_in_the_governance_log`、`test_nobody_gets_in_when_the_login_cannot_be_recorded` |
| T13 | 会话落到别人手里：电脑丢了，人离开了，用的是公用的电脑 | O | 会话 8 小时到期，不延长；点“退出”马上结束。概况页列出现在登录着的每一个：名字、什么时候登录的、哪一个是自己；已经退出的和到期的，治理日志里都有（T12）。一个按钮或者 `usir-admin logout-operators` 结束所有人的会话，自己的也算，因为别人拿到的可能正是它；以前签发的链接一起作废，抢先拿到链接的人也进不来；用户的登录不受影响（[0007](../adr/0007-admin-console.md) 的第 3 条）。签发链接的密钥也落到了别人手里时要换掉它，用旧的签发的链接和登录着的会话随着失效（[wp1-login](wp1-login.md) 的 T57） | `auth/test_admin.py::test_sessions_end`、`test_logging_out`、`test_who_else_is_logged_in`、`test_ending_every_session`、`test_ending_every_session_voids_the_links_made_before`、`test_replacing_the_link_key_ends_the_sessions`；`session.test.ts`；`overview-page.test.tsx`；真浏览器“logging out ends the session”“ending every login ends the operator's own”“a link made before that no longer opens the console” |
| T14 | 从浏览器里读到能登录的东西 | R、W | Cookie 是 `HttpOnly`，网页拿不到；链接里的令牌一打开就从地址栏和历史里去掉，才发出去；网页只存运营者换过的语言，没有换过就什么都不存，本身也不缓存，不把自己的地址告诉别的网站 | `app.test.tsx`“takes the token out of the address before it sends it, then shows who is logged in”；真浏览器“scripts cannot read the session cookie”“nothing is kept in web storage”“the browser keeps that choice and nothing else”“going back and forth finds no link in the history” |
| T15 | 从日志、数据库或备份里读到会话、链接或者举报的内容 | E | 数据库只存会话的散列；链接的令牌在 `#` 后面，不进任何日志；举报的内容用单独的密钥封存；日志里只有编号和条数，没有内容和备注 | `auth/test_admin.py::test_the_database_holds_neither_cookie_nor_key`；`governance/test_reports.py::test_the_evidence_key_binds_the_content_to_its_report`、`test_the_log_has_counts_only`；`governance/test_kept.py::test_the_log_names_no_file` |
| T16 | 网页里带进第三方的脚本、统计或字体，把看到的发出去 | D | 网页只连本站（官方服务器的另加目录），什么第三方服务都不用；运行时只有 Preact 一个依赖。依赖写死版本和完整性散列，构建时不运行它们的安装脚本，基础镜像按摘要固定 | `governance/test_console.py::test_other_origins_are_only_ever_added_to_connect_src`；`licenses.test.ts`；真浏览器“the page calls nothing but the admin API: …” |
| T17 | 把运营者引到不加密的 HTTP 上，读走会话 | N | 80 端口只跳转到 HTTPS；Cookie 是 `Secure`；`Strict-Transport-Security` 让来过的浏览器一年内只用 HTTPS，证书不对时点不过去 | `governance/test_console.py::test_plain_http_is_over_where_the_server_has_https` |
| T18 | 管官方的目录：拿别的服务器的断言，用偷来的断言，在别的网页上借运营者的断言 | W、N | 断言由模块用 Ed25519 签，写明由谁签、给谁、什么时候到期，5 分钟，不超过会话的到期时间；只有配了密钥的服务器有。它只在网页的内存里，不带 Cookie；目录只让后台所在的来源读它的应答 | `governance/test_assertions.py::test_the_directory_accepts_what_the_module_signs`、`test_assertions_never_outlive_the_backend_session`、`test_servers_without_the_key_have_no_such_route`；`server/directory/tests/admin.rs` 的 `only_assertions_of_the_official_server_open_the_admin_api`、`only_the_backend_origin_reads_the_answers`；`directory.test.ts`“calls the directory with the module's assertion, and without cookies or referrer” |
| T19 | 从目录那边查出是哪个运营者 | E | 断言里只有会话编号的散列，没有名字；目录的日志和记录里也只有它。“目录的操作记录”一页写出名字，靠的是网页拿编号去问自己的服务器，名字不发给目录 | `governance/test_assertions.py::test_session_ids_name_backend_sessions_not_people`；`directory-log.test.tsx`“says who did what, when and to what” |
| T20 | 很大、很怪的内容让举报的队列打不开，坏人的举报就没有人处理 | R | 一条举报最多 20 条证据，每条有长度和层数的上限；过长的名字截断；一页的大小有上限，放不下就少放几条 | `governance/test_handover.py::test_twenty_of_the_longest_messages_are_handed_over`；`server/directory/tests/admin.rs` 的 `a_page_of_large_reports_has_fewer_of_them`；`evidence.test.tsx`“have a name that cannot flood the page, nor turn the words around it” |
| T21 | 借网页的地址读服务器上别的文件 | W | 构建出来的文件在启动时读进内存，只认构建会产生的类型，跳过隐藏文件和符号链接；请求时不碰磁盘 | `governance/test_console.py::test_only_the_files_of_the_build_are_loaded` |
| T22 | 用错的链接一直试：猜中一个，或者让运营者自己也登录不了 | W | 令牌带 HMAC-SHA-256，猜不出来；只有错的才计数，对的从不被挡 | `auth/test_admin.py::test_tampered_links_fail`、`test_only_refusals_are_rate_limited` |
| T23 | 两个运营者同时处理同一件事，后一个盖掉前一个 | 失误 | 处理过的举报、改过状态的社群答“已经有人处理”，页面照实说，再读一次 | `report-pages.test.tsx`“says when another operator got there first”、`directory-pages.test.tsx`“say when another operator got there first” |
| T24 | 改一个数值，就让服务器删掉以前的内容，或者跳过申诉期：拿到会话的人做的，或者运营者打错了一个数字 | O，失误 | 把保存期改短，7 天以后才生效，比会话长得多；在那以前仍按原来的，概况页和设置页都写着，点一下就能收回。从备份恢复以后，这 7 天从头数。申诉期最短 7 天。只给测试用的数值（一天有多长），后台不列出，也不收。写在服务器上的配置里的不受这些限制 | `common/test_tunables.py::test_a_lower_value_that_deletes_something_waits_a_week`、`test_another_lower_value_waits_from_when_it_was_set`、`test_after_a_restore_a_lower_value_waits_anew`；`retention/test_retention.py::test_a_shorter_range_deletes_nothing_for_a_week`；`governance/test_accounts.py::test_nobody_sets_the_appeal_period_below_a_week`；`auth/test_admin.py::test_what_only_tests_change_is_neither_listed_nor_changed`；`overview-page.test.tsx`“names what will soon be kept for less time, while it can still be taken back” |
| T25 | 运营者以为暂停了骚扰别人的账号，受害的人就安全了，其实改过的 App 还能在已有的私聊里接着发 | 失误 | 官方 App 在账号暂停以后自己停下私聊（[wp5-dm](wp5-dm.md) 的 T30）。暂停的表单上写明：改过的 App 可以接着发，因为已有的私聊里消息在两部手机之间直接传，不经过服务器；该请受骚扰的人在 App 里拉黑它。自建服务器的说明里也写了。为什么断不了见 [wp10-governance](wp10-governance.md) 的 R9 | `account-pages.test.tsx`“suspends with a note; the answer replaces the entry” |
| T26 | 会话结束以后，从浏览器的历史里看出谁被举报过、被处理过：别人用同一台电脑，或者历史同步到了别的设备 | E | 地址里只有是哪一页，历史里另有一个数字。那一页是关于谁的只在网页的内存里，退出登录、会话到期或者重新载入以后就没有了（[0007](../adr/0007-admin-console.md) 的第 13 条） | `places.test.ts`“write a page and a number into the browser's history, and no ID”、“are forgotten at the end of the session, and when the console is loaded again”；`app.test.tsx`“leads from a report to an account and back, and writes no ID down”；真浏览器里的 `tests/e2e/wp10/browser/governance.mjs`“neither the address nor the browser's history has an ID” |
| T27 | 拿一个账号去查它举报过谁，好报复它 | O | 举报的详情里写着举报人，因为处理时要用到；但是只列得出关于一个账号的举报，列不出它提交的。查一个账号和一个社群时，答的都是运营者在服务器上本来看得到的，私聊和不认识的房间答得一样 | `governance/test_reports_admin.py::test_whoever_reports_is_not_found_by_it`；`governance/test_known.py::test_everything_else_is_not_found_and_answers_the_same` |
| T28 | 后台或者浏览器以后有了新的漏洞，互联网上谁都能来试；偷到会话或者链接的人在自己的电脑上就能用 | W、O | 运营者的地址固定时，`install.sh --admin-from` 写明哪些地址和网段打得开。别的地址去要后台的网页和接口、目录的管理接口，得到的都是 404 `M_UNRECOGNIZED`，带着有效的会话也一样；在入口代理上就拦下，到不了模块。看的是连接本身的地址，不看请求自称的。路径按解析以后的算，换写法绕不过，带 `..` 的一律不转。这台服务器自己总是进得去：命令行和自检靠它，写错了地址把自己挡在外面的，在服务器上再运行一次就改回来。写错的地址安装脚本不收 | `deploy/test_deploy_files.py::test_the_back_end_is_there_for_the_addresses_named_only`、`test_both_ingress_proxies_have_the_same_rules`；`deploy/test_directory.py::test_the_site_has_the_two_apis_and_nothing_else`；`deploy/test_admin_from.py::test_every_address_is_told_from_what_is_none`；`deploy/test_selfcheck.py::test_a_back_end_for_some_addresses_is_not_there_for_others`；冒烟的入口一项；`tests/e2e/wp1/two_servers.sh` 从写明的和别的地址各去要一遍 |
| T29 | 从寄给运营者的信里看出谁被举报、是谁举报的；照着它写一封假的，把运营者引到冒充的后台去 | N，经手邮件的服务商 | 信里只有几条在等、其中“伤害未成年人”的有几条、最早的一条是哪天收到的，没有账号、社群、别的理由和内容。信里没有要点开的链接，登录照常在服务器上签发，部署说明写明带链接、要人登录的不是它发的。邮箱不进日志。它写在服务器的配置里，后台里看不到也改不了，拿着会话的人不能把信引到自己那里；他能关掉这些信，治理日志里有（[0007](../adr/0007-admin-console.md) 的第 14 条） | `governance/test_letters.py::test_a_letter_names_nobody_and_nothing`、`test_the_letter_is_whole_in_both_languages`、`test_numbers_only_get_into_a_letter`；`auth/test_service.py::test_the_others_write_to_the_operator_through_a_hook`；`integration/test_synapse.py::test_the_operator_hears_of_new_reports`（真的 Synapse 和邮件服务器的替身） |
| T30 | 把运营者的邮箱刷满，或者让他听不到新来的：一直举报，用错的时间，让目录不回答 | R | 每天最多一封，来多少条都一样；“伤害未成年人”的不等满一天，但是离上一封至少 6 小时，一直编造这类举报，一天也最多四封。只问有没有比上一封更新的；从未来来的举报不算，目录说的时间最多算到现在，记着的时间在未来的不认，所以谁的时钟错了都不会让后来的不算新的。目录不回答，信照发。信寄出去了、还没有记下来模块就重启，同一封会再来一次：这只在数据库正好出错时才有，举报的人造不出来 | `governance/test_letters.py::test_one_a_day_at_most`、`test_harm_to_a_minor_does_not_wait_for_the_next_day`、`test_reports_of_harm_to_minors_all_day_long_bring_a_few_letters`、`test_nothing_new_brings_no_letter`、`test_a_clock_that_was_wrong_silences_nothing`、`test_a_directory_whose_clock_is_ahead_hides_nothing`、`test_a_directory_that_does_not_answer_holds_no_letter_up`、`test_what_came_in_while_the_directory_was_silent_is_told_of_later` |
| T31 | 拿到会话的人借“写给账号主人的话”骗人：暂停一个账号，关闭一个社群，或者删除一条被举报的消息，写上假的客服、要助记词、解封要付钱的链接 | O | App 把这段话放在单独的一栏，标题写明是运营者写的，和 App 自己的说明分开；只当作文字显示，里面的链接点不开。这段话的前面由 App 自己写一行：运营者用不着 12 个词、密钥文件、恢复密钥、恢复密码、登录保护口令和验证码，谁来要都不要给；话写得再长也先看到这一行。怎样申诉由 App 自己写：官方服务器的到官网上去看，别的服务器的去找它的运营者，怎样找到他见 T35。每次暂停、关闭、删除和写的话都记进治理日志（`account.suspend`、`account.tell`、`community.close`、`community.tell`、`report.delete_messages`、`report.tell_sender`），恢复账号、撤销关闭以后就问不到了；删除消息时写的话手机不存，改掉以后就看不到原来的。账号停用、社群解散以后，这段话留在主人的手机上，改不了也撤不回来（R13） | App 的 `read_only_page_test.dart`“reads the words of the operator as theirs”、`closing_page_test.dart`“says since when, which rule, and what the operator wrote”、`deletion_page_test.dart`“says when, which rule, and what the operator wrote”；`governance/test_accounts.py::test_nothing_of_a_lifted_suspension_comes_back`、`test_the_owner_learns_that_the_account_is_suspended_and_why`；`governance/test_communities.py::test_nothing_of_a_closing_that_was_taken_back_comes_back` |
| T32 | 让服务器停下来，或者让人登录不了，而运营者一直不知道：一直上传文件把磁盘填满；把当天的短信刷完；或者备份、证书、发信的账号早就坏了，没有人看得出来；或者他留的邮箱写错了一个字母，信都寄给了不认识的人 | R，失误 | 每个账号、每个社群能放多少有上限（[0007](../adr/0007-admin-console.md) 的第 9 条）。服务器每小时看一次磁盘、备份和证书，快出事时写在概况页最上面，并寄信给运营者，没有处理好的每周再说；数据库已经因为磁盘满了停下时，信照样寄得出。信里只有服务器名、还剩多少、上一次备份和证书到期的日子（第 17 条）。验证码连着三次发不出去、当天的短信用完了，也写在概况页最上面，短信的另外寄信；收件人被拒的不算，不然谁都能填几个不存在的地址，让服务器白白报一次（第 18 条）。留了邮箱、改了发信的设置，安装脚本装完就往那里寄一封试试，写明寄给了谁、没有收到怎么办；寄到陌生人那里也只看得到服务器名（第 19 条）。拿着会话的人能关掉这些信，治理日志里有，概况页照样写着 | `governance/test_condition.py`；`auth/test_deliveries.py`；`deploy/test_updates.py::test_the_operator_gets_an_email_once_anything_about_mail_is_set`；`auth/test_mail.py::test_the_email_to_try_the_way_says_no_more_of_the_server_than_its_name`；`deploy/test_backup.py::test_the_server_is_told_when_the_last_backup_is_from`；`deploy/test_deploy_files.py::test_the_module_watches_the_certificate_of_every_name_that_the_proxy_answers_to`；`overview-page.test.tsx`“puts what needs the operator first on the page, with what to do about it” |
| T33 | 拿到会话的人发一条假的公告，每个人的 App 打开时都弹出来：写上假的客服、要 12 个词、让人去别处登录 | O | 公告和 App 自己的话分开：页面写明是哪台服务器的运营者发的，里面的链接点不开，前面同样由 App 自己写明运营者用不着什么（T31）。发布、修改和撤下都记进治理日志（`announcement.publish` 等）；别的运营者自己的 App 里也会弹出来，不对的马上撤得下。已经看过的收不回来 | App 的 `announcements_page_test.dart`“says first what no operator needs, however long they are”、`new_announcements_test.dart`“comes before the tabs until the user has seen it”；`governance/test_logged_changes.py::test_what_cannot_be_logged_is_not_done` |
| T34 | 拿到会话的人把社群里的消息成批删掉，或者悄悄去掉对自己不利的那几条 | O | 只能删举报里附上、这台服务器自己核对属实的，还要在建在这台服务器上的社群的频道里。凑一条举报要另有一个在社群里的账号，一个账号一天最多举报 20 次（可调数值），一次最多附 20 条。删除不会悄悄发生：每部手机上那个位置都写着是服务器的运营者删的，治理日志先记下来才删，举报里留着原来的内容，几天以后也查得到。端到端加密的消息，已经收到的手机不听它的。能做的只有删，改不了别人写的话（[0007](../adr/0007-admin-console.md) 的第 20 条） | `governance/test_messages.py::test_only_messages_that_were_reported`、`test_only_what_this_server_found_to_be_real`、`test_only_in_the_communities_of_this_server`、`test_only_with_the_admin_session`、`test_what_was_kept_for_the_report_stays`；`governance/test_logged_changes.py::test_what_cannot_be_logged_is_not_done`；`tests/e2e/wp10/message_deletion.py` |
| T35 | 拿到会话的人把“联系方式”换成自己的：账号被暂停、忘了登录保护口令的人照着写信去，对方装成运营者，要 12 个词、验证码，或者要钱 | O | 这里只放得下一个邮箱和一个 https 网址，写不进别的话；格式不对的，手机上的核心库也当作没有留。App 写明是运营者自己留的、没有核实过，同一页上由 App 自己写着和 T31 里一样的那一句：运营者用不着 12 个词、密钥文件、恢复密钥、恢复密码、登录保护口令和验证码，谁来要都不要给。只能复制，点不开（T31）。概况页写着现在留的是什么，不是自己的一眼看得出来；每次改动记进治理日志（`contact.set`，不记写了什么）。官方服务器上的人，App 请他们去的是官网，不是这里。照着写过信的收不回来 | `governance/test_contact.py::test_only_an_operator_changes_it`、`test_what_could_be_read_in_two_ways_does_not_fit`、`test_the_log_says_who_and_not_what`；`core/usir-core/src/server/tests.rs::how_a_server_says_to_reach_its_operator`；App 的 `operator_contact_test.dart`“has a row for each of the ways that there are”、`read_only_page_test.dart`“gets to know how to reach the operator”“reads once what no operator needs”；`overview-page.test.tsx`“shows how users reach the operator now, so that a wrong address is seen” |

## 接受的剩余风险

- R1 运营者的权限都一样大，没有“只能看举报”这样的分级。首版的服务器多半只有一两个运营者，分级要到有人需要时再做。名字由签发链接的人写，所以日志分得清谁是谁，靠的是各用各的链接（部署说明写明）。
- R2 拿着会话的人，在它到期以前（最多 8 小时）能做后台里的一切，看过的内容收不回来。大多数改动撤得掉：暂停能恢复，屏蔽能解除，隔离能放行，停用要等申诉期，关闭社群最少 3 天以后才解散、在那以前能撤销（T7），改短保存期要等 7 天（T24）。马上生效、又撤不掉的有删除文件，删除被举报的消息（T34），还有关掉一个账号的登录保护口令；屏蔽一台服务器移出的人，解除以后要自己回来。运营者的电脑被人控制、浏览器装了恶意的扩展，也是这样。登录没有第二道验证：能签发链接的人本来就有服务器的 shell。他登录着的时候，概况页的列表里看得到；名字是签发链接时写的，抢先打开链接的人显示的是链接主人的名字，所以要看时间和个数。他退出了、到期了，治理日志里还有他什么时候登录过。发现以后结束所有人的会话（T13），再从治理日志里看他改过什么；以前签发的链接靠时间作废，所以在这以后服务器的时钟要是被拨回到那以前，还没有用过、没到 15 分钟的那一个又能用，担心这一点的换掉签链接的密钥，它不看时钟（[wp1-login](wp1-login.md) 的 T57）；他在那以前为目录取的断言，最多还能用 5 分钟（T18）。
- R3 登录链接谁先打开谁登录。被别人先用掉的，运营者自己打不开，看得出来，部署说明写了这时怎么办。
- R4 退出后台、结束所有人的会话是先做再记的：不该在后台里的人要马上出去，日志写不进去的时候也一样。中间数据库正好出错，就会有一次没有记录，后台会报错；他登录的那一条还在。别的都不会漏（T12），目录里做的也不会；反过来，先记了、没有做成的，日志里会多一条，再做一次又有一条。
- R5 治理日志防的是经后台和命令行做事的人。有 shell 的人能直接改数据库，日志挡不住他。
- R6 浏览器自己的图片、视频解码可能有漏洞。解码放在浏览器里，是因为它本来就关在沙箱里，模块的进程没有这一层（[0007](../adr/0007-admin-console.md) 的“理由”）。运营者的浏览器要保持最新。
- R7 不用我们的入口代理、自己搭代理的部署方，要自己照着放行名单和沙盒的规则配（T5）。安装脚本装出来的都有。
- R8 网页在服务器上构建，用到约一百个 npm 包。锁文件保证装的是我们见过的那一份，挡不住我们在更新依赖时没看出来的坏版本（D）。更新依赖时逐个看改了什么。锁住的版本后来被查出漏洞，每天的流水线会查到，开一个 issue（`.github/workflows/advisories.yml`）；还没有公告的漏洞谁也查不到。
- R9 备注由运营者自己写，治理日志又一直保留：写进去的姓名、号码删不掉。写备注的地方和部署说明都提醒不要写。
- R10 有的内容本来就不该被任何人看到，运营者处理举报时却要看。是否看、怎么保护看的人，由运营者自己安排；页面不自动显示任何内容，这是能做到的。
- R11 后台默认从互联网上任何地方都连得到，守住它的是 T1、T2 和 T22。地址固定的运营者可以限制（T28），默认不限制，因为多数人的地址会变，先挡住的往往是自己。限制了也只是多一层：和运营者用同一个公网地址的人都算在里面。它看的是连到这台服务器的地址，所以前面另有负载均衡的部署用不了，要在那里自己限制 `/admin`、`/_usir/admin/`，还有目录域名下的 `/admin/`。
- R12 信可能到不了：没有设邮件服务器，进了垃圾邮件，邮件服务器坏了（概况页和自检写明，T32），邮箱写错了、装的人又没有去看试寄的那一封，或者有人在后台里关掉了它。部署说明写明没有邮件服务器的每天自己看一次概况页，收得到信的也隔几天看一次。经手邮件的服务商看得到这台服务器有几条举报在等、有没有“伤害未成年人”的、哪几天来过新的，也看得到磁盘快满了、好几天没有备份（T32）。
- R13 运营者写给主人的话，在账号停用、社群解散以后留在主人的手机上：那时手机再也问不到服务器，写错的、拿到会话的人写的，都改不了，也撤不回来（T31）。停用要等申诉期过了才行，关闭的社群最少 3 天以后才解散，在那以前改得掉。公告也一样，撤下以后看过的人已经看过了（T33）。

## 后续工作

- 现在没有。

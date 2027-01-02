# WP10 威胁模型：公开的社群目录

- 负责方：wp10
- 范围：目录服务（`server/directory`）的公开接口、举报队列和管理接口，它怎样和官方服务器装在一起，还有每台服务器上替用户搜索、替群主上架的那一段（模块的 `directory`）。后台怎样用它的管理接口见 [wp10-console](wp10-console.md) 的 T18、T19，举报的提交和转交见 [wp10-governance](wp10-governance.md)
- 依据：需求 R03-07、R06-04、R06-07、R06-08、R10-04、R10-07、R10-08；[ADR 0024](../adr/0024-official-directory.md)；`contracts/http/directory.yaml`；做法和各项限额写在 [server/directory/README.md](../../server/directory/README.md)
- 日期：2026-12-24

## 要保护的资产

| 编号 | 资产 | 为什么要紧 |
| --- | --- | --- |
| D1 | 列出来的社群是真的 | 一个社群只能由它自己的服务器、照群主的意思上架，别人不能替它上，也不能让它下 |
| D2 | 项目方下架和拒收的决定 | 违法的内容不能换个样子又回来 |
| D3 | 举报队列里的内容 | 有被举报的消息和发消息的账号，是目录里唯一不公开的东西 |
| D4 | 谁在搜什么 | 看得出一个人的兴趣，还有他的地址 |
| D5 | 同一台机器上的官方服务器 | 所有账号都在那里，目录处理的却是互联网上任何人送来的东西 |
| D6 | 别的服务器 | 目录会去连别人写的名字，不能被借去探测内网、刷别人的服务器 |

## 参与方和信任边界

```text
App ──> 自己的服务器：模块转发搜索、代为提交 ──HTTPS──> 入口代理 ──> 目录 ──套接字──> 它自己的 PostgreSQL
官方服务器后台的浏览器 ──HTTPS，带模块签的断言──> 入口代理 ──> 目录的 /admin/v1
社群所在的服务器 <──HTTPS，只连公网地址── 目录：来取上架的资料，来取举报的详情
```

- 目录相信自己取回来、核对过的东西，不相信提交的人说的话。
- 各台服务器：不可信。名片、成员数和举报里的核对结果都是它们自己说的。
- 官方服务器的模块和后台：可信。目录里只有它的公钥，没有它的任何秘密。
- 用户的 App 从不直接连目录。

## 攻击者和他们的能力

| 编号 | 攻击者 | 能做什么 | 假设做不到的 |
| --- | --- | --- | --- |
| W | 互联网上的任何人 | 对公开的接口发任何请求，写任何服务器名，从很多地址发 | 伪造 TLS 证书 |
| S | 恶意的服务器 | 自己的名片、建房事件和每个应答的字节都由它定；拖着不答、答很大、跳转到别处；让自己的名字解析到任何地址 | 做出一个哈希等于别人空间编号的建房事件 |
| L | 坏的群主 | 上架诈骗、违法的社群，被下架以后再来 | |
| P | 利用漏洞控制了目录进程的人 | 目录能做的一切 | 从容器里出来 |
| E | 读得到日志、数据库或备份的人 | 读；备份是加密的 | |

## 威胁、应对和测试

Rust 的测试相对于 `server/directory/`，Python 的相对于 `server/synapse-modules/tests/`。两台真实服务器上的测试是 `tests/e2e/wp10/directory_loop.py`、`directory_admin.py` 和 `handover.py`，安装出来的由 `tests/e2e/wp1/two_servers.sh` 每晚测。

| 编号 | 威胁 | 攻击者 | 应对 | 测试 |
| --- | --- | --- | --- | --- |
| T1 | 替别人的社群上架，或者把别人的社群说成自己的 | W、S | 提交里说的只有服务器名和空间编号，资料由目录自己去那台服务器取。建房事件的哈希要等于空间编号，建房的人要属于这台服务器 | `server/directory/tests/directory_loop.rs::foreign_servers_cannot_list_other_spaces`；`server/directory/src/event.rs::another_server_cannot_list_it`、`a_forged_sender_changes_the_hash`；`server/directory/tests/create_event_fixtures.rs::room_ids_match_synapse` |
| T2 | 让别人的社群下架 | W | 替它提交，只会让目录再去取一次，结果不变。几次取碰在一起时，以最晚开始的那一次为准，所以群主刚上架时别人也在提交，取到的旧样子不会盖掉新的。服务器连续 7 天连不上才下架，回来以后自动恢复 | `server/directory/tests/order.rs::what_was_not_listed_earlier_stays_once_it_is`；`server/directory/tests/directory_loop.rs::daily_recheck_404_and_seven_days_unreachable`；`server/directory/src/worker.rs::seven_days_unreachable_delists_and_recovery_relists` |
| T3 | 上架诈骗、违法的内容 | L | 名称、简介和标签先过关键词，大小写、全角半角、夹着的空格和标点、繁体简体都不影响，命中的等人审核，回答和收录了的一样；通过的是当时的内容，改了再审。上架以后可以被举报、下架 | `server/directory/tests/directory_loop.rs::keyword_hits_go_to_review`、`both_ways_of_writing_chinese`；`server/directory/src/text.rs::keyword_filter` |
| T4 | 下架、拒收以后换个写法又回来 | L、S | 下架的一直是下架的，直到运营者恢复。拒收一台服务器，管它的所有端口，`*.` 管整个域名；服务器名只收小写。已经在路上的提交也照新的决定和新的关键词算；晚到的旧样子，不会让群主已经下架的再露出来 | `server/directory/tests/admin.rs::a_refused_server_does_not_come_back_under_another_name`、`a_removed_community_stays_removed_when_its_server_is_let_in_again`；`server/directory/tests/directory_loop.rs::changes_reach_submissions_that_are_on_their_way`；`server/directory/tests/order.rs::a_new_keyword_counts_for_what_comes_in_at_the_same_time`、`what_was_listed_earlier_does_not_come_back` |
| T5 | 借目录去连内网，包括同一台机器上的数据库和 Synapse | S | 只连公网地址，解析出来的每个地址都先过滤，跳转的每一跳也一样，地址换个写法也认得出；取资料不跟随跳转；不走代理。过滤的和去连的是同一次解析的结果，先解析成公网地址、再改成内网地址（DNS 重绑定）没有用。例外只有同一台机器上的那台服务器，写死在配置里，别的名字指到那里也不连 | `server/directory/tests/fetch_safety.rs::internal_addresses_are_never_fetched`、`the_way_to_the_own_server_is_for_it_alone`、`large_and_redirected_answers_are_refused`；`server/directory/src/net.rs::public_addresses`、`only_the_public_addresses_of_an_answer_count`、`the_connection_goes_to_the_address_that_was_checked`、`no_redirect_leads_inside` |
| T6 | 拖着不答、答得很大、套得很深，占住目录的内存和位置 | S | 每次拉取从头到尾有一个总的时限，应答和层数有上限；新的提交和每天的复查各有各的位置，上次没答的排在后面；举报的详情一次只拆一份 | `server/directory/tests/limits.rs::a_pull_has_one_time_limit_over_all_its_steps`、`slow_submissions_do_not_hold_up_the_daily_pulls`、`a_request_body_has_a_time_limit`；`server/directory/tests/fetch_safety.rs::slow_answers_are_cut_off`；`server/directory/src/canonical.rs::nesting_stops_at_128_levels` |
| T7 | 用别的服务器的名字，把它的份额用光，让它上不了架、交不了举报 | W | 限额先按来问的地址算，IPv6 按 /64，一个 /48 合起来四份。按服务器名的总数放得宽，只防有人借目录去刷它 | `server/directory/tests/limits.rs::submissions_in_its_name_do_not_shut_a_server_out`、`announcements_in_its_name_do_not_shut_a_server_out`、`one_caller_cannot_fill_the_database_with_reports`；`server/directory/src/ratelimit.rs::ipv6_counts_per_64_and_a_48_as_a_few_callers` |
| T8 | 借目录去刷别的服务器 | W | 对同一台服务器，每小时取多少次、同时等着多少次都有上限；它答“太频繁”就放慢 | `server/directory/tests/limits.rs::pickups_from_one_server_are_limited`；`server/directory/tests/directory_loop.rs::a_server_that_is_asked_too_often_is_asked_more_slowly` |
| T9 | 编造举报，或者用举报塞进别的东西 | W、S | 凭口令回头去那台服务器取，取不到就丢；逐个字段检查，只留约定里有的；只留目录知道的社群的；同一条只留一次 | `server/directory/tests/reports.rs::forged_announcements_are_dropped`、`reports_the_directory_has_no_business_with_are_dropped`、`a_report_is_picked_up_once`；`server/directory/src/reports.rs::copies_are_checked_field_by_field` |
| T10 | 举报人或者消息的密钥落到目录里 | S | 交给目录的那份本来就没有；误带了也不留 | `server/directory/tests/reports.rs::the_queue_keeps_no_message_key_and_no_reporter`；`server/directory/tests/privacy.rs::no_accounts_or_addresses_in_database_or_log` |
| T11 | 目录看出是谁在搜什么 | 目录的运营者、E | 搜索由用户自己的服务器转发，只带搜索的几个字段，没有账号和地址；搜索词在正文里，不进网址，也就不进日志。来问的地址只作为带密钥的哈希放在内存里，重启就换 | `directory/test_forwarder.py::test_search_forwards_only_the_search_fields`、`test_search_text_stays_out_of_the_url`；`server/directory/tests/privacy.rs::no_accounts_or_addresses_in_database_or_log` |
| T12 | 不是后台的人用管理接口 | W、S | 每个请求都要官方服务器签的断言，5 分钟到期；没有配公钥的目录一律拒绝。每次改动和它的记录在同一个事务里，记不下来就不改 | `server/directory/tests/admin.rs::only_assertions_of_the_official_server_open_the_admin_api`、`without_an_admin_section_everything_is_refused`、`a_change_that_cannot_be_recorded_is_not_made`；`server/directory/src/admin.rs::every_check_refuses` |
| T13 | 从目录的漏洞打到官方服务器 | P | 目录在自己的容器和自己的网络里，普通用户，只读的根文件系统，没有权能；连不到这台机器上只听 127.0.0.1 的数据库、Synapse 和中继。它有自己的 PostgreSQL，配置里没有秘密 | `deploy/test_directory.py::test_the_directory_runs_apart_from_the_other_services`、`test_its_database_has_no_network_and_no_password` |
| T14 | 从目录的域名碰到别的接口 | W | 入口代理只转 `/v1/` 和 `/admin/v1/`，正文最多 1 MiB，别的答 404；来问的地址由代理写，请求自己带的不算 | `deploy/test_directory.py::test_the_site_has_the_two_apis_and_nothing_else`；`two_servers.sh` 从外面换着写法去试 |
| T15 | 目录被控制以后去骗各台服务器和它们的用户 | P | 每台服务器把目录的回答当外来的东西检查：不合格的条目和分类丢掉，被本服务器屏蔽的去掉。加入社群时走的是服务器之间的正常核对，和目录说了什么无关 | `directory/test_forwarder.py::test_cards_that_name_no_community_are_dropped`、`test_search_leaves_out_what_this_server_does_not_deal_with`、`test_categories_that_break_the_contract_are_not_served` |
| T16 | 没有上架的社群被目录知道 | 目录的运营者 | 服务器只提交群主上架了的，别的社群连名字都不提；目录来问没有上架的，答的和不存在的一样 | `directory/test_submitter.py::test_communities_that_are_not_listed_are_never_named`；`directory/test_listing.py::test_listing_endpoint_answers_404_for_everything_else` |
| T17 | 依赖或基础镜像里带进恶意代码 | 上游 | 依赖写死版本，流水线查漏洞公告、许可和来源；运行的镜像里没有 shell 和包管理器，按摘要固定；在官方服务器上从签过名的代码编译（[0022](../adr/0022-signed-server-releases.md)） | `directory` 流水线的 `cargo deny`；`deploy/test_images.py::test_an_image_is_named_after_all_it_is_built_from` |
| T18 | 从提交的回答里看出不该看的：命中了哪个关键词，一个名字指到的内部地址上有没有东西 | W、S、L | 回答只说收下了、没有上架或者没有取到。留给人审核的和收录了的一样；不许连的地址和连不上的服务器一样。`taken` 和 `not_listed` 说的，谁都能直接去问那台服务器 | `server/directory/tests/directory_loop.rs::keyword_hits_go_to_review`；`server/directory/tests/fetch_safety.rs::internal_addresses_are_never_fetched` |
| T19 | 不相干的人从自己的服务器问出一个社群有没有上架、为什么没有被收，或者一个空间在不在这台服务器上 | 自己服务器上的用户 | 目录的回答只告诉这个社群的群主，运营者在后台看；别的人不管问哪个空间，得到的都是同一个 403 | `directory/test_answers.py::test_only_the_owner_may_ask`、`test_operators_see_every_listed_community` |
| T20 | 目录在回答里塞进别的东西，给群主和运营者看 | P | 原因只认约定的写法（小写字母、数字和下划线，最多 64 个字符），别的当作没有原因；App 和后台显示自己的话；不认识的原因，后台照原样写出这个词。写给群主的话只在运营者下架了社群时收，最多 1000 个字符，不合格的不留；后台只当作文字显示，写明是目录的运营者说的 | `directory/test_answers.py::test_the_owner_hears_why_the_directory_refused`；`directory/test_submitter.py::test_only_words_are_kept_as_reasons`；`directory/test_answers.py::test_what_is_kept_of_a_removal`；`web/admin/test/listed-communities.test.tsx` |
| T21 | 转来举报的服务器替自己的用户编证据，再写成是别的服务器、甚至是目录核对过的，让运营者当真 | S | 目录没有消息，什么也核对不了：是谁核对的一律记成转来举报的那台服务器，它写了谁都不算；后台写“某某服务器说核对属实，目录核对不了” | `server/directory/src/reports.rs::every_check_is_the_word_of_the_reporting_server`；`web/admin/test/directory-pages.test.tsx` |
| T22 | 改了目录又不认账：把一个社群放回来，或者悄悄拒收一台服务器 | 一个有坏心的运营者，或者拿着他的会话的人（[wp10-console](wp10-console.md) 的 O） | 每次改动连同后台会话的编号记下来，一直保留，没有接口能改或删。后台的“目录的操作记录”一页按编号去查官方服务器的治理日志，写出是谁；一次登录做的全部、对一个社群或一条举报做过的，都能单独列出 | `server/directory/tests/admin.rs::the_log_tells_what_a_session_did_and_what_was_done_to_something`、`pages_of_the_log_stay_where_they_are`；`web/admin/test/directory-log.test.tsx`；真浏览器里的 `tests/e2e/wp10/browser/directory.mjs` |
| T23 | 打听一个社群为什么被下架，看到运营者写给群主的话 | W、S | 公开的回答只说下架了。写给群主的话只在提交里带着口令、口令的哈希又写在那个社群自己的服务器公开的资料里时才给；口令有 32 个字节，猜不出来，从哈希也倒推不出。每个社群、每个目录的口令都不一样，所以一个目录拿着收到的口令，到别的目录也问不出什么。那台服务器只告诉群主和它自己的运营者 | `server/directory/tests/admin.rs::only_a_server_that_shows_that_it_asks_hears_why`；`directory/test_listing.py::test_the_listing_shows_whose_the_submissions_are`；`directory/test_answers.py::test_only_the_owner_may_ask` |
| T24 | 等着审核的时候名片写得干净，运营者看着的时候再换成别的，让没看过的通过；或者一直改名片，让运营者下不了手 | L、S | 通过审核、备注和处理举报只对运营者读到的那一版算数：这中间名片、状态或者备注变了，目录什么也不做，后台换成现在的样子，请运营者看过再决定。比和改在同一个事务里，正在写进去的改动也算。下架不看是哪一版，名片改得再勤也照样下架 | `server/directory/tests/decisions.rs::what_is_approved_is_what_was_read`、`a_decision_waits_for_one_that_is_being_written`、`a_removal_counts_whatever_the_card_says_by_now`、`a_note_changes_nothing_else`；`web/admin/test/directory-pages.test.tsx`；开发环境里的 `tests/e2e/wp10/directory_admin.py` |

## 接受的剩余风险

- R1 名称、简介和头像由群主写，可以照着别的社群或者“官方”的样子写。关键词挡得住写明了的词，挡不住每一种冒充；靠举报和下架。App 里显示的服务器名是真的。目录收下了、又搜不到的，就是在等人审核，所以有自己服务器的人能一个词一个词地试出关键词；每小时的提交有上限，只是慢一些。
- R2 成员数是社群自己的服务器报的，可以虚报，搜索的先后又看它；目录的后台写明是“自报”的。发现了就下架。
- R3 “是不是 U社 服务器”只看它自己怎么答，可以伪造，所以它不是安全边界，只免得收进用不了的社群。
- R4 举报队列里的内容没有像每台服务器上那样另外加密。能读到它的只有目录自己和它的数据库，这两个容器别的什么都不做；加密用的密钥也只能放在它们旁边，防不住控制了目录的人（P）。备份是加密的，处理完 90 天以后整条删掉。
- R5 目录被控制（P）时：举报队列会泄露，搜索的结果会被改，也能往任何公网地址发请求。拿不到官方服务器的数据库和密钥，也冒充不了后台。
- R6 手里有大量地址的人能绕过按地址的限额，让新的提交和举报排队；每天的复查、已经上架的社群和搜索不受影响。限额都在内存里，重启就从头数。
- R7 目录的操作记录里只有后台会话的编号，名字在官方服务器的治理日志里，后台把两边对起来。安装脚本把两边的数据库一起备份、一起恢复；只恢复了一边的，有几次登录会对不上名字，页面照实写“不知道是谁”，编号还在。有这台机器 shell 的人能直接改数据库，记录挡不住他。
- R8 官方服务器停了，目录也停，见 [0024](../adr/0024-official-directory.md) 的“代价和风险”。
- R9 机器自己的公网地址不算内网，目录会去连。同一台机器上只靠云服务商的防火墙挡住的端口，外面连不到，目录连得到；送得过去的只有一个 GET 请求，答复不给任何人看。装官方服务器的机器上不要放别的服务。

## 后续工作

- 正式的域名和关键词名单由项目方定。

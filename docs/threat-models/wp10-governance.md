# WP10 威胁模型：举报、封停、屏蔽和用量

- 负责方：wp10
- 范围：举报社群和私聊里的骚扰（提交、核对、转交、保存），暂停和停用账号，关闭社群，屏蔽服务器和别的服务器上的社群，每个账号的用量上限。运营者怎样看、怎样处理见 [wp10-console](wp10-console.md)，目录怎样收举报见 [wp10-directory](wp10-directory.md)。注册的限制归 [wp1-login](wp1-login.md)，私聊的规则归 [wp1-dm](wp1-dm.md)；举报成员和消息、送给群主和管理员的那一种在社群里进行，归 [wp6-community](wp6-community.md)
- 依据：需求 R10-02 到 R10-07；[ADR 0002](../adr/0002-community-space-is-the-source-of-truth.md) 的第 11 条、[0003](../adr/0003-report-evidence-decryption.md)、[0004](../adr/0004-server-blocking.md)、[0005](../adr/0005-usage-limits.md)；`contracts/http/client-governance.yaml`、`public-governance.yaml`、`admin-governance.yaml`
- 日期：2026-12-23

## 要保护的资产

| 编号 | 资产 | 为什么要紧 |
| --- | --- | --- |
| G1 | 举报人是谁 | 被举报的人知道了会报复；怕这个，就没有人举报 |
| G2 | 没有被举报的消息 | 项目方承诺过：平时看不到加密的内容，举报只交出选中的那几条 |
| G3 | 证据是真的 | 运营者凭它停用账号、关闭社群，错了就冤枉人 |
| G4 | 举报的通道 | 被堵住或者被躲掉，治理就不起作用 |
| G5 | 被举报的内容和文件 | 是别人的话和照片，有的内容留着本身就有风险 |
| G6 | 封停和屏蔽的效果 | 运营者决定了的事要算数，对方绕不过去 |
| G7 | 没有做错事的账号和社群 | 清扫和封停是自动或者很难撤销的，不能让坏人借它害别人 |
| G8 | 服务器的磁盘、内存、带宽和名声 | 服务器小，会被免费的空间和频率吃光，也会被借去打别的服务器 |

## 参与方和信任边界

```text
举报人的 App ──HTTPS──> 举报人的服务器：模块、Synapse 的副本、证据密钥
                          │ 1 通知：编号和一次性的口令        ▲ 2 凭口令来取详情
                          ├──联邦──> 社群所在的服务器 ────────┤
                          ├──联邦──> 私聊对方的服务器 ────────┤  往往就是被举报的人自己的服务器
                          └──HTTPS─> 目录（项目方） ──────────┘  从不带密钥
被屏蔽的服务器 ──联邦──> 入口代理 ──先问模块──> 403，不到 Synapse
```

- 举报人的服务器：可信，它知道是谁举报的，也只有它。
- 收举报的服务器：只信它对自己用户和社群的处置。它可能就是被举报的人开的，所以给它的那份不写举报人。
- 举报人、被举报的人和他们的 App：不可信，两边都可能说谎。
- 别的服务器：不可信。它以自己用户的名义说的话，签名对得上也只证明是它说的。

## 攻击者和他们的能力

| 编号 | 攻击者 | 能做什么 | 假设做不到的 |
| --- | --- | --- | --- |
| R | 被举报的人 | 用改过的 App 发任何形式的消息；发完马上撤回、离开、把对方踢出去、解散社群 | 控制举报人的服务器 |
| F | 诬告的人 | 提交任何证据，一条接一条，也用很多个账号 | 伪造别人设备的签名 |
| S | 恶意的服务器：被举报的人的、被屏蔽的、随便哪台 | 以自己的名义发任何事件和请求，写别的服务器的名字，拖着不答，答很大、很怪的内容 | 伪造别的服务器的签名 |
| M | 滥用的账号，或者一个人注册的很多账号 | 一直发请求，占空间，被暂停以后接着试 | 不经注册的限制得到账号 |
| W | 互联网上的任何人 | 对不用登录的接口发任何请求，从很多地址发 | |
| E | 读得到数据库、日志或备份的人 | 读 | 读只有模块读得到的密钥文件 |

## 威胁、应对和测试

测试的路径相对于 `server/synapse-modules/tests/`。两台真实的服务器上的测试在 `tests/e2e/wp10/`：`reports.py`、`handover.py`、`media.py`、`accounts.py`、`closure.py`、`server_blocking.py`、`community_blocking.py`、`interop.py`。

### 举报

| 编号 | 威胁 | 攻击者 | 应对 | 测试 |
| --- | --- | --- | --- | --- |
| T1 | 编造或改动消息去诬告 | F | 只用服务器自己保存的那一份，举报人能交的只有密钥。依次核对签名、MAC 和明文里的房间编号，一步不过就记为没有通过，写明原因。服务器没有副本的（直连的消息）标成线索 | `governance/test_megolm.py::test_a_changed_byte_anywhere_fails_the_signature`、`test_a_message_of_another_session_fails_the_signature`；`governance/test_reports.py::test_a_check_that_fails_marks_the_evidence_failed`、`test_direct_messages_are_unverified_leads` |
| T2 | 自己开一个房间编好话，当成某个社群或某个人的私聊来举报 | F | 证据只能来自被举报的那个社群或私聊。属于社群的，是建空间的账号建的、空间列着的房间，自己写上标记的不算；举报人自己发的消息不能引用 | `governance/test_reports.py::test_a_room_somebody_made_cannot_be_passed_off_as_a_communitys`、`test_a_chat_cannot_be_passed_off_as_a_channel`、`test_the_reporters_own_events_cannot_be_cited` |
| T3 | 运营者借一次举报看到别的消息 | 收举报的服务器 | 每条消息只交它自己的 32 字节密钥，推不出前后的；别的格式一律不收。App 交出以前先在本机解开，确认就是用户选的那一条，服务器换不走 | `governance/test_reports.py::test_a_key_opens_neither_the_messages_before_nor_after_its_own`、`test_megolm_evidence_in_another_shape_is_refused`；核心库的一致性测试 `reported_messages_open_with_their_own_keys` |
| T4 | 做坏事的人躲掉举报：发完就撤回、离开、踢人、解散，或者把消息写成 App 看得到、服务器读不了的样子 | R | 房间没有现状时，按举报人最后在场的那一刻算；邀请、拒绝过的、第三个人进来过的都照样能举报。一台服务器的人都离开以后，它把私聊的房间留 90 天才整个删掉（[验证报告 06](../verification/06-retention-and-quota.md) 的发现 11），之后不再收这段私聊的举报；举报人自己还在里面的，他自己的服务器随时都收。消息的读法和 App 用的库逐条一样。文件在收下举报时就留一份，之后撤回没有用 | `governance/test_reports.py::test_a_chat_can_be_reported_once_the_reporter_is_out`、`test_a_community_can_be_reported_by_whoever_it_put_out`、`test_a_dissolved_community_of_this_server`；`governance/test_megolm.py::test_a_message_opens_however_its_fields_are_written`、`test_plaintexts_read_as_the_app_reads_them`；`governance/test_kept.py::test_the_files_of_a_reported_message_outlive_the_message` |
| T5 | 被举报的人查出是谁举报的 | R、S | 转交的那份里没有举报人的账号，举报人写的说明原样交出。一台服务器有没有收到某一份举报，要带着它的编号才问得到，编号是 16 个随机字节，只有举报人和转交的两方知道。可以选择不转交（只有上架的社群照样送到项目方），提交以前问得到会交给谁。App 在提交之前逐个写明：自己服务器的运营者知道是谁举报的；别的服务器看得到举报来自哪台服务器，那里没有几个人的话猜得出是谁；私聊里对方的服务器看得出是谁；也提醒说明里不要写名字、号码和邮箱。处理完 90 天，举报人和说明也从自己的服务器上删掉；举报私聊的，房间和消息的编号、发送的时间也删，两边的服务器都一样，因为从它们找得到那个房间，成员除了被举报的就是举报人 | `governance/test_handover.py::test_the_copy_never_names_the_reporter`、`test_not_forwarded_neither_server_gets_it_the_directory_still_does`、`test_the_receiving_server_forgets_the_room_of_a_private_chat_too`；`governance/test_reports.py::test_the_preview_lists_the_recipients_the_report_gets`；`governance/test_reports_admin.py::test_the_content_and_the_reporter_go_after_the_retention_period`、`test_a_report_without_content_forgets_the_reporter_too`、`test_nothing_of_a_private_chats_report_leads_to_who_reported`；`app/test/features/reports/operator_report_test.dart` |
| T6 | 冒充一台服务器送来假的举报 | W、S | 通知里只有编号和口令，收的一方回头去那台服务器取，取不到就丢弃。取来的逐个字段检查；自己有副本的重新核对，以自己的为准；和本服务器无关的不留 | `governance/test_handover.py::test_a_forged_announcement_is_dropped`、`test_the_receiving_server_trusts_its_own_copy`、`test_copies_are_checked_field_by_field`、`test_reports_that_do_not_concern_this_server_are_dropped` |
| T7 | 截下或猜中取详情的口令 | W、E | 32 字节的随机数，每个收件方一个，用一次就失效，1 小时到期，再通知时换新的；对方说已经有了以后，最后一个也马上作废。放在正文里，所以不进任何日志；数据库里只有散列。错的、用过的、到期的回答都一样 | `governance/test_handover.py::test_a_token_works_once`、`test_who_has_the_report_is_told_once_more_and_does_not_come_again`、`test_wrong_tokens_old_tokens_and_unknown_reports_answer_alike`、`test_no_token_is_ever_in_a_path` |
| T8 | 交上来的消息密钥留了下来 | E、收举报的服务器 | 核对完就丢；要转交的只放在内存里，对方第一次取走就没有了，最多 1 小时，也只给持有这个房间的服务器。以后再取的不带密钥，目录的那份从不带 | `governance/test_handover.py::test_keys_never_reach_the_database`、`test_keys_go_when_the_hour_is_over`、`test_a_late_pickup_does_not_find_the_keys_before_they_are_cleared_away`、`test_the_directory_is_told_and_its_copy_has_no_keys` |
| T9 | 用大量举报堵住通道，或者占满磁盘和内存 | F、W、S | 每个账号每天 20 次。收件按来通知的地址各算各的，一台拖着不答的服务器只占它自己那一份；一条一条地解析；留下的内容和文件每个来源各有上限，放不下时先让出自己处理完的 | `governance/test_reports.py::test_each_account_reports_a_limited_number_of_times_a_day`；`governance/test_callers.py::test_every_caller_has_its_own_share`、`test_a_48_gets_as_much_as_a_few_callers`；`governance/test_handover.py::test_a_caller_with_slow_servers_keeps_the_others_waiting_for_one_of_them`、`test_a_caller_fills_the_database_with_so_much_a_day`、`test_reports_are_taken_apart_one_at_a_time`；`governance/test_kept.py::test_each_reporter_has_room_of_their_own` |
| T10 | 借本服务器去刷别的服务器，或者去连内网 | W | 去取以前按名字也有上限；答得出的记住一天或一小时，编的名字不会引来一次次的探测。连接经 Synapse 的联邦客户端，内网地址连不到 | `governance/test_handover.py::test_a_server_is_asked_so_often_whoever_announces`、`test_a_made_up_name_makes_this_server_ask_once`；`governance/test_servers.py::test_names_that_anyone_can_make_up_set_off_no_probe`、`test_answers_are_kept_a_day_or_an_hour` |
| T11 | 从数据库、备份或日志里读到举报的内容 | E | 内容用单独的密钥封存（AES-256-GCM，和举报的编号绑在一起），处理完 90 天删掉；日志只有编号、种类和条数 | `governance/test_reports.py::test_the_evidence_key_binds_the_content_to_its_report`、`test_the_log_has_counts_only`；`governance/test_handover.py::test_the_log_has_report_ids_kinds_and_counts_only` |
| T12 | 收下举报的动作本身惊动被举报的人 | R | 收下时只留本服务器上已经有的文件和头像，不去任何别的服务器取 | `governance/test_kept.py::test_only_the_files_that_are_here_are_kept_and_no_server_is_asked` |
| T27 | 打听别人举报过什么，或者举报以后问出对方受了什么处罚；知道自己被当成滥用举报，就换个写法再来 | F、R | 服务器只答问的这个账号自己举报过的，别的服务器转来的谁也问不到。只说有没有采取措施，不说是什么；备注不说；运营者当成滥用的，答的和“没有发现问题”一样。处理完 90 天、忘了是谁举报的以后，他自己也问不到 | `governance/test_own_reports.py::test_nobody_sees_what_others_reported`、`test_whoever_reported_sees_what_the_operator_decided`、`test_a_report_taken_for_false_reads_as_nothing_found`、`test_a_report_leaves_the_list_when_who_reported_is_forgotten` |
| T30 | 一被举报就改掉：冒充别人的改回自己的昵称，违规的头像换成别的，社群换一个名称和简介，运营者看到的和举报说的对不上 | R | 收下举报时，被举报的人、发消息的人和社群当时的样子就记在举报里，消息旁边的用发消息那一刻的，头像的文件也留一份。全部取自本服务器自己的副本，举报人编不了。和现在不一样的，后台两样都写，旁边总有账号 ID。处理完 90 天和举报的内容一起删掉 | `governance/test_people.py::test_what_it_is_now_and_what_it_was_when_the_report_came_in`、`test_what_stood_next_to_each_message`、`test_the_community_as_it_was_when_the_report_came_in`、`test_all_of_it_is_deleted_with_the_content`；`governance/test_kept.py::test_the_pictures_of_those_in_the_report_are_kept_too`；在真的 Synapse 上：`governance/test_synapse_looks.py::test_a_report_knows_who_they_called_themselves`；网页：`people.test.tsx`“are also shown as they were, with the picture that the report keeps” |

### 封停和关闭

| 编号 | 威胁 | 攻击者 | 应对 | 测试 |
| --- | --- | --- | --- | --- |
| T13 | 被暂停的账号接着害人 | M | App 改东西用的每一个接口，Synapse 的和模块的，都列在一份测试里，写明暂停以后怎样，并且在真的 Synapse 上逐个问一遍；升级 Synapse 或者给模块加了接口，没有写进去的，测试就不通过。拒绝的有发消息、改房间和资料、建房间和社群、加入、邀请、上传、举报、要中继的凭据；Synapse 没有管的（把别人移出去、上传文件、删别人的文件）由模块拒绝。还能做的是登录、读、离开、撤回自己的消息和文件，还有只关系到它自己的设置。私聊里两部手机之间直接传的，服务器看不到也拦不住，由 App 自己停下（[wp5-dm](wp5-dm.md) 的 T30）；改过的 App 可以不理会（R9） | `governance/test_synapse_suspended.py::test_the_tables_have_every_request`、`test_what_is_refused`、`test_what_goes_on_and_what_works_again_afterwards`；`governance/test_suspended.py::test_a_suspended_account_changes_nobody_elses_membership`；`media/test_media.py::test_a_suspended_owner_deletes_only_files_of_their_own`；`governance/test_usage.py::test_suspended_accounts_are_refused_everything_that_is_checked` |
| T14 | 封停错了人，收不回来 | F，失误 | 先暂停，随时可以解除；申诉期过了才能停用，默认 30 天，最短只能设成 7 天。期限在暂停时就定下，之后改设置不会缩短它。几个运营者同时处理同一个账号，一个接一个来，答的是做完以后的样子：正在停用的，不会答成已经恢复。App 写明从什么时候起、违反了哪一条、可以申诉到哪一天、运营者写了什么，也写明这段时间里不要自己注销账号：注销了，申诉成功也恢复不了 | `governance/test_accounts.py::test_lifting_a_suspension_restores_the_account`、`test_deactivation_waits_for_the_end_of_the_appeal_period`、`test_the_appeal_period_is_fixed_when_the_suspension_begins`、`test_nobody_sets_the_appeal_period_below_a_week`、`test_who_restores_an_account_that_is_being_deactivated_hears_that_it_is_gone`、`test_the_owner_learns_that_the_account_is_suspended_and_why`、`test_an_owner_who_asks_first_starts_the_appeal_period`；App 的 `read_only_page_test.dart`“reads since when and why”、“reads until when it can appeal, and how”，`delete_account_page_test.dart`“a suspended account learns what it gives up” |
| T25 | 被暂停的人从服务器的回答里查出是谁举报的，或者看到运营者之间说的话 | R | 回答里只有四样：从什么时候起，申诉期到什么时候，违反了哪一条，运营者写给他的话。备注、举报的编号和次数都不在里面。备注和写给主人的话在后台是分开的两栏，页面写明哪一栏主人看得到，也请运营者不要写是谁举报的。只答问的人自己的账号 | `governance/test_accounts.py::test_the_owner_learns_that_the_account_is_suspended_and_why`、`test_an_operator_may_say_nothing`、`test_nothing_of_a_lifted_suspension_comes_back`、`test_nobody_else_is_told`；`web/admin/test/account-pages.test.tsx` |
| T26 | 社群里的人，或者别的服务器上的人，问出运营者为什么关闭一个社群：拿去指责群主，或者从里面看出是谁举报的 | M、S | 只答群主，群主是谁看空间的设置，冻结以后只有服务账号改得动。别人不管问哪个社群，答的都是同一个 404。理由不写进空间，所以成员的手机和他们的服务器都收不到。答的只有四样：什么时候关的，什么时候解散，违反了哪一条，运营者写给群主的话；备注不在里面，后台的表单写明哪一栏群主看得到 | `governance/test_communities.py::test_nobody_else_is_told`、`test_the_owner_learns_why_it_is_being_closed`、`test_nothing_of_a_closing_that_was_taken_back_comes_back`；`governance/test_synapse_closures.py::test_a_community_is_frozen_given_back_and_at_last_dissolved`；`web/admin/test/closing-communities.test.tsx`；App 里只有群主点得开：`closing_page_test.dart`“opens from everywhere that says so, for the owner alone” |
| T15 | 停用把别的东西一起弄坏：没有群主的社群，没有服务账号的服务器 | 失误 | 还有社群的账号不能停用；服务账号不能暂停；中断了的停用会接着做完 | `governance/test_accounts.py::test_an_account_that_owns_communities_is_not_deactivated`、`test_the_service_account_cannot_be_suspended`、`test_an_interrupted_deactivation_is_finished` |
| T16 | 关错社群：本来不该关的，别的服务器的，或者根本不是社群 | F，失误 | 只能关本服务器建的社群，别的只能屏蔽。关闭以后先冻结几天，默认 7 天，最短只能设成 3 天；这几天里能撤销，权限、加入规则、成员、消息和设置都和关闭以前一样。过了才解散，那以后收不回来。从备份恢复以后，这几天从头数，所以备份之后撤销过的，不会因为日子过了一启动就解散 | `governance/test_communities.py::test_a_community_of_another_server_can_only_be_blocked`、`test_rooms_that_are_not_a_community_are_not_found`、`test_the_community_is_given_back`、`test_the_operators_always_have_some_days_to_take_it_back`、`test_after_a_restore_its_days_count_anew`；`community/test_frozen.py::test_taking_the_closing_back_restores_every_right` |
| T24 | 关闭了的社群，趁还没有解散接着用：继续发、拉人、删别人的消息和文件，别的服务器上的管理员不理会 | R、S | 冻结当场生效：除了退出、删除自己的消息和群主的解散，每件事都只有服务账号做得到，各台服务器都照房间的权限检查，不只靠本服务器的模块。别的服务器上的管理员写来的设置改回，撤销以后也不生效。服务器中途停了或者出过错，一分钟之内补上。目录当场下架 | `community/test_frozen.py::test_nobody_can_do_anything_in_a_frozen_community`、`test_what_another_servers_admin_writes_meanwhile_is_undone`、`test_a_restart_finds_the_community_frozen`；`governance/test_communities.py::test_what_an_operator_decided_is_done_as_soon_as_it_can_be`；`media/test_media.py::test_nobody_deletes_the_files_of_others_from_a_frozen_community`；`directory/test_submitter.py::test_a_community_that_is_being_closed_leaves_the_directory_until_that_is_taken_back` |

### 屏蔽

| 编号 | 威胁 | 攻击者 | 应对 | 测试 |
| --- | --- | --- | --- | --- |
| T17 | 被屏蔽的服务器换个写法、换个名字接着来 | S | 入口代理对每个联邦请求都先问模块，请求头由 Synapse 自己的解析函数读，几个头里有一个是它就拒绝；写别人的名字，签名对不上。名字里有大写字母的服务器一律不打交道。路径里带 `..` 的不转（[wp1-login](wp1-login.md) 的 T65） | `governance/test_ingress.py::test_a_request_is_refused_when_any_of_its_headers_names_a_blocked_server`、`test_synapse_takes_a_request_for_one_of_the_servers_found`；`governance/test_servers.py::test_a_name_in_capitals_does_not_get_around_the_block_list` |
| T18 | 它的消息和人经第三台服务器绕进来 | S | 它的消息不管从哪里来都不显示；它的用户加入、邀请和申请都不算数。本服务器的用户加入它的房间，事先知道的当场拒绝，事先不知道的加入以后马上退出 | `governance/test_servers.py::test_events_of_blocked_servers_are_soft_failed_except_state`、`test_invites_to_and_from_blocked_servers_are_refused`、`test_joins_are_refused_when_the_room_is_known_and_undone_otherwise` |
| T19 | 屏蔽以前就在同一个房间里，消息照样送过去 | S | 马上清扫一遍，以后每天一遍：本服务器的用户退出它的房间和与它的用户的私聊，它的用户被移出本服务器的社群。有一处没有成的，或者清到一半服务器停了的，十分钟以后接着清 | `governance/test_sweep.py::test_local_members_leave_rooms_created_on_a_blocked_server`、`test_a_sweep_runs_soon_after_a_start_and_then_once_a_day`、`test_what_failed_is_tried_again_before_the_day_is_over`；`governance/test_removals.py::test_they_are_removed_from_the_space_and_its_channels` |
| T20 | 借清扫害别人：让本服务器的用户从没有被屏蔽的社群里退出来 | S | 房间是谁建的只看建房事件，别的服务器能写假的那一栏不看；本服务器的房间不能屏蔽，没有人会退出它 | `governance/test_sweep.py::test_synapses_list_does_not_say_who_created_a_room`、`test_nobody_leaves_a_community_created_here`；`governance/test_blocked_communities.py::test_this_servers_rooms_cannot_be_blocked` |
| T21 | 趁服务器启动或者出错的时候进来 | S | 入口代理对每个请求都先问模块，模块答 200 才转。名单读好以前模块一直不答，没有时限；它起不来、没有装上，或者 Synapse 没有开，代理就什么都不转。Synapse 自己也问模块（往回翻到的消息、加入、邀请），它不等模块启动：第一次问的时候先把名单读出来，读不到就报错，不放行。没有查成的加入，加入以后退出 | `governance/test_start.py::test_requests_wait_however_long_the_start_takes`、`test_no_request_passes_after_a_failed_start`、`test_the_lists_count_before_the_start_is_done_and_after_a_failed_one`、`test_nothing_passes_while_a_list_cannot_be_read`；`governance/test_blocked_communities.py::test_a_join_that_could_not_be_checked_is_undone`；代理怎样对待各种应答，由 `tools/dev/smoke.py` 的 `check_ingress` 在真的 Caddy 上核对 |

### 用量

| 编号 | 威胁 | 攻击者 | 应对 | 测试 |
| --- | --- | --- | --- | --- |
| T22 | 一个账号发很多私聊请求、反复叫人上线、占很多空间 | M | 每一项都有上限，由数着它的那一部分执行，改了马上生效；拒绝时写明多久以后可以再试 | `governance/test_usage.py::test_private_chat_requests_are_limited_per_day`、`test_nudging_a_contact_is_limited_per_contact_and_hour`、`test_a_lower_limit_applies_at_once`；社群数、成员数和文件归 wp2，中继的流量归 [wp1-relay](wp1-relay.md) |
| T23 | 注册很多新账号，把每个账号的额度加起来用 | M | 密钥身份的新账号头 7 天只有五分之一的额度；注册要做工作量证明，也按地址限制（[wp1-login](wp1-login.md) 的 T7） | `governance/test_usage.py::test_new_key_identity_accounts_get_a_fifth_until_they_move_up`、`test_the_low_tier_follows_its_tunables_at_once` |

### 一份自己的资料

| 编号 | 威胁 | 攻击者 | 应对 | 测试 |
| --- | --- | --- | --- | --- |
| T28 | 借“要一份自己的资料”看到别人的：谁举报过自己、运营者怎样说自己、私密的社群后来怎样了，或者直接取别人的 | R、M | 只答问的这个账号，接口里没有地方写要谁的。谁举报过他、运营者的备注、别人的话都不在里面；退出了的社群只说他离开时的样子。数据库里每一张有账号的表都写明在不在里面，加了新的表测试就过不了 | `governance/test_synapse_own_data.py::test_a_copy_has_what_the_server_keeps` |
| T29 | 用它拖慢服务器：一遍一遍地要，或者账号在很大的社群里 | M | 一次最多要 5 份，以后半小时一份；一页最多 200 条、1 MiB，最多看 5 万条，看不完的下一页接着看 | `governance/test_synapse_own_data.py::test_a_copy_has_what_the_server_keeps` |

## 接受的剩余风险

- R1 私聊只有两个人，所以对方的服务器收到举报就知道是谁举报的。人很少的服务器也一样：收件方看得到举报来自哪台服务器。举报人可以选择不转交，App 在提交之前写明这两种情形。
- R2 “通过核对”证明消息出自那个会话、内容没有改过，不证明是本人按下的发送键：设备可能被别人拿着；他自己的服务器也能用他的名义造一个会话，再由同伙来举报（[0003](../adr/0003-report-evidence-decryption.md) 的“它证明不了的”）。所以先暂停、听申诉，再停用。
- R3 收举报的一方没有这个房间的副本时，核对结果是举报人的服务器说的，恶意的服务器能替自己的用户编。所以后台从不把它显示成核对过的：举报的列表分开数，详情里写“某某服务器说核对属实，本服务器没有核对过”；目录什么也核对不了，一律写成是那台服务器说的，不管它在举报里写了谁。
- R4 举报以前就撤回的消息、已经过了保留期的消息，服务器上没有内容，举报收得下，但是核对不了。
- R5 直连的消息服务器没有副本，过了保留期的已经删掉，举报人的手机没有密钥的解不开。这几种交上来的只是他手机上的记录，编得出来，所以后台写明没有核实过，只能当线索。
- R6 没有处理的举报一直留着，连同内容和举报人，直到运营者处理。处理完 90 天以后也不是一点不剩：举报社群的，社群还在，成员很少时猜得出是谁；运营者自己在备注里写了举报人的，备注还在；在那以前做的备份里都有，要等备份过期。
- R7 密钥在内存里最多留 1 小时，Python 不能保证把内存清零。读得到模块进程内存的人本来就控制了服务器。
- R8 举报能让一个文件多留一阵：知道文件地址的人可以借举报留住它。每个举报人合起来最多 1 GiB，而且只有运营者取得到。
- R9 被暂停的账号，服务器照样替它转手机之间的消息，因为 App 读消息要靠它传密钥和回执。官方 App 自己停下私聊（T13），改过的 App 可以用它在已有的私聊里说话，对方可以拉黑他。要完全断开就停用。
- R10 屏蔽挡不住的那些（[0004](../adr/0004-server-blocking.md) 第 4 条）：建在第三台服务器上的房间里，本服务器用户的消息仍然送得到那台服务器；换一个域名重新搭的服务器要另外屏蔽；屏蔽名单里有谁，外人试得出来。
- R11 隔离一个文件，按内容管住本服务器上现有的和以后上传的同一份。改动过一个字节的、别的服务器上的、以后从别处再取来的，都不在内。
- R12 私聊请求和叫人上线的次数记在内存里，服务器重启就从头数。
- R13 手里有大量地址的人能占满收举报的位置（一共 1000 条在等），这时别的服务器送来的要等：送的一方从 30 秒起加倍重试，以后每小时一次，满 7 天才停。举报人自己的服务器上那一份不受影响。
- R14 社群冻结的几天里，成员还看得到以前的内容，也能删掉自己发的；消息和文件要到解散以后才删。不能再让人看到的文件，运营者另外隔离它；要留作证据的先举报，消息和本服务器上有的文件当时就留下一份（T4）。
- R15 从备份恢复以后，备份以后做过的处理都没有了：暂停的账号又能发言，屏蔽的服务器又连得上，删掉的文件又打得开，治理日志里也没有它们。要运营者再做一次，部署说明和官网的自建服务器一页都写了。正在关闭的社群和改短的保存期不会因此提前生效（T16）。
- R16 写给账号主人和群主的话是运营者自己写的，服务器看不出里面有没有说漏：他写了是谁举报的，或者写得让人猜得出来，看的人就知道了。页面上提醒，别的做不到。
- R17 拿着解了锁的手机的人，在 App 的“我的”里看得到用户向运营者举报过哪个社群、和谁的私聊，处理了没有；“消息”页的“通知”里也可能有一条“运营者处理了你的举报”，不写举报的是什么。App 锁挡得住；手机上不另外存，只记着看到哪一次决定为止，服务器忘了是谁举报的以后，那里也看不到了。
- R18 拿到一个账号的登录的人，一次就能取走服务器上关于它的资料。里面多数本来就能一样一样地取到；登录本身由 [wp1-login](wp1-login.md) 管，换设备时旧手机会看到提醒。存成的文件不加密，落到谁手里谁都看得到：App 在存以前写明，自己不留一份。
- R19 当时的昵称和头像，只有收到举报时的，和附上的消息旁边的（T30）。举报私聊不附消息、对方在举报以前就改掉了的，看不出他原来叫什么；举报的说明里写了的，只是举报人说的。

## 后续工作

- 数值（申诉期、保存期、每天的次数、每项用量）上线前由项目方确认。

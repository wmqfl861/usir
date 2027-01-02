# WP6 威胁模型：社群的加密、成员和历史

- 负责方：wp6（配合：wp2、wp3、wp4）
- 范围：申请后审核和仅限邀请的社群里，频道的消息和加入前的历史发给谁；社群加不加密由谁说了算；哪些房间算这个社群的频道；成员列表、角色、申请和通知哪些可信；App 自己接受哪些邀请。自由加入的社群不加密（R09-02），服务器看得到内容，这里只写怎样不让加密的社群被当成它。私聊见 [WP5 的威胁模型](wp5-dm.md)，账号的身份、设备验证和恢复见 [WP4 的威胁模型](wp4-identity.md)，服务器一侧的权限和对账器由 WP2 负责。
- 依据：
  - `docs/adr/0002-community-space-is-the-source-of-truth.md`（社群的空间是唯一依据）、`docs/adr/0008-key-recipient-rules.md`（密钥的收件人）、`docs/adr/0009-history-key-bundles.md`（历史密钥包）
  - `docs/verification/05-encrypted-history-sharing.md`（加密社群的历史共享），隐私说明的要点 `docs/privacy/points.md` 第二节和第六节
  - C2 的 `KeyRule`（`core/usir-types/src/matrix.rs`）、C4 的 `org.usir.origin`（建房事件里的出处）、社群引擎 `core/usir-community/src/engine.rs`，哪些房间算频道在 `core/usir-community/src/engine/origin.rs`
- 日期：2026-12-24。标着“计划”的还没有实现，做完一条改一条。

## 要保护的资产

| 编号 | 资产 | 为什么要紧 |
| --- | --- | --- |
| S1 | 加密社群里各频道的消息和文件 | 只有社群成员能看到，服务器运营者看不到（R09-03） |
| S2 | 加入前的消息的密钥（历史密钥包） | 批准一个人，就把保留期内的聊天和全部群公告、群文件交给他（R06-13） |
| S3 | “谁能读”看得见：成员列表 | 运营者可以拉进新账号，成员只能靠列表发现（R06-21） |
| S4 | 社群的状态：加入方式、频道列表、角色、保留期 | 加入方式决定加不加密；频道列表决定 App 自动进哪些房间、把历史交到哪里；角色决定谁能批准 |
| S5 | 消息和它的作者对得上 | 成员以为是群主说的话，就会照着做 |
| S6 | 成员的账号 ID | App 不给普通成员看（R07-30） |
| S7 | 交给群主和管理员的举报：谁举报了谁、为什么、写了什么 | 举报的人怕被报复，只有群主和管理员看得到，被举报的那一位除外（R10-04） |

## 参与方和信任边界

```text
成员的 App（usir-community 引擎、usir-matrix 和 matrix-sdk）
   │  房间密钥、历史密钥包、举报和它的确认：Olm 加密，设备到设备
   │  空间和频道的状态、成员、角色、通知：不加密，服务器说了算
   ▼
成员自己的服务器 ── 联邦 ── 社群所在的服务器（服务账号 @usir-service、对账器）
```

- App 和核心库：可信。别人的 App 可能被修改。
- 服务器，不管是社群所在的还是成员自己的：转交和保存数据可信，内容不可信。空间的状态、成员事件和同步的先后都由它们给；Matrix 事件的签名不给客户端，App 核对不了。例外是房间版本 12 的建房事件，它的哈希就是房间 ID（T4）。
- 群主和管理员：可以批准、邀请、移出和拉黑；他们的手机持有历史的密钥。
- 别的社群：成员可以同时在攻击者开的社群里，那个社群的状态由攻击者的服务器写。

## 攻击者和他们的能力

| 编号 | 攻击者 | 能做什么 | 假设做不到的 |
| --- | --- | --- | --- |
| A | 服务器运营者：社群所在的、成员或申请人自己的、联邦路上的 | 改写和藏起空间与频道的状态，包括 `m.room.encryption`、加入方式和角色；用服务账号或冒用群主的名义加人、发邀请；给服务账号或自己的用户换上身份、加设备；以自己用户的名义发事件；扣下、延迟事件 | 破解 Olm 和 Megolm，伪造别人设备的加密消息，让两份不同的建房事件得到同一个房间 ID |
| B | 攻击者开的社群，成员也加入了 | 在自己社群的状态里列出任何房间，包括别的社群的频道和成员的私聊 | 改别的社群的状态 |
| C | 普通成员，用修改过的 App | 把他本来就能读的转发出去；发伪造的邀请和设备间消息 | 批准别人，改社群的设置 |
| D | 申请人、陌生人 | 反复申请，建一个像频道一样的房间并发出邀请 | 不经批准拿到密钥 |
| E | 被移出的人 | 留着移出前的密钥和消息 | 拿到之后的密钥 |

## 威胁、应对和测试

测试在 `core/usir-community/src/engine/tests.rs` 和 `engine/tests/`（对着 `FakeMatrix`，下面只写名字）、同一个 crate 的 `view.rs`、`core/usir-community/tests/devserver.rs`（两台真实的开发服务器）和 `core/usir-testkit/src/matrix/conformance.rs`（“一致性测试”，假实现和真实的服务器都跑）。

| 编号 | 威胁 | 攻击者 | 应对 | 测试 |
| --- | --- | --- | --- | --- |
| T1 | 服务器藏起频道的 `m.room.encryption`，让手机把消息的原文发给它 | A | 加不加密由引擎给的 `KeyRule` 决定，不看服务器：加密社群的频道是 `Community`，房间显示不加密时拒绝发送；没有规则的房间什么都不发（WP3 的 #402） | 一致性测试 `rooms_that_must_be_encrypted_never_send_in_the_clear`；引擎设规则：`a_restart_reads_the_archive_and_sets_the_key_rules_again` |
| T2 | 服务器说这个加密的社群现在是自由加入的，让引擎改成不加密地发 | A | 引擎见过审核、邀请或申请就记进存档，以后服务器怎么说都按加密算（R09-11 本来就不允许改回来）；设置读不出来时也按加密算。空间或任何一个频道的建房事件写着建的时候就加密，也按加密算，新装的手机什么都不记得，也不会当错。自由加入的社群的频道，服务器给出过 `m.room.encryption` 的按加密算 | `a_community_seen_encrypted_never_counts_as_open_again`、`a_community_that_took_an_application_counts_as_encrypted`、`channels_count_as_encrypted_while_the_settings_cannot_be_read`、`a_community_created_encrypted_is_not_open_whatever_the_server_says`、`one_channel_created_encrypted_tells_for_the_community`、`an_open_communitys_channel_is_not_always_unencrypted` |
| T3 | 把加密社群的频道列进一个自由加入的社群，让手机按不加密的发 | A、B | 频道是哪个社群的由它的建房事件证明（T4），密钥规则只照那个社群的写，和谁先列出、现在还列不列无关。反过来，加密的社群把自由加入的频道列成自己的，也不能让它发不出消息 | `a_channel_moved_into_an_open_community_stays_encrypted`、`a_channel_an_open_community_lists_as_well_stays_encrypted`、`a_server_that_changes_its_word_takes_no_channel_from_its_community`、`another_community_cannot_make_an_open_ones_channel_count_as_encrypted` |
| T4 | 把不属于这个社群的房间列成频道：列的是私聊，它的规则换成社群的，服务器再加进来的账号读得到之后的消息；列的是别的社群的频道，批准一个人时把那里的历史和成员资格也交给他，退出时把它一起退掉。或者把自己的聊天频道列成群公告，把保留期以外的历史也交出去 | A、B | 频道只凭建房事件认，不听服务器说（见“三件必须写明的事”第一件）：它和房间 ID 对得上，写着自己是这个空间的哪个频道，发送者是空间的建房者（空间的建房事件同样核对），频道列表里的键和类别也和它写的一样。别的划掉：不设规则、不邀请别人、不交历史、不写昵称，照着名单加入的马上退出，私聊由用户自己决定。还证明不了的时候（刚加入，下一次同步还没有来），也什么都不做。已经是 `Direct` 的规则引擎永远不改 | `a_direct_chat_listed_as_a_channel_keeps_its_rule`、`a_space_listed_as_a_channel_is_none`、`a_room_created_as_something_else_is_no_channel`、`a_room_that_turns_out_to_be_no_channel_goes_from_the_list`、`a_space_with_a_false_creation_has_no_channels`、`a_room_that_only_looks_like_a_space_is_none`、`channels_stay_while_the_creator_of_their_space_is_unknown`、`an_approval_gives_nothing_of_another_communitys_channel`、`an_approval_takes_no_chat_for_the_announcements`、`an_approval_stops_at_a_channel_of_unknown_origin`、`leaving_a_community_leaves_no_other_ones_channel`、`a_room_of_someone_else_that_the_app_joined_is_left_again`、`only_rooms_the_app_joined_itself_are_left_again`、`a_channel_joined_on_another_communitys_word_is_kept_for_its_own` |
| T5 | 给服务账号造一台带密钥的设备，让它收到房间密钥或历史 | A | `KeyRule::Community` 不把密钥给建房者，历史密钥包也不给；谁是建房者由建房事件证明，服务器换不成别的账号（WP3 的 #693）。它有设备时告警，界面提示 | 一致性测试 `community_creators_never_get_room_keys`、`false_creations_are_found_out`、`history_invites_need_a_community_rule`；`key_rule_alerts_reach_the_user` |
| T6 | 用服务账号或冒用群主的名义，把一个账号拉进社群 | A | 拦不住：它能解开此后的消息（R2）。成员列表里看得见；只被邀请、还没加入的也列出来，因为从邀请起就给它密钥。用户自己被移出或拉黑，不是群主和管理员做的，标明“由服务器运营者执行”。用服务账号拉进来、移出去的别人，在每个成员的第一个聊天频道里写一行，同样标明；冒用群主名义的分辨不出来，没有那一行（[ADR 0033](../adr/0033-messages-of-channels.md) 的第 25 条） | `ordinary_members_get_handles_and_no_account_ids`、`an_approved_applicant_is_listed_as_invited_until_they_join`；`view.rs` 的 `those_invited_are_listed_after_the_members`、`removals_without_an_admin_cause_are_the_operators`；`engine/tests/operator.rs`；`core/usir-core/src/online/tests/channels.rs` 的 `everybody_sees_what_the_operator_did`；两台真实的服务器：`core/usir-core/tests/devserver/channels.rs` 的 `a_channel_says_what_has_happened` |
| T7 | 拉进来的账号再骗到加入前的历史 | A | 历史只在批准、邀请和补交时交出。App 只自动接着发本机批准或邀请过的人；对账器的等待名单是服务器给的，别的设备批准的人要管理员在界面上确认后才补交（项目方 2026-12-19 的决定） | `admins_complete_what_another_device_started_only_when_asked`、`an_admin_who_is_no_longer_one_stops_going_on`；随机测试 `every_phone_shows_what_is_so_in_the_end` 每一步都核对，密钥只交给了这台手机的用户自己放进来的人 |
| T8 | 批准的那一刻，服务器把申请人换成它自己的一套身份和设备，拿走交给申请人的历史。申请人自己的服务器做得到，批准的人自己的服务器也做得到：手机查别人的设备，问的是自己的服务器，申请人在哪台服务器上都一样。不用拉人，成员列表里看到的就是那个真的申请人 | A | 批准、邀请和补交之前先按 WP4 的规则核对对方（`check_contact`、`action`）。密钥身份的账号 ID 就是公钥：声明对不上的、没有声明的，什么都不发，只有当面核对能放行；刚换过密钥的，头一分钟说“正在更新”。现在用的主公钥和下面哪一把不同，都先问用户：用户确认过或者当面核对过的（WP4 记着，它的 T32）；私聊登记过的（问 WP5 的引擎，删掉的私聊和还没回答的请求也算，问不到时谁也不放进来）；这次邀请用过的（密钥身份不比这一把，看声明）。私聊登记的就是现在这一把，盖不住和这次邀请用过的不同：冒充的人自己就能发来一条私聊请求。要用户确认过或者当面核对过现在这一把才算。核对完再看一眼他还在不在社群里，核对期间被移出或拉黑的什么都不发。手机自己接着发之前也再核对一次，用户这期间可能见过他。核对给出的主公钥不分账号种类都交给 WP3 的 `invite_with_history`，历史只发给它签过的设备，哪台服务器换都挡得住；发到一半换掉，就按同样的规则再核对一次，通不过的停下，在用户确认之前这台手机不再自己接着发。从来没有核对过的常规账号没有东西可以核对（R4） | `a_server_posing_as_a_key_identity_gets_nothing`、`a_key_identity_without_a_declaration_is_approved_only_after_meeting`、`an_applicant_met_before_whose_keys_changed_is_confirmed_first`、`a_contact_whose_keys_changed_is_invited_only_after_confirming`、`a_contact_whose_registration_is_lost_is_confirmed_first`、`nobody_is_let_in_while_the_direct_chats_do_not_answer`、`invitations_stop_when_the_keys_change_midway`、`a_chat_with_the_new_keys_does_not_hide_the_change`、`a_key_identity_with_new_keys_midway_is_confirmed_once`、`new_keys_in_the_middle_of_a_batch_are_confirmed_once`、`new_keys_that_are_not_declared_yet_are_waited_for`、`a_batch_goes_on_for_whoever_passes_the_second_look`、`invitations_stop_for_what_a_direct_chat_registered_since`、`a_member_who_is_out_once_the_check_is_done_gets_nothing`；真服务器上，服务器拿别人的声明顶替：`a_key_identity_gets_the_history_only_with_its_own_declaration`；一致性测试 `history_invites_go_only_to_the_expected_identity` |
| T9 | 只把账号放进某个频道，不放进空间：能解开之后的消息，却不在成员列表里 | A | 密钥和历史只给既在频道里、又在空间里的账号，这样加进来的什么也收不到。这样的账号在频道里过了 10 分钟，C2 告警（WP3 的 #693），社群的页面上就提示，群主和管理员还看得到是哪些账号；它不在频道里了，或者进了社群，提示就去掉 | `engine/tests/outsiders.rs`；一致性测试 `only_members_of_the_space_get_room_keys`、`history_goes_only_to_members_of_the_space`、`leaving_the_space_ends_the_room_keys`、`accounts_outside_the_community_are_reported` |
| T10 | 伪造频道或空间的邀请，让 App 自动进去 | C、D | 只自动接受两种：已加入的空间列出的频道，而且随邀请带来的几条状态也说它是这个社群的服务账号建的、没有说成别的社群的；申请过的那个空间（在哪台手机上申请的都算；申请过没有是自己的服务器说的，它本来就能替账号加入，多说一句没有用处）。随邀请带来的是对方写的，证明不了什么，所以进了频道再按 T4 认一次，不是的马上退出。别的都由用户决定。假邀请也挡不住人：自由加入的社群里，没有可用的邀请的频道过 10 秒由 App 自己加入 | `invitations_to_rooms_the_space_does_not_list_are_left_to_the_user`、`channel_invitations_need_the_space`、`an_invitation_to_a_channel_waits_until_its_creator_is_known`、`an_invitation_to_someone_elses_room_is_not_accepted_though_listed`、`an_invitation_to_a_channel_is_accepted_for_its_own_community`、`an_invitation_of_no_use_does_not_keep_a_member_out` |
| T11 | 伪造“申请被拒绝”“社群已解散”的通知，让用户放弃申请 | A、C、D | 通知只认空间的建房者，而且它在社群的服务器上；只对当前这次申请，每个事件一次。这种通知不加密，发送人由申请人自己的服务器写，它编一条拦不住；影响只是让他以为申请结束了，App 也就在自己的服务器上把申请撤回，它本来也可以不转交他的申请 | `notices_that_cannot_be_checked_change_nothing`、`a_notice_about_an_earlier_application_is_ignored`、`the_space_creator_counts_only_on_the_community_server` |
| T12 | 不是管理员的人批准申请或交出历史 | A、C | 引擎只让群主和管理员批准、邀请和补交，申请不在了就不批准；服务器和对账器各自再查一遍权限（WP2）。服务器把一个普通成员说成管理员时拦不住：他的 App 会列出申请，但要他自己点批准，手里的历史才会交出去（R5） | `only_reviewers_approve_and_only_applications`、`an_application_gone_while_its_approval_waits_is_not_approved` |
| T13 | 交出保留期之外的历史，或者群主已经关掉历史还在交 | A、C | 聊天频道只交保留期内用过的会话，关掉历史时不交；群公告和群文件始终交（R06-13）。保留期和开关在空间的状态里，服务器可以改大、改成打开，多交的仍然只给批准了的那个人（R5） | `chat_channels_hand_over_only_the_retention_period`、`with_history_off_chat_channels_hand_over_nothing`；一致性测试 `history_invites_leave_out_older_messages` |
| T14 | 被移出的人继续解开之后的消息 | E | 对账器把他移出每个频道；有人离开后，下一条消息换新的房间密钥，他还在频道里也不给他。发到一半的批准遇到对方已经不在时停下，历史不再交 | `an_approval_stops_for_a_member_who_is_gone`；WP2 的 `test_bans_follow_the_space_and_so_does_the_unban`；移出之后的消息解不开，真的和假的服务器都跑的一致性测试 `leaving_the_space_ends_the_room_keys`；移出之后的消息，他的手机从服务器要不到，两台真实的服务器上 `who_is_out_gets_no_later_message` |
| T15 | 服务器以成员的名义发言：在加密的频道里写一条不加密的消息，或者用塞进他账号的一台设备加密了写 | A | 照样显示，但是标明认不准是谁说的（[ADR 0033](../adr/0033-messages-of-channels.md) 第 8 条）。加密的频道里，没有加密过来的是一种；加密过来、但是没有哪套身份担保发送的设备，或者密钥是从别处来的、而这台手机当时就在频道里，是另一种。以后知道了是谁的设备，标记才去掉。频道加不加密照建房事件和这台手机见过的算，服务器藏起加密设置没有用。换掉整个身份的归 R4；主公钥和手机记住的那个人的不同，首版还不标。会话页不写这样的消息是谁发的，用户点了才看得到写了什么，并提醒可能是伪造的 | `core/usir-core/src/channels/tests/keys.rs` 的 `a_message_says_how_sure_it_is_whose_it_is`、`it_turns_out_later_whose_a_message_is`、`messages_from_before_the_channel_was_encrypted_are_fine`；`app/test/features/conversation/conversation_view_test.dart` 的 `that nobody vouches for show only when asked for`；举报里的见 T25 |
| T16 | 交历史的人和服务器合起来，编出加入之前的消息，写成别人说的 | A、C | 历史密钥包里的会话只查得到是谁转交的，查不到原来是谁的设备（R6）。这样的消息，手机每一条都记着密钥是别人交来的（[ADR 0033](../adr/0033-messages-of-channels.md) 第 8 条），会话页在这一段的末尾说明一次：核实不了是谁写的 | `core/usir-core/src/channels/tests/joins.rs` 的 `an_invitation_brings_the_earlier_messages_along`；两台真实的服务器上，`core/usir-core/tests/devserver/channels.rs` 的 `an_encrypted_channel_says_whose_its_messages_are`；`app/test/features/conversation/timeline_test.dart` 的 `what was handed over ends with the last of it` |
| T17 | 普通成员从 App 里拿到别人的账号 ID | C | 成员列表给不透明的句柄，账号 ID 只给群主和管理员。只约束官方 App，协议里看得到（R7） | `view.rs` 的 `ordinary_members_get_no_account_ids` |
| T18 | 账号 ID、社群和频道的名称、入群问题的答案进了日志 | A、E | 引擎不写日志，它自己的错误说明是固定的文字，不带这些内容 | `errors_name_no_account_and_no_room` |
| T19 | 编一个社群的样子邀请人：名称、头像、加入方式写成别的社群的，或者让 App 把它当成不加密的；冒用熟人的名字邀请；在头像上做记号，看谁在什么时候看了邀请；发很多邀请，把用户的列表塞满 | A、D | 没加入之前，App 看到的只有随邀请或申请带来的几条状态，谁也没有签名，只拿来显示：不设密钥规则，也不进任何频道；界面在用户决定要不要接受的地方说明这些是对方说的（C1 的 `CommunityView`）。邀请里的头像不给界面，取它就等于告诉存着它的服务器有人在看，接受以后才有；申请过的社群，用户在申请之前就看过头像，照常显示。加入以后，带来的设置马上作废，读到空间自己的状态之前按还不知道算；社群在哪台服务器以空间的建房者为准。从来没有加入过的社群，邀请一结束就从列表和存档里删掉，拒绝了就什么也不留下。邀请人的名字也是他自己起的，可以和用户认识的人一样，界面同样要说明没有核实；用户可以拉黑他（App 只拿到句柄，拿不到账号 ID），之后他发来的邀请不再显示 | `an_invitation_lists_the_community_with_what_came_along`、`an_invitation_says_who_sent_it`、`invitations_from_blocked_accounts_do_not_show`、`made_up_settings_do_not_count_once_the_user_is_in`、`a_declined_invitation_leaves_nothing_behind`、`an_invitation_that_ends_elsewhere_leaves_nothing_behind`、`invitations_to_other_rooms_list_no_community` |
| T20 | 把别的社群的频道或用户的私聊列成这个社群的，让 App 把用户在这个社群的昵称和头像写到那里去，那里的人因此知道他在这边叫什么 | A、B | 昵称和头像只写进这个社群的空间和确认属于它的频道，和 T4 用同一个检查；分不出归谁的不写。知道账号 ID 又同在一个社群的人本来就看得到他在那里的昵称（R7） | `no_other_room_gets_the_nickname` |
| T21 | 服务器说社群没有了，或者不给看空间，让 App 显示“已解散”“已退出”，或者自己再加入一次 | A | 拦不住，它本来也可以不转交这个社群的任何东西，影响只是用户以为社群没了。App 再问一次社群还在不在，回答的还是自己的服务器，所以只当说法，不当证明。说不在的，手机上的内容照旧留着，什么也不删；社群其实还在的话，用户再加入一次，状态就改回来。说还在的，App 经社群的服务器再加入一次，因为自己的服务器可能从备份恢复过：说假话的服务器得不到什么，它本来就能让自己的账号加入。只有手机上还是成员的才这样做；在那期间被移出了的，要审核的社群不放他进来，自由加入的会放，在那里要挡住一个人本来就得拉黑 | `a_community_deleted_while_the_phone_was_off_shows_as_dissolved`、`a_community_that_is_still_there_can_be_joined_again`、`a_backup_makes_nobody_a_member_who_is_out_by_now`、`who_is_no_member_any_more_shows_as_out`、`a_refusal_for_another_reason_stands` |
| T22 | 服务器把加密频道里的一条旧消息换一个事件编号再放进来，像那个人又说了一遍 | A | 它看不到内容，也改不了，但是 SDK 解密时不查序号，同一段密文每次都解得开（WP9 发现）。App 给自己在加密的频道里发的每条消息编号，写在密文里面（C4 `field.org.usir.number`），没有回答再发一次时编号不变，重新登录以后开始新的一段；收到的手机记下“用哪把房间密钥加密的第几条”，事件编号不同、这一项和内容都相同的第二份不存，通知也认得出来（`usir_core::channels::is_copy`）。归到房间密钥，不归到服务器写的发送人和设备：只有做出这把密钥的手机写得出用它加密的消息，而同一段密文换个名字再给一次，发送人写成谁都行。密钥晚到的，打开以后再比（[ADR 0033](../adr/0033-messages-of-channels.md) 第 12 条）。拦不住的见 R12 | 发送的一方编号：`core/usir-core/src/channels/tests/sending/writing.rs` 的 `the_messages_of_an_encrypted_channel_are_numbered`；`core/usir-core/src/channels/tests/keys.rs` 的 `a_server_shows_a_message_only_once`、`a_copy_goes_when_its_key_comes`、`others_can_ask_whether_a_message_is_a_copy`；两台真实的服务器上，`core/usir-core/tests/devserver/channels.rs` 的 `an_encrypted_channel_says_whose_its_messages_are` |
| T23 | 服务器顶替一位群主或管理员，读到举报：给他的账号换上另一套身份，或者加一台设备 | A | 举报由手机发给手机，Olm 加密，只发给核对过的身份签过的设备。每次发之前都核对收件人是谁，用的是把历史交给申请人之前的那一套规则（T8），自由加入的社群也一样；另外和上一次发给他时的主公钥比，变了的先不发，写明原因，用户确认是他以后再发，别的收件人照发。收件人照服务器现在的说法算：App 刚打开时手机里的可能是几天前的，所以第一次发之前先向服务器要一遍社群的状态，要不到就先不发，免得发给已经卸任的管理员。手机从来没有核对过、也没有发给过他的常规账号，第一次仍然要信服务器（R4） | `an_admin_with_other_keys_gets_the_report_once_the_user_is_sure`、`the_next_round_does_not_go_to_other_keys`、`every_doubt_holds_the_report_back`、`an_admin_without_an_identity_gets_the_report_once_they_have_one`、`a_report_waits_until_the_phone_has_read_the_community`、`a_report_right_after_the_start_goes_to_the_admins_of_today` |
| T24 | 以别人的名义举报，或者用大量的举报把群主和管理员淹没 | A、C、D | 收件的手机先核对举报人的身份，发来的设备必须由它签过：服务器编出来的设备、整套换掉的身份都不算。只收成员的举报，离开或被移出不到一周的也算；申请中的、被邀请的和陌生人不算。同一个人在一个社群里一天最多收 20 份，等着核对的一共最多 200 份，一个社群的列表最多 1000 份；重发的同一份只算一份 | `a_report_from_somebody_elses_phone_is_dropped`、`only_members_report`、`nobody_fills_the_owners_list`、`the_phone_keeps_so_many_reports`、`every_copy_is_confirmed_and_counts_once` |
| T25 | 诬告：举报一条没有人说过的话，或者把一个人的话算到另一个人头上 | A、C | 举报里不带消息的内容，只写是哪一条，收件的手机自己去找。发送的人和举报里写的不一样，丢掉；手机上和服务器上都找不到，标明“只有举报人这么说”；找得到、但是分不清是谁发的（T15），不写被举报的人 | `the_sender_of_a_reported_message_is_who_sent_it`、`a_message_that_is_gone_is_the_reporters_word`、`a_message_that_nobody_vouches_for_accuses_nobody` |
| T26 | 服务器扣下举报，或者替管理员回一个“收到了”，让举报人以为有人在处理 | A | 扣下拦不住。没有人确认，手机就接着发，一共一周；举报人看得到每位收件人到了哪一步，一周后 App 告诉他没有人确认，提出改向运营者举报。确认只认当初发给的那个身份签过的设备 | `a_report_goes_out_again_until_a_week_is_over`、`only_those_who_got_the_report_confirm_it` |
| T27 | 用户向运营者举报一条消息时，服务器拿另一条顶替它，骗手机交出那一条的密钥 | A | 交密钥之前，手机解开服务器现在给的那一份，和存档里、界面上显示的那条比：发送的人和内容都一样才交（私聊还比发送时写进密文的编号），不一样就整份不交，告诉用户是哪一条。自己发的消息一条也不交，手机没有显示出内容的也不交。撤回了的、没有加密的不需要密钥，只说是哪一条。服务器说那条消息已经没有了：私聊里的交出它的文字，多不出什么，因为那正是用户挑出来给运营者看的，别的消息不在里面；社群频道里的只说是哪一条 | 私聊的 `a_message_that_cannot_go_along_stops_the_report`、频道的 `messages_of_channels_go_to_the_operators_with_their_keys` 和 `a_message_of_a_channel_that_cannot_go_along_stops_the_report`；WP5 的 `a_copy_on_the_server_is_the_message_that_the_phone_has`、WP3 的 `swapped_messages_give_no_key` |
| T28 | 服务器放一个账号进社群，同步和空间的状态里都不提它，只在手机要的整份成员名单里有（发消息之前要，第一次读成员的时候也要）：读得到之后的消息，成员列表里却看不见 | A | 密钥照那份名单给，成员列表也照它（C2 的 `SyncItem::Members`）。空间的状态里没有的，手机自己的名单里还在，就照样列出来；以后要来的名单里没有它，也不拿掉，因为密钥照样给它。只有同步里说它走了才算走。它读得到的第一条消息还是会先发出去（R3） | `who_can_read_along_shows_among_the_members`、`a_whole_list_corrects_who_is_a_member`；真的客户端对一台编出来的服务器：`members_that_only_the_whole_list_names_are_known`；一致性测试 `whole_member_lists_are_told`、`members_come_when_somebody_needs_them` |
| T29 | 服务器让加密频道里的一条消息从手机上消失：用发送的人或者管理员的名义发一个撤回事件。撤回事件不加密，是谁发的只有服务器说了算 | A | 加密过来、读得出来的消息，手机不因为撤回事件就删（[ADR 0033](../adr/0033-messages-of-channels.md) 第 11 条）；没有加密的和读不出来的照删，那些服务器本来就写得出、扣得下。撤回的人在加密的通知里再说一遍（`org.usir.community.recall`）才算数，而且只认通知里写的“哪把密钥的第几条”，不认事件 ID：哪个事件是哪条消息，只有服务器说。删别人的，发通知的要有删除的权限，或者服务器说过删掉它的就是他（后来不是管理员了）；两样都是服务器的话，所以手机自己的服务器和一个成员串通，仍然可以替他编出来（剩下的风险）。写消息的人自己的服务器不行：它能替自己的任何一个账号发出别的服务器也放行的撤回事件，所以删的人和写的人同在那里时，这种撤回事件不算数。服务器也不能借用户自己的手机去删：说“你刚撤回的就是这一条”时，手机先把它要来，比过内容再删。自己发的一条没有等到回答、不知道是哪把密钥的第几条时，手机拿自己在这个频道里做过的密钥去认通知说的是不是它，导入来的密钥不算；说的人没有删除的权限，通知里写的事件 ID 也不记 | `core/usir-core/src/channels/tests/keys.rs` 的 `a_server_alone_deletes_nothing_that_can_be_read`；`core/usir-core/src/channels/tests/sending/recalls.rs` 的 `nobody_else_can_take_a_message_back`、`a_notice_takes_back_the_message_with_its_stamp`、`a_notice_in_doubt_waits`、`the_server_cannot_have_the_user_delete_another_message`、`what_a_former_admin_deleted_goes_as_well`、`a_server_gives_its_accounts_no_right_to_delete`、`an_admin_can_delete_what_had_no_answer`、`nobody_else_takes_back_what_had_no_answer`；两台真实的服务器上，`core/usir-core/tests/devserver/channels.rs` 的 `an_encrypted_channel_says_whose_its_messages_are`、`what_was_taken_back_goes_from_all_phones` |
| T30 | 借换头像让别人的 App 去删不该删的文件：以前的群主用修改过的 App 把社群的头像写成一个群文件的地址，新群主一换头像，他的 App 就把“旧头像”删了 | B、C | 不知道编号的旧头像，App 到社群的文件清单里按地址找，只认清单里写明是社群头像的，群文件不动。成员自己的头像只凭自己声明时拿到的编号删，删之前向服务器再读一遍账号数据，又用上了的不删 | `a_file_of_the_group_stays`、`an_old_answer_takes_no_picture_away` |

## 三件必须写明的事

### 一、频道归谁，由 App 自己核对

空间的状态由服务器给，它想把哪个房间列成频道都行，所以 App 不听它说。房间版本 12 的房间 ID 是建房事件的哈希，服务账号建房时在里面写明：频道属于哪个空间、键和类别，空间和频道都写建的时候加不加密（C4 的 `org.usir.origin`，#436）。WP3 的网关用服务器给的内容、发送者和时间重算一遍，对得上才交给引擎（`room_creation`，#693），引擎只凭它认频道（#441）。规则没有退路：房间版本不是 12、哈希对不上、没有这个字段、写的不是这个空间，一律不当频道。

建房事件以后改不了。#436 之前建的社群没有这个字段，也就没有频道，这样的社群只在开发环境里有过。

核对证明的是“这个房间 ID 就是这份建房事件”，不证明服务账号真的签过它：成员自己的服务器可以编一份，写着服务账号和“不加密”，算出一个新的房间 ID。已经存在的私聊和频道它冒充不了，这正是要堵的洞；编出来的频道里，密钥也只给空间里的人。但是“不加密”三个字证明不了什么，所以 T2 列的那几样，有一条成立就按加密算。

空间也是这样认的，所以这一切有多可靠，要看空间 ID 从哪里来。链接和二维码里的、手机记着的，服务器换不掉；服务器自己说出来的，可以是另编的一个（R1）。

### 二、运营者拉人和换人，效果不一样

拉进一个新账号（T6），成员列表里看得见，历史不会自己交给它。换掉一个真的申请人的身份（T8），列表里看不出来，而且批准时历史就交出去了；申请人的服务器可信也不够，批准的人自己的服务器同样做得到。隐私说明的要点第二节第 3 点写的是第一种，第 4 点写的是第二种；密钥身份的账号由 T8 的核对挡住，常规账号挡不住（R4）。

### 三、只从服务器恢复的手机，仍然要信任服务器

它不记得加入过哪些加密的社群，空间 ID 也是服务器给的。服务器可以拿一个编出来的同名社群顶替，写着不加密（R1）。

## 接受的剩余风险

R8 和 R10（频道归谁听服务器说）随 #441 没有了，编号不再用。

| 编号 | 风险 | 为什么接受 |
| --- | --- | --- |
| R1 | 没有记忆的手机，有两种情形把加密的社群当成自由加入的，用户发的消息就是原文。一种是空间 ID 由服务器给：只从服务器恢复的手机、搜索的结果、收到的邀请，服务器可以换成一个编出来的同名社群。另一种是凭链接或二维码第一次加入，社群建的时候自由加入，后来才改成要审核，之后又没有新建过频道，服务器藏起改过的设置和频道的加密 | App 如实显示“不加密”，用户看得到；以前加入过的人，手机上的记忆挡得住，除非他退出以后把社群从手机上删掉了（R06-40）：那样再加入就和第一次一样，只有这台手机见过加密的那几个频道，SDK 自己还记着，不会把原文发进去。只从服务器恢复的手机属于 R09-20 的第三个限制；以后可以把加入过的加密社群的空间 ID 放进 WP4 的加密记录里一起恢复 |
| R2 | 运营者拉进来的账号能解开此后的消息 | 产品决定，写进隐私说明（要点二.3）；成员列表看得见 |
| R3 | 服务器瞒着的账号（T28），只有整份名单里有。手机第一次读一个社群的成员时要一份，那时已经在的，名单一到就列出来。以后才瞒着放进来的，要等这台手机在社群里发过一条消息：同步漏掉过消息以后，手机发之前再要一份，下一次同步之后看得见，这条消息它已经读得到。从来不发消息的人看不到后来的这些，但是它们也读不到这个人发的什么 | 发之前先给用户看名单，每条消息就都要等。运营者本来就能明着拉人进来（R2），瞒着的只多出这一条 |
| R4 | 服务器把一个成员或申请人换成它自己的一套身份和设备：之后的消息会加密给它，批准时保留期内的历史也会交给它。做得到的有两边：他自己的服务器，对所有人都换；每个成员自己的服务器，在给这个成员的回答里换掉别人，读到这个成员发出的消息，批准的人的服务器还能拿到他交出的历史。服务器还可以藏起“某人被移出”，让一部分手机继续给他密钥 | 社群里成员互相不核对身份（最多 5000 人），SDK 先用先信，审核人也没有办法核对从未见过的常规账号（R09-20 的第一个限制）。密钥身份的申请人核对得了，T8 挡得住。批准的人当面核对过、确认过，或者有私聊的，身份变了会先问（T8）；只在社群里见过的不问，理由见 [wp4-identity.md](wp4-identity.md) 的 R18。常规账号的这一条写在隐私说明里（要点二.4） |
| R5 | 服务器把普通成员说成管理员，或者把保留期改大、把关掉的历史改成打开，让批准的人多拿到一些历史 | 这些设置只有服务器知道，App 无从核对；历史仍然只在有人点了批准之后，只交给被批准的那个人 |
| R6 | 收到的历史可以是编的，或者少了几条 | 加入之前的消息是谁写的，由交历史的管理员作保，这是历史密钥包的做法决定的（ADR 0009） |
| R7 | 成员名单、角色、频道名称、申请和入群问题的答案、收发时间，拒绝、移出和拉黑的理由，服务器都看得到；改过的 App 能看到同群成员的账号 ID、那些理由，和还在等的申请的答案。申请有了结果，社群的服务器就把答案抹掉（ADR 0002 第 14 条），但是抹不掉手机和不守规矩的服务器已经收到的那份；一直没有人处理的申请，答案一直在 | Matrix 的房间状态不加密（R09-12），隐私说明如实写 |
| R9 | 被移出的人留着移出前收到的消息和密钥 | 收不回来（R06-14） |
| R11 | 服务器看得到一位成员的手机在什么时候给群主和全部管理员的设备各发了一条加密的东西，隔一小时、六小时又发一遍，猜得出是举报。看不到理由和写了什么；被举报的是谁，只有管理员或群主自己被举报时，才从收件人里少了他看得出来 | Matrix 的设备间消息，收发双方和时间服务器都知道。要藏起来，得让每台手机不停地发假的 |
| R12 | 服务器从一开始就扣着不给的消息，成员看不出来。原来那条这台手机没有时，抄来的一份会当成新消息显示一次，也就是被推迟了。别的服务器连着发几条写着很旧的时间的消息，能让手机以为更早的过了保留期，不再去要 | 扣下和推迟，转交消息的服务器永远做得到；消息是谁写的、写了什么，它仍然改不了。App 给自己的消息编了号（T22），但是没有拿到密钥、过了保留期也会让编号不连续，现在分不清，所以不提醒 |

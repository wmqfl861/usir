# WP5 威胁模型：私聊的三级传送、直连和中继、私聊只有两个人

- 负责方：wp5（配合：wp3、wp4、wp1）
- 范围：牵线（C4 第三组的设备间消息）、直连和中继的通道（webrtc-rs 的数据通道和局域网 TCP）、会话层的握手和帧（C5）、送达协议（确认、补发、纪元）、传送设置（“绝不使用服务器”和“隐藏 IP”）、私聊只有两个人的密钥规则和对方记录。私聊请求和拉黑的威胁也写在这里，请求、同意和登记对方已经实现（`core/usir-dm/src/engine/`）。文件还没有实现，应对按计划写，标为“计划”。登录和服务器一侧的检查见 [WP1 的威胁模型](wp1-login.md)，身份声明、更换链和对方记录的封装见 [WP4 的威胁模型](wp4-identity.md)。
- 依据：
  - 协议：`docs/protocol/wp5-session.md`、`docs/protocol/wp5-delivery.md`
  - C2：`core/usir-types/src/signaling.rs`、`core/usir-types/src/transport.rs`、`core/usir-types/src/matrix.rs` 的 `KeyRule`
  - WP3 的决定记录 `docs/adr/0008-key-recipient-rules.md`
  - 验证报告 10（送达确认和补发）和 11（中继）
  - 开发计划“技术方案”页的“私聊三级传送的实现”一节
- 日期：2026-12-22

## 要保护的资产

| 编号 | 资产 | 为什么要紧 |
| --- | --- | --- |
| S1 | 私聊的内容：消息、文件、私聊请求的附言 | 只有双方能看到（R09-05、R09-06） |
| S2 | 通道的密钥：牵线时交换的两个随机数、由它们得出的预共享密钥、面对面二维码里的一次性密钥和新手机的静态私钥、Noise 的会话密钥；经服务器那一条路上私聊房间的房间密钥 | 拿到就能解开或冒充一条通道，房间密钥能解开经服务器的消息 |
| S3 | 私聊的对方登记：对方的账号和登记时的交叉签名主公钥，密钥身份再加更换链的末端；它在服务器上的加密副本（对方记录）和记录密钥 | 登记错了，房间密钥和牵线会发给冒充者（R07-33） |
| S4 | 网络地址：本机各接口的地址、经 STUN 得到的公网地址、中继分配的地址 | 直连时对方必然看到；开启“隐藏 IP”后只有自己的服务器能看到（R07-34、R07-40） |
| S5 | 通信的元数据：谁和谁在什么时候联系、是否在线、消息的大小和时间 | 服务器和中继必然看到一部分（R07-19、R07-25、R07-36），不能让别人看到更多 |
| S6 | 传送设置：“绝不使用服务器”和“隐藏 IP”在每段私聊里的取值 | 只告诉对方，服务器看不到（R07-11） |
| S7 | 送达的一致性：两边存档里的消息集合和顺序 | 丢消息、重复、乱序，或者让发送方以为送到了 |
| S8 | 面对面迁移的通道 | 迁移经它送出全部聊天记录、密钥和身份种子（内容的格式归 WP4） |

## 参与方和信任边界

```text
甲的 App（usir-dm 送达协议、usir-p2p 通道和握手、usir-matrix 和 matrix-sdk）
   │  ① 牵线：Olm 加密的设备间消息，经甲、乙两人的服务器
   │  ② 经服务器：私聊房间里 Megolm 加密的事件
   │  ③ 直连或经中继：DTLS 加 SCTP 的数据通道，里面是 Noise 握手和逐帧加密
   ▼
甲的服务器（Synapse + U社 模块，带一台 coturn）── 联邦 ── 乙的服务器（带一台 coturn）
   ▲                                                         ▲
   └──── 直连：两台手机之间的 UDP ─────────────────────────────┘
         经中继：甲 ↔ 甲的 coturn ↔ 乙的 coturn ↔ 乙（同在一台服务器时只经一台）
面对面迁移：新旧两台手机在同一局域网里，TCP 上是 Noise 握手和逐帧加密
```

- App 和核心库：可信。双方的 App 都可能被修改（见攻击者 C），自己的 App 可信。
- matrix-sdk：同一进程，可信。它分发房间密钥和信任身份的做法不够严，WP3 用两个存储包装收紧（ADR 0008），本模型以收紧后的行为为准。
- 双方的服务器：对可用性可信，对内容和身份不可信。它们转交牵线、私聊房间的事件、私聊请求和提醒，看得到元数据，可以扣下、延迟、重放、伪造未加密的部分，可以往房间里加账号、替用户换身份和设备。
- 中继（各自服务器的 coturn）：只转发。它看得到自己一侧用户的地址、对端中继的地址、流量的大小和时间，看不到内容。中继的运营者就是那台服务器的运营者。
- 对方：私聊的合法参与者，但可能用修改过的客户端。
- 网络：两台手机之间、手机和中继之间、局域网里，都可能有人窃听和篡改。

## 攻击者和他们的能力

| 编号 | 攻击者 | 能做什么 | 假设做不到的 |
| --- | --- | --- | --- |
| A | 服务器的运营者，任何一方的，包括联邦路上的 | 扣下、延迟、重放、重排设备间消息和房间事件；以自己用户的名义发邀请、用管理接口把第三个账号加进私聊房间；替用户换上新的交叉签名身份和设备，决定新手机先看到哪套身份；扣下或摆回旧的对方记录；从牵线和提醒的往返推断在线；给自己用户发的中继凭据和地址是它定的 | 破解 Olm、Megolm、DTLS、Noise 和 ChaCha20-Poly1305，伪造 Ed25519 签名 |
| B | 网络上的攻击者 | 窃听、篡改、注入 UDP 和 TCP 的包，冒充 STUN 和 TURN 的回答，重放握手消息 | 同上 |
| C | 用修改过的客户端的对方 | 不理会传送设置，把消息存到服务器上；发不合规的帧、超长的帧、超前的时钟、多出来的回执；大量发起连接；要求只用中继或不用中继 | 拿到对方没有发出的东西 |
| D | 其他用户、陌生人 | 发私聊请求、探测、连接邀请和提醒，冒称来自某个社群，刷频率 | 伪造别人设备的 Olm 消息 |
| E | 同一局域网里的人（面对面迁移时） | 连接新手机监听的端口，发错的握手消息，重放旧手机的第一条消息 | 拿到二维码里的一次性密钥和新手机的私钥（见 R9） |
| F | 拿到旧备份、旧设备或旧 Olm 会话的人 | 用较早的备份恢复，读旧设备上的存档和会话 | 拿到之后才产生的会话密钥 |

## 威胁、应对和测试

Rust 的测试在 `core/usir-p2p`（`src/webrtc/tests.rs`、`src/session/tests.rs`、`src/local/tests.rs`、`src/signaling.rs`、`tests/vectors.rs`、`tests/devserver.rs`）、`core/usir-dm`（`src/delivery/tests.rs`、`tests/delivery/`、`tests/engine/`、`tests/frames.rs`）、`core/usir-types/src/signaling.rs` 和 `core/usir-testkit/src/transport/`。样例在 `contracts/testvectors/p2p/`。WP3 的密钥规则在 `core/usir-testkit/src/matrix/conformance.rs` 里，同一套测试对着假实现和真实的开发服务器跑。

| 编号 | 威胁 | 攻击者 | 应对 | 测试 |
| --- | --- | --- | --- | --- |
| T1 | 伪造、重放或延迟牵线消息，让手机在不该连的时候去连，或者接上另一次牵线 | A、B、D | 牵线只走 Olm 加密的设备间消息，发出时带时间和有效期（连接邀请 10 秒，`watch` 24 小时），收到时按本机时钟判断，双方时钟的容差 30 秒，过期和格式不对的一律丢弃；只认解得开、来自已知设备的消息；每次牵线有自己的会话编号，一次邀请只能应答一次，迟到的应答回 `bye` | `signaling.rs::tests::only_well_formed_fresh_signals_are_passed_on`、`signals_from_unknown_devices_are_dropped`；`usir-types` 的 `freshness_allows_for_clock_differences`、`malformed_signals_are_rejected`；`webrtc/tests.rs::only_offers_can_be_accepted_and_only_once`、`an_offer_nobody_answers_expires_and_a_late_answer_gets_a_bye`；`attempt/tests.rs::an_answer_that_comes_in_as_the_offer_expires_gets_one_bye` |
| T2 | 在 DTLS 上做中间人：服务器换掉连接描述里的证书指纹，或者网络上的人冒充一端 | A、B | 每条通道建立后做一次 Noise 握手（私聊 NNpsk0），预共享密钥由双方各出的一个随机数经 HKDF 得出，随机数只在端到端加密的牵线里；前言绑定房间、牵线会话、双方的账号、设备和 DTLS 连接里真实的证书指纹。任何一项对不上，第一条握手消息就核对不过 | `webrtc/tests.rs::a_changed_nonce_fails_the_handshake_on_both_sides`、`a_changed_certificate_fingerprint_keeps_the_channel_from_coming_up`；`session/tests.rs::every_bound_part_must_match`、`the_pre_shared_key_depends_on_both_nonces_in_order`；样例 `handshake.json` 的 `mismatches` 和 `vectors.rs::a_responder_with_another_binding_rejects_message_1` |
| T3 | 篡改、重放、丢弃或拼接通道里的帧 | A、B | 握手之后逐帧认证加密，计数器是隐含的，任何一帧被改、重放或少了都关闭通道；帧长有上限 | `session/tests.rs::a_changed_replayed_or_missing_frame_closes_the_channel`、`frames_beyond_the_limit_are_refused`、`frames_on_the_wire_are_encrypted`；样例 `handshake.json` 的 `rejections` |
| T4 | 重放第一条握手消息，或者事后拿到预共享密钥，解开录下的通道 | B、F | 第一条消息只靠预共享密钥，不具前向保密，所以不带载荷；重放的人拿不到发起方的临时私钥，算不出会话密钥；第二条消息之后有前向保密 | `vectors.rs::changed_and_replayed_messages_are_rejected`；`session/tests.rs::handshake_messages_must_be_exactly_two_keys_long`；协议第 9 节 |
| T5 | 对方同意之前就拿到我的地址 | D | 发起方收到应答之后才收集和发出自己的候选，连接描述里不带候选；不用多播 DNS。发出邀请和应答都要双方已经在这段私聊里、用户没有拉黑对方：请求还没有回答时不应答，对方拿不到地址；对方拒绝、退出，或者用户拉黑、删掉私聊时，正在建的连接一个字也不再发，后收集到的候选也不发（验收标准第 10 条） | `webrtc/tests.rs::descriptions_carry_no_candidates_and_the_caller_sends_its_own_only_after_the_answer`；假实现 `the_offering_side_sends_candidates_only_after_the_answer`；`tests/engine/channels.rs::before_the_user_accepts_the_phone_answers_nothing`、`an_attempt_ends_without_a_word_when_the_user_blocks_the_peer`、`there_is_no_channel_after_the_user_left_the_chat_or_blocked_the_peer` |
| T6 | 开了“隐藏 IP”仍然漏出地址，例如修改过的对方客户端不肯只用中继 | C | 任何一方在邀请或应答里要求只用中继，双方都只收集中继候选，自己这一侧不收集本机地址，所以对方的客户端怎样改都拿不到；发出的中继候选把相关地址写成 `0.0.0.0` 和端口 9；本机没有中继时立刻失败，不退回直连。私聊引擎每次建通道都看双方的设置，认不出的设备说要隐藏也照做（只会更严）；直连的通道或者正在建的连接，任何一方打开“隐藏 IP”就马上放弃，改经中继重建，已经在路上的应答后面也不再跟着发地址；设置还读不到时不建通道。可以只对一个人打开，接受请求时当场打开的，从第一条通道起就只经中继；和这个人的每段私聊都算（双方同时发起时会有两段），后来的也算，不然他从另一段看得到地址。自己的服务器没有中继时打不开；已经打开而中继没有了，或者对方打开了，通道就建不起来，按对方不在线处理，不退回直连 | `webrtc/tests.rs::when_the_peer_asks_for_relays_only_the_caller_sends_no_direct_candidate`、`with_relays_only_no_packet_goes_straight_to_the_peer`（对方偏要给出自己的地址，手机也不往那里发一个包）、`relay_candidates_do_not_tell_where_they_were_gathered`、`relays_only_without_a_relay_fail_at_once`；开发环境 `usir-p2p` 的 `devserver.rs` 的三个只用中继的情形（核对每个候选）；`tests/engine/channels.rs::when_one_side_hides_its_address_only_relays_are_used`、`a_direct_channel_gives_way_to_relays_when_one_side_hides_its_address`、`an_answer_that_is_on_its_way_brings_no_address_after_it`；`tests/engine/moments.rs::a_device_that_is_not_known_yet_can_ask_to_hide_the_addresses`、`there_is_no_channel_while_the_settings_cannot_be_read`；`tests/engine/choices.rs::who_accepts_can_hide_the_address_from_the_beginning`、`the_address_is_hidden_from_a_person_in_every_chat`、`without_a_relay_for_who_wants_one_the_peer_counts_as_away`、`a_peer_that_turns_out_to_hide_its_address_gets_none_of_a_phone_without_a_relay`；随机测试每一步都查；`docs/verification/11-relay.md` |
| T7 | 用对方的或社群服务器的中继，让那台服务器看到我的地址 | A | 每个账号只用自己服务器发的凭据和地址：App 的 `IceServerSource` 只有 `OwnRelay` 一种，它只问登录的那台服务器（C3 `getRelayCredentials`），公网地址也向同一台的中继问；牵线消息里不带服务器的地址，对方给不了 | `devserver.rs::accounts_of_two_servers_meet_through_their_own_relays`；`webrtc/relay/tests.rs`；整个引擎在两台真实服务器上，各自向自己的服务器要中继 `tests/devserver/apps.rs::two_open_apps_talk_through_the_relays_of_both_servers` |
| T8 | 塞进候选地址，让手机去探测本机、内网或任意地址 | C | 只收 UDP 的 IP 地址候选，不收环回、链路本地、主机名和 TCP 候选，每次最多 64 个；连通检查只在对方同意之后发生（T5）。内网地址仍然收，同一局域网里的直连要用它（R8） | `webrtc/tests.rs::only_udp_candidates_with_plain_addresses_are_used` |
| T9 | 服务器往私聊房间里加进第三个账号，让它收到房间密钥或往会话里插话 | A | 房间密钥只给登记的对方：WP3 收窄 SDK 挑收件人时看到的成员，并在 SDK 存入出站会话时逐台核对设备（ADR 0008）；第三个账号的事件不交给会话，同步时报 `ExtraMember`；服务器端的“私聊只有两个账号”（WP1 #304）是另一层，不依赖它 | `conformance.rs::direct_chats_keep_third_accounts_out`（真实的开发服务器上，第三个账号收不到任何设备间消息，解不开任何一条，它的事件不出现）；第一组对抗测试 `core/usir-dm/tests/devserver/main.rs`：按私聊模板建的房间，开发环境的开关关掉服务器端的规则，以一方的名义邀请第三个账号并让它加入；同一台服务器和对方在另一台服务器两种 |
| T10 | 服务器替对方换上新的交叉签名身份和设备，让房间密钥、牵线和设备间消息发给冒充者 | A | 房间密钥只发给登记的主公钥签过的设备，对方的主公钥不是登记的那把时什么都不发（`USIR_MATRIX_PEER_KEY_CHANGED`）；送达层在用户确认新身份之前什么都不发，确认之后开新纪元；身份一变，开着的通道就算断开，通到旧身份的设备，确认之前也不建新的，不应答邀请。这一条送达层和建通道的规则各守一层。每一条设备间消息（请求、牵线、回执、撤回、传送设置）发的时候都写明登记的主公钥（C2 `send_to_device` 的 `signed_by`，牵线的 `Signaling::send`、`ConnectRequest` 和 `Connector::accept` 都带着它）：账号现在的主公钥就是这一把，这个身份又签过马上要加密给的那一份设备密钥，才发，其余的放进 `failed`。所以核对之后、发送之前换了身份，或者同一个设备编号下面换了一台手机（SDK 会忘掉服务器说没有了的设备，附录三），都只会让这一次发送失败。收到的牵线同样只认登记的主公钥签过的设备（`IncomingSignal` 带着设备的公钥和签它的主公钥）：服务器用对方设备的编号另造一台，替对方应答不了，也结束不了正在建的连接；它发来的邀请不应答，也不回 `bye`，不然服务器就能知道手机在线、拿到它的地址。收到的请求也只认核对到的主公钥签过的设备。对方更换身份密钥的几秒里，声明和它的主公钥对不上：私聊显示“对方正在更新”，这期间同样什么都不发，一分钟后再核对，还对不上才警告；服务器一直这样摆，也只能让私聊停下来。私聊删掉以后，手机仍记着对方的登记：不然服务器只要让对方看上去退出了，等用户删掉私聊、重新发起，就能换上自己的身份。收到的消息、回执、撤回和传送设置也只认登记的主公钥签过的设备，按设备的公钥认：签它的是另一个身份时不显示、不回执、不算数，那条消息记下来，用户确认这个身份之后再从服务器取 | `conformance.rs::direct_chats_need_the_registered_master_key`、`to_device_messages_need_the_identitys_signature`；`usir-matrix` 的 `tests/swapped_device.rs::a_phone_swapped_under_the_same_id_gets_nothing`（真的客户端，服务器先说对方没有手机、再用同一个编号摆出自己的）；`signaling.rs::tests::an_impostor_gets_no_signals`；`webrtc/tests.rs::phones_of_another_identity_get_no_signals`、`a_phone_made_up_under_the_peers_id_has_no_say`；`signaling.rs::tests::a_made_up_phone_is_told_from_the_real_one`；`delivery/tests.rs::a_changed_identity_holds_everything_until_confirmed`、`a_changed_identity_ends_the_channel`；`tests/engine/channels.rs::a_new_identity_of_the_peer_ends_the_channel_until_the_user_confirms_it`；`tests/engine/moments.rs::a_channel_ends_as_soon_as_the_check_finds_another_identity`；`tests/engine/peers.rs::a_request_does_not_go_to_an_identity_that_took_the_place_of_the_peers`、`an_identity_swapped_right_after_the_check_does_not_get_the_request`、`a_swapped_identity_stops_the_chat_until_the_user_confirms_it`、`deleting_a_chat_does_not_make_the_peer_a_stranger`；`tests/engine/trust.rs::nothing_goes_to_a_new_identity_before_the_user_confirms_it`、`what_an_impostor_writes_shows_only_once_the_user_took_it_for_the_peer`、`nothing_of_a_device_that_the_server_made_up_counts`；随机测试 `tests/engine/random.rs::nothing_goes_to_an_identity_that_the_user_did_not_confirm`；计划中的第二组对抗测试 |
| T11 | 服务器伪造私聊请求，或者伪造对方同意 | A | 每个请求带一条端到端加密的 `org.usir.dm.request`，接收方只显示和房间邀请对得上的请求：同一个账号、同一个房间，加密它的设备由这个账号当前的主公钥签过。设备按公钥认，不按编号：服务器可以用真设备的编号另造一台，发来的消息 SDK 照样解密。登记发来它的账号。对方的身份已经在本机记住或当面核对过时，服务器伪造不了它，换了身份的请求带着告警显示。用户当面核对或确认的时候还没有私聊也算：引擎当时就记下这把主公钥，以后的请求和发起都拿它来比。首次联系见“必须写明的三点”第一点。自己的同意只由用户在这台手机上做：服务器说这个账号已经加入，请求仍然是请求。对方的同意是他加入房间，这个加入服务器伪造得了，但伪造了也拿不到什么：消息和密钥仍然只给登记的对方，还没有同意的对方，他的 App 不应答（T5、T12）。对方的手机发来的消息和撤回服务器伪造不了，收到了就算他同意了，不用等服务器说他加入 | `tests/engine/requests.rs::a_request_from_another_account_than_the_invitation_does_not_show`、`a_request_from_a_device_that_the_identity_does_not_vouch_for_does_not_show`、`a_request_from_a_device_made_up_under_the_id_of_a_real_one_does_not_show`、`the_identity_that_was_checked_has_to_vouch_for_the_device`、`a_request_that_replaces_the_checked_one_has_to_pass_its_own_check`；`tests/engine/peers.rs::an_identity_that_the_user_met_before_there_was_a_chat_counts`、`deleting_a_chat_does_not_make_the_peer_a_stranger`；`tests/engine/faults.rs::accepting_without_a_network_fails_and_can_be_tried_again`（服务器说已经加入）；`tests/engine/messages.rs::a_message_that_comes_before_the_phone_knows_that_the_peer_accepted_shows`、`tests/engine/recalls.rs::a_recall_that_is_quicker_than_the_answer_to_the_request_counts`；随机测试 `tests/engine/random.rs::the_phones_agree_once_everything_works_again`（没有用户同意过的私聊从不变成进行中） |
| T12 | 探测出一个还没同意、或者已经拉黑的人是否在线 | A、D | 用户回答之前和拉黑之后不回应探测、连接邀请和上线通知。对方和它的服务器做了别的什么，手机也只改自己的列表，不出声：对方换了设备或身份、撤回请求、离开房间时，不去查它，也不退出房间；同一个账号再发来请求时，前一个房间等用户回答了这个账号再退出；用户打开请求也不查，点了接受才查。拉黑的账号发来的请求和消息不显示、不核对，不给回执，也不告诉它传送设置，它改了传送设置只记下来，取消拉黑以后才补查还在的私聊。用户自己撤回一条消息是例外：那条消息还在被拉黑的人的手机上，所以要告诉他。手机为它只查一次他的设备，只发一次，他的服务器看得到这一次；他没有设备，或者服务器拒绝了 5 次，就等到取消拉黑。之后他和他的服务器再做什么，都不会让手机再动。已经同意的对方也一样有限度：认不出的设备发来回执或设置时，每台设备最多查两次（T18）。例外有两样。一样是显示请求之前的那次核对（T11），它要查对方的主公钥，对方的服务器可能看得到（R14）：查得到时只查一次，对方正在更换身份时一分钟后再查一次；查不到或者核对不过时用户什么也看不到，所以一个账号最多查七次（隔 1 分钟、10 分钟、1 小时、6 小时、1 天、3 天），打开 App 不会提前，再发请求也不重新计数，满了以后每三天最多一次，请求本身等一周就丢掉。另一样是自动拒绝：用户关掉“同社群成员可以直接发起私聊”以后，手机替他拒绝同社群成员的请求，对方由此看得出手机在线。所以只答核对过确实同在那个社群的人（T25），同一个账号 24 小时一次，24 小时内最多 10 个账号，其余的先等着，等的时候不去查他；社群的名字谁都写得出来，不在里面的人得不到回答，和核对不过的请求一样。在线状态只用来决定能否直连，不进界面的接口。叫用户上线的提醒来了，手机也什么都不回（T26）。不应答的邀请连 `bye` 也不回，和 App 没有打开时看上去一样；拉黑之后，对方对早先一条邀请的迟到的应答也不回（平常回一条 `bye`） | `tests/engine/requests.rs::before_the_user_answers_the_phone_does_not_react`、`a_newer_request_of_the_same_account_replaces_the_older_one`、`a_replaced_request_that_is_withdrawn_or_blocked_is_forgotten`、`a_blocked_account_gets_no_answer`、`a_request_of_ones_own_rests_while_the_peer_is_blocked`、`a_block_outlives_the_app_and_its_chats`；`tests/engine/trust.rs::a_blocked_peer_is_not_heard_and_hears_nothing`；`tests/engine/recalls.rs::an_account_that_the_user_blocked_hears_of_a_recall_once`、`a_blocked_account_that_nothing_reaches_is_not_tried_for_ever`、`a_recall_of_a_blocked_account_counts_once_the_user_unblocks_it`；`tests/engine/messages.rs::a_message_that_comes_before_the_answer_is_not_looked_up`；`tests/engine/faults.rs::a_requester_whose_check_always_fails_is_checked_seven_times`、`asking_again_and_again_gives_few_more_checks`；`tests/engine/peers.rs::a_requester_that_changes_its_identity_is_checked_once_more`；`tests/engine/communities.rs::whoever_is_not_in_the_community_gets_no_answer`、`an_account_is_declined_once_a_day`、`few_accounts_are_declined_a_day`；`tests/engine/channels.rs::before_the_user_accepts_the_phone_answers_nothing`、`a_blocked_peer_gets_no_answer`、`a_late_answer_gets_no_word_once_the_chat_is_over`、`a_signal_about_another_chat_counts_for_nothing`；`tests/engine/moments.rs::the_phone_looks_for_no_device_that_cannot_be_the_peers`；随机测试每一步都查 |
| T13 | 服务器扣下、重复、重排或重放私聊房间里的事件，让消息丢失、重复，或者让发送方以为送到了 | A | 送达协议自己编号和确认：消息编号去重，每个纪元的序号连续，回执和摘要只认收到的；服务器丢掉的消息在下次通道打开或对方上线时补发。同一份密文换一个事件再来，SDK 照样解开（见下面第三节的表），挡住它的是密文里面的消息编号。密钥晚到、解不开的消息隔一会儿再从服务器取，取到服务器删掉它为止；没有显示过的消息始终不回执，发送方看得到它没有送到 | `delivery/tests.rs::every_copy_is_confirmed_and_stored_once_per_path`、`a_channel_brings_back_what_the_server_dropped`、`a_receipt_that_skips_a_server_copy_brings_it_again_after_a_minute`；性质测试 `tests/delivery/`（四组各 2 万例）；`docs/verification/10-delivery-ack.md`；`tests/engine/messages.rs::a_message_whose_key_comes_late_is_fetched`、`what_the_server_deleted_comes_again_once_the_peer_is_there`、`a_message_whose_answer_gets_lost_shows_once`；随机测试 `tests/engine/random.rs::the_phones_agree_once_everything_works_again` |
| T14 | 修改过的对方客户端用假回执、超前的时钟或旧纪元的副本打乱编号和顺序，或者用嵌套很深的内容让 App 和备份文件读不下去 | C | 回执超过发出的最大序号时按发出的修正；时钟值超前超过上界的，排在已经有的消息后面；比开头的附言还早的，排在附言后面，所以他写不出看起来在请求之前就说过的话；旧纪元的副本保存但不计数；格式不对的帧拒收；内容嵌套超过 16 层的消息丢掉，不进存档也不回执；读 JSON 的库自己用的标记（`$serde_json::private::` 开头的键）也不收，它会让同一条内容再读一遍时变样、层数从头数 | `delivery/tests.rs::receipts_beyond_what_was_sent_heal_the_numbering`、`clocks_merge_unless_far_ahead`、`nothing_comes_before_the_note`、`copies_from_an_older_epoch_are_kept_but_not_counted`、`receipts_for_an_older_epoch_or_malformed_ones_change_nothing`；`delivery/wire.rs::content_that_nests_too_deep_is_no_message`、`content_that_reads_differently_once_it_was_written_is_no_message`；`frames.rs::unknown_fields_are_skipped_and_unreadable_frames_refused`；`tests/engine/notes.rs::the_note_stays_the_first_message_when_a_clock_is_set` |
| T15 | 从较早的备份恢复、重装，或者旧设备上的副本迟到，造成误确认或重复，或者把用户早已不想发的消息发出去 | F | 自己从备份恢复到另一台设备、重装、对方忘了回执时都开新纪元，没确认的用原编号重发；新设备不收给旧安装的回执。备份之后改过的传送设置，对方的手机记着更大的版本号，说出来以后两边重新对齐。换手机期间撤回的请求和邀请、结束的私聊，备份里还是老样子：新手机第一次同步完成之后，账号已经不在的房间就算结束，请求不再显示，私聊留着消息。从备份文件来的、对方还没有确认的消息，停下来等用户决定，只有交给服务器还不到 3 天的自己再发一次，对方反正会收到；写备份的时候又写的，和送达状态这个版本读不懂的，也等用户决定。对方确认过的不再发，撤回过的不发，剩下的例外见 R18 | `tests/delivery/main.rs::a_restore_loses_only_what_came_after_the_backup`、`a_reinstall_does_not_take_receipts_meant_for_the_old_install`、`a_late_copy_of_an_older_epoch_confirms_nothing_of_the_new_one`；`tests/engine/settings.rs::a_phone_with_an_older_backup_takes_up_the_settings_again`；`tests/engine/moving.rs`；`tests/engine/backup.rs::what_waited_in_a_file_goes_when_the_user_says_so`、`what_the_server_took_lately_goes_again_by_itself`、`what_the_user_wrote_while_the_app_wrote_the_backup_waits_as_well`、`messages_whose_state_the_phone_cannot_read_wait_for_the_user`、`an_old_backup_undoes_nothing_on_the_phone_that_wrote_it`；随机测试里换手机和再导入一次 |
| T16 | 服务器从房间事件或账号数据里读出传送设置 | A | 传送设置只经加密的设备间消息（`org.usir.dm.policy` 和请求 `org.usir.dm.request`）和握手之后的 `Hello` 交换，不进任何房间事件和账号数据 | `tests/engine/settings.rs::the_server_cannot_read_the_settings_anywhere`；`frames.rs`（`Hello` 带传送设置）；`tests/engine/channels.rs::the_settings_of_a_side_reach_the_other_over_the_channel` |
| T17 | 选了“绝不使用服务器”的消息被悄悄存到服务器 | A、C | 自己的 App：只要有一方选了，双方的消息都不发到服务器，只等通道。例外只有用户亲手给的：自己选了、对方没选时，App 就等着的每一条问用户，允许的那一条才发；允许只管这一条，可以收回，服务器和对方说什么都换不来，对方也选了时不给。经服务器来的消息，回执也经服务器回：那是加密的设备间消息，不留在房间里，服务器本来就知道消息被取走了；从通道来的不这样回。用户的撤回也是这样的设备间消息，不看双方的设置，里面只写着撤回哪一条（T24）。还不知道对方的设置时什么都不发，所以服务器扣下设置换不来消息；它扣下的是后来的改动时见 R15。认不出是哪台设备发来的设置（对方刚换的手机，或者服务器造的设备）存着，找过这台设备之前也不发，App 重启也记得；用户回答请求之前、拉黑期间收到的，同样等到能查的时候再定。能不能经服务器只在引擎的一个地方判断，每次状态变化都重新算。对方的修改过的客户端仍然可以把收到的消息存上去（R6） | `delivery/tests.rs::messages_wait_without_a_path`、`only_exceptions_go_to_the_server_while_this_side_keeps_off_it`、`an_exception_is_only_from_the_choice_of_this_side`、`receipts_wait_for_a_channel_when_the_server_is_off_limits`、`what_came_through_the_server_gets_its_receipt_there`；性质测试 `tests/delivery/` 每一步都查；`tests/engine/choices.rs::while_the_peer_is_away_the_choices_of_both_decide`、`the_user_decides_for_each_message`、`nobody_makes_an_exception_from_the_choice_of_the_peer`、`an_exception_that_the_user_takes_back_in_time_counts_for_nothing`；`tests/engine/settings.rs::either_side_alone_keeps_the_messages_of_both_off_the_server`、`a_message_that_has_not_begun_stays_off_the_server_when_a_setting_changes`、`a_change_before_the_answer_to_the_request_counts`、`a_new_phone_is_told_what_the_old_one_never_saw`；`tests/engine/trust.rs::what_an_unknown_device_tells_as_settings_keeps_messages_off_the_server_until_it_was_looked_for`、`what_a_new_phone_tells_before_the_user_answers_counts_from_the_answer_on`、`a_setting_that_a_blocked_peer_changes_counts_once_it_is_unblocked`；随机测试 `tests/engine/random.rs::the_phones_agree_once_everything_works_again` 每一步都查；两台真实服务器上 `tests/devserver/apps.rs::two_open_apps_talk_past_both_servers`、`two_open_apps_talk_through_the_relays_of_both_servers`：选了以后两台服务器的房间里没有新增任何事件，`what_the_user_allows_is_all_that_the_servers_get`：新增的只有用户允许的那一条（验收标准第 5 条） |
| T18 | 用大量的连接邀请、探测、请求和提醒拖垮手机或骚扰用户 | C、D | 一次邀请只应答一次，每次尝试限时 30 秒，同一会话 30 秒内不重复探测，没有结果就越来越少，同时最多为 8 段不在屏幕上的私聊发邀请；已经同意的对方不停地发邀请时，每次同步最多应答最后一条，前一条的连接随之放弃，每段私聊只有一条，用户嫌它耗电可以拉黑；候选最多 64 个，帧长有上限；面对面同时最多 8 个握手、每个限时 10 秒；请求和提醒的频率上限在服务器端（WP1 #304：每天 30 个请求，对同一个人每小时 3 次提醒），提醒的频率客户端也限，同样每小时 3 次，和他的几段私聊合起来算；不想让社群里的人来找的用户可以关掉这样的请求，手机自己处理，不显示；等着再取的消息每段私聊最多记 200 条，同时最多取 2 条；认不出的设备发来的回执和设置，每个对方最多记 5 台、每台最多留 5 条，每台只去查两次对方的设备（马上一次，下一次同步完成之后再一次），没有私聊、没有同意或者拉黑的账号一次也不查 | `webrtc/tests.rs::the_channel_does_not_come_up_after_its_lifetime`；`local/tests.rs::silent_connections_are_closed_after_the_time_limit_and_there_are_few_at_once`；WP1 的 `server/synapse-modules/tests/dm/test_rules.py`；`tests/engine/trust.rs::a_device_that_the_server_made_up_is_looked_for_twice`、`a_new_phone_that_is_not_listed_yet_is_found_after_the_next_sync`；`tests/engine/communities.rs::a_user_who_wants_none_does_not_see_them_and_the_other_is_declined`；`tests/engine/nudges.rs::an_hour_has_three_nudges_for_each_peer`、`both_chats_with_a_peer_share_the_count`；`tests/engine/channels.rs::offers_to_a_peer_that_is_away_become_rarer`、`chats_that_are_not_on_the_screen_take_turns`、`phones_that_do_not_reach_each_other_do_not_keep_asking` |
| T19 | 面对面迁移时，同一局域网里的人冒充新手机，或者抢先连上 | E | NKpsk0：旧手机只和持有二维码里那把公钥的私钥的设备完成握手；一次性密钥只在二维码里；旧手机只连同一网段的地址，新手机只收本机局域网网段来的连接；一张二维码只接受一次握手。抢先连上的只能让二维码作废（R10）。握手证明不了旧手机是谁，所以两台手机的第一帧各自签握手摘要：密钥身份用身份的密钥，常规账号用设备密钥。常规账号的设备公钥是服务器给的，另外要用户把旧手机上的六位数字输到新手机上，不只凭服务器的说法（WP4 的 [迁移协议](../protocol/wp4-migration.md) 第 3、4 节） | `local/tests.rs::every_part_of_the_invite_and_the_device_must_match`、`a_whole_message_that_fails_spends_the_invite`、`connections_from_outside_the_local_networks_are_turned_away`、`only_hosts_on_a_subnet_of_this_phone_are_dialed`；`session/tests.rs::only_the_listening_side_has_a_static_key` |
| T20 | 地址、候选、随机数、中继凭据或帧的内容进了日志 | A、F | 格式不对的牵线消息丢弃时不记内容（里面可能有地址）；随机数、一次性密钥和公钥的 `Debug` 不显示内容，中继凭据的 `Debug` 只显示地址；webrtc-rs 和 ICE 的日志目标由组装方关掉（已告诉 WP3） | `usir-types` 的 `nonce_is_32_bytes_and_hidden`；`webrtc/tests.rs::relay_servers_need_a_turn_address_webrtc_can_parse`（最后几行核对 `Debug`）；`local/tests.rs::invites_do_not_show_their_keys_or_addresses` |
| T21 | 降级：让双方用旧的、弱的协议版本或握手模式 | A、B | 没有协商：握手模式由通道的种类决定，协议版本写在前言里，版本不同握手就失败；牵线消息读得懂更高的版本号但不会因此换协议 | `session/tests.rs::the_two_kinds_of_channel_use_their_own_pattern`；`vectors.rs::the_protocols_are_the_ones_of_the_vectors`；`usir-types` 的 `higher_versions_and_unknown_fields_are_read` |
| T22 | 服务器绕开加密：不给房间的加密设置（同步里藏起 `m.room.encryption`，单独问时答没有），让手机把消息的原文发给它；或者冒充对方往私聊里写消息，不加密地写，或者用塞进对方账号的设备加密了写 | A | 发：加不加密由登记对方时设的密钥规则决定，服务器说房间没加密时什么都不发（C2，WP3 的 #402）。SDK 自己只记得这台手机建的房间是加密的，受邀的一方和换了手机的一方要听服务器的。收：没有加密过来的、解不开的事件和状态事件都不算私聊消息。SDK 对没有签名的设备发来的消息也照样解密（见下面第三点），所以私聊引擎逐条核对加密它的设备，只收登记的主公钥签过的 | `delivery/wire.rs::what_the_server_can_write_itself_is_no_message`；`tests/engine/trust.rs::nothing_of_a_device_that_the_server_made_up_counts`、`what_an_impostor_writes_shows_only_once_the_user_took_it_for_the_peer`；发的一边在 WP3 的 #402 |
| T23 | 服务器把别的房间当成新的私聊塞进来：拿我已经在的社群频道冒充一个私聊请求，或者发起私聊时答一个旧房间的编号。这样这个房间的密钥规则会被私聊的换掉，删掉私聊时还会退出那个频道；对方是社群的服务账号时，它就成了密钥的接收者 | A | 私聊的房间必须是发起的那一方建的（C2 的 `room_creator`），没有被社群那边登记过密钥规则，里面也没有双方以外的人。对不上的邀请和请求都不要，不显示，也不退出那个房间；发起时答来旧房间的，发起失败。建房者还不知道时不显示。已经登记过的私聊反过来：服务器后来说它的房间是社群的频道、或者说是别人建的，私聊都不会不见，房间仍然用私聊的那条密钥规则，C2 也不让别的规则换掉它（不然服务器一句话就能让私聊连同记录从列表里消失，再借频道的规则把密钥给别人）。已经加入的房间，建房者由房间编号证明（版本 12 的房间编号就是建房事件的哈希，ADR 0008）。被邀请、还没有加入时，邀请带来的建房事件核对不了，更早版本的房间也证明不了，这两种仍然是服务器说了算；它在这里说谎换不来密钥，房间的密钥只给用户接受或者选定的那个人。剩下一种情形认不出来：频道刚建好、社群那边还没有登记，里面只有建它的服务账号和我（或者服务器藏起了别人），而请求正是这个服务账号发来的。它会显示成服务账号的请求，用户点了接受，频道才会换成私聊的规则、从社群里不见 | `tests/engine/origin.rs::a_channel_of_a_community_is_no_direct_chat`、`a_room_that_somebody_else_created_is_no_direct_chat`、`a_new_chat_takes_no_room_that_was_there_before`、`a_new_chat_goes_when_its_room_turns_out_to_be_another_ones`、`a_chat_stays_when_the_server_says_its_room_is_a_channel`、`a_chat_stays_when_the_server_shows_another_creator_of_its_room`、`the_archive_has_a_chat_before_its_room_has_a_key_rule` |
| T24 | 服务器让手机上的消息消失：以对方的名义删除消息，或者编一条撤回；把用户的撤回扣下，让他以为对方那里也没有了；撤回之后把留着的密文再放一次 | A、C | 撤回只认对方登记的主公钥签过的设备加密发来的：通道里的 `Recall` 帧，或者设备间消息 `org.usir.dm.recall`。服务器上的删除事件不管以谁的名义都不算，手机上已经有的消息不动；还没有取走的，服务器本来就能扣下（T13）。只能撤回自己的消息，说的是别人的不理。用户撤回的每一条，不管经没经过服务器，都由手机这样告诉对方；撤回和消息一起编号、要回执，扣下的会再发，对方换了手机也再发。经过服务器的另外删掉服务器上的每一份。撤回过的消息不管从哪里再来，按密文里的编号认出来，不留。拉黑的人撤回什么，手机不理，取消拉黑以后他的手机马上再说一次。存档里“撤回了”和“旧备份里的，没有人担保”两个标记只由本机写，对方写在消息里的先去掉（`MessageRecord::remove_marks`），所以他也不能让以后的一条同编号的消息悄悄换掉这一条。撤回管不到的地方见 R17 | `delivery/tests.rs::a_recall_takes_the_place_of_the_message`、`the_peer_cannot_mark_a_message_in_this_archive`、`a_recall_counts_only_for_the_messages_of_its_sender`、`recalls_are_sent_again_like_messages`、`the_next_phone_of_the_peer_gets_a_recall_at_once`、`a_peer_that_tells_its_settings_gets_the_recalls_again`；`delivery/wire.rs::malformed_recalls_are_refused`；`tests/engine/recalls.rs::nobody_else_can_take_a_message_back`、`what_went_through_the_server_is_gone_there_and_on_both_phones`、`a_direct_message_is_taken_back_while_the_peer_is_away`、`every_copy_is_deleted_also_those_that_only_a_sync_tells_of`、`a_chat_deleted_right_after_a_recall_is_left_once_the_others_know`、`a_recall_of_a_blocked_account_counts_once_the_user_unblocks_it`；性质测试 `tests/delivery/`；随机测试 `tests/engine/random.rs::the_phones_agree_once_everything_works_again`：撤回了的消息哪里都不再有，没有撤回的不会不见 |
| T25 | 请求里写一个自己没有加入的社群，让用户以为是群友；或者编一个房间当社群 | D、A | 来源社群只是发起人说的，手机核对过才显示：房间编号证明得了它的建房事件（C2 `room_creation`），建房的账号在请求写的那台服务器上，类型是空间，双方现在都是成员。成员名单只问自己的服务器。有一条不成立，请求照常显示，但不提社群；服务器没有回答就先不显示，过一会儿再核对。界面上只写社群的名字和他在那里的昵称，昵称也取自成员名单，不用请求里的字；不说这个人可信。自己的服务器能编出成员名单，那样只会多显示一个社群的名字，对方是谁仍然看他的主公钥（T11） | `tests/engine/communities.rs::a_request_names_the_community_that_both_are_in`、`a_request_shows_the_name_that_its_sender_has_in_the_community`、`a_request_does_not_name_what_is_not_true`、`a_lookup_that_fails_is_done_again_and_one_that_is_refused_says_no`；随机测试 `tests/engine/random.rs` 每一步都查 |
| T26 | 冒充对方叫用户上线，或者不停地叫；把这种提醒发进几千人的频道，让所有人的手机一起响；从提醒看出对方在不在、关没关 | A、C、D | 提醒不加密，服务器和对方都编得出来，所以手机什么也不凭它做：不改状态，不回应，不去查谁；通知里只说谁在叫，名字用本机登记的，对方写的字一个也不显示（WP9）。响不响由用户决定：关掉以后账号里的推送规则就删掉，服务器不再为它叫醒手机，设成免打扰的私聊也不响。规则只在正好两个人的房间里算数，别人的服务器发进频道的不响。自己的服务器本来就能给手机发假的推送，多出来的只是响几声。叫人的一方只知道服务器收下没有，App 不说对方在不在线、关没关；对方自己的服务器知道他关了 | `tests/engine/nudges.rs::a_nudge_asks_the_peer_and_changes_nothing_else`、`a_blocked_account_nudges_in_vain`、`the_server_wakes_the_phone_for_nudges_while_the_user_wants_it`、`the_server_hears_of_the_setting_as_soon_as_it_can`；两台真实服务器各为谁叫醒手机 `tests/devserver/apps.rs::a_nudge_wakes_only_who_wants_it`；推送规则的写法 `conformance/push.rs::push_rules_hold_for_the_whole_account` |
| T27 | 让会话里显示没有发生过的事：对方同意了、退出了，用户确认过一个新身份，或者是用户自己的服务器结束了私聊 | A、C、F | 这几行只由手机自己写。收到的消息存下之前去掉这个标记（C2 `MessageRecord::remove_marks`），更换密钥之前的备份里带来的不显示。“同意了”和“退出了”跟着私聊的状态，和状态一样来自房间的成员：对方的服务器能让他真的进来或离开，编不出别的。“你的服务器不再和对方的服务器来往”只认自己的账号发出的、说自己离开的事件里写的原因，别的服务器替这个账号写不出来。自己的服务器可以在这里说谎，但是它本来就能让账号离开 | `usir-types` 的 `a_sender_cannot_set_the_marks_of_this_phone`、`a_line_between_the_messages_is_no_message`；`tests/engine/timeline.rs::nobody_else_writes_a_line`、`the_chat_says_when_the_own_server_ended_it`、`a_peer_cannot_blame_the_own_server` |
| T28 | 旧备份把私聊改回从前：登记退回对方早就换掉的主公钥，关掉用户后来打开的“绝不使用服务器”和“隐藏 IP”，放出拉黑的账号，带回正在退出的私聊。或者服务器抢在导入之前，让新手机先见到冒充者的身份，指望导入之后以手机上的为准 | A、F | 备份里的登记、设置和待发的消息只由私聊引擎并进来，规则在 [backup.md](../../contracts/formats/backup.md)“私聊怎样并进来”。两份登记里，用户确认过的、晚确认的算数，都没有确认过的取先见到的；算数的和对方现在的不同，先问用户，问过之前什么都不发。设置只能被备份打开，不能关掉。对方在导入之前告诉新手机的（撤回了哪一条、改了什么设置）那时落空了，导入以后手机向对方再问一次。哪一边拉黑的都算，正在退出的私聊不回来。新手机上除了旧备份什么都没有，服务器又和拿着对方旧密钥的人串通时，手机凭备份看不出登记是旧的，所以导入以后再读一遍服务器上的对方记录，里面写明用户后来确认过的算数。服务器连记录也扣下，就看不出来（R18） | `src/chat.rs` 的 `which_of_two_registrations_counts`、`a_chat_takes_in_what_a_backup_knows_more`；`tests/engine/backup.rs::an_identity_that_the_server_showed_before_the_import_has_to_be_confirmed`、`an_identity_that_the_user_confirmed_on_the_new_phone_counts`、`who_is_blocked_on_either_phone_stays_blocked`、`whom_to_hide_the_address_from_holds_for_all_chats_with_a_peer`、`a_chat_that_the_phone_is_leaving_does_not_come_back`、`what_the_peer_told_before_the_import_it_tells_again`；`tests/engine/restored.rs::an_old_backup_learns_from_the_record_what_the_user_confirmed_since`、`a_record_from_before_the_backup_gives_way_to_it`、`a_backup_answers_who_the_peer_is`；随机测试 `tests/engine/random.rs::nothing_goes_to_an_identity_that_the_user_did_not_confirm` |
| T29 | 只从服务器恢复的新手机上，服务器换掉对方：删掉、弄坏或者调换对方记录，往房间里多加账号，把别的房间说成私聊；或者趁用户还没有确认，让手机去查、去发，由此知道些什么 | A | 见下文“必须写明的三点”第二点。记录绑定房间、账号和用途，读不到的先问用户，问过之前不发、不查历史、不写记录。对方建的房间只认建房的账号，自己建的房间里多于一个别人时由用户选。只有新手机第一次同步带来的房间和读得出记录的房间才算私聊。还没有确认的对方，之后发来的请求、和他新发起的私聊，也都先问。确认过的写回记录，里面写明用户确认过，下次恢复不用再问 | `tests/engine/restored.rs::chats_go_on_by_their_records`、`an_identity_that_the_record_does_not_name_gets_nothing`、`without_its_record_a_chat_does_nothing_before_the_user_confirmed_the_peer`、`a_chat_without_its_record_asks_the_server_for_nothing_else`、`every_new_phone_asks_until_the_user_confirmed_the_peer`、`with_several_others_in_a_room_of_this_account_the_user_says_who_the_peer_is`、`in_a_room_of_another_account_only_that_one_can_be_the_peer`、`a_record_that_cannot_be_right_does_not_count`、`what_only_looks_like_a_chat_stays_out`、`a_phone_in_use_takes_in_no_room_without_a_record`、`a_chat_without_its_record_asks_although_another_one_knows_the_account`、`a_request_of_a_peer_that_nobody_confirmed_waits_for_that_too`；随机测试 `tests/engine/random.rs`：只从服务器恢复以后，有记录的私聊都在，对方和他的身份与恢复之前一样；计划：第二组对抗测试，在两台真的服务器上 |

## 必须写明的三点

开发计划要求这份威胁模型写明下面三点。

### 一、服务器伪造不了私聊请求，前提是对方的身份已经在本机记住或当面核对过

私聊请求是端到端加密的设备间消息，牵线、回执和传送设置也是。服务器要伪造它们，就得冒充对方的设备，也就是在新手机查询对方的设备时，换上自己的交叉签名身份和设备（T10）。

- 对方的身份已经在本机记住时，换上的身份和登记的主公钥对不上，房间密钥不发、牵线不应答，会话提示身份变化，用户确认之前什么都不发。
- 当面核对过时，SDK 还记着“曾经核对过”，变化是阻断性的提示。
- 双方第一次联系时，对方的身份密钥本身就是服务器转交的，App 没有别的来源，服务器可以从一开始就给出冒充者的身份。这是需求文档写明的第一个限制，这里的规则改变不了它（R1）。账号 ID 带身份的密钥身份用户，App 可以按身份声明核对（WP4），但账号 ID 不带身份的用户只能信任服务器。当面核对之后才不再依赖服务器。

### 二、只从服务器恢复时，对方记录怎样起作用，剩下哪些限制

只从服务器恢复时，新手机没有本机的登记，SDK 也不记得任何人原来的身份。对方记录（`org.usir.dm.peer`，WP4 的加密记录封装）补上这一块：

- 新手机的第一次同步带来账号所在的全部房间。带着私聊标记（`org.usir.dm`）的，或者账号数据里有对方记录的，就是这台手机上还没有的私聊。用了一阵的手机只凭读得出的对方记录才添一段自己没有的私聊（搬家途中旧手机上刚开始的那一段）：服务器说账号进了某个房间，证明不了什么。属于社群的房间、建房事件核对不了的房间都不算（T23）。
- 新手机先取回记录密钥（恢复密钥、恢复密码和身份备份都能取回），再读这些房间的对方记录。
- 校验通过的，按记录登记对方，并拿记录里的主公钥和服务器现在给出的比对：一致就照常使用；不一致就按身份变化处理，用户确认之前不发密钥。对方是密钥身份的，出示的更换链必须包含记录里的末端。记录里的对方不是自己，房间也得是自己或者他建的，否则算没有记录。
- 记录的认证范围包括房间编号和自己的账号，所以挪不到别的房间或别的账号下。
- 已有历史的私聊读不到记录时（没有这份记录；`unseal` 答 `Unreadable`、`NewerFormat`、`OtherRecordKey`；或者 `unseal` 报 `USIR_SECURITY_NO_RECORD_KEY`：账号的记录密钥没有了，或者更换密钥之后还没有新的），App 以前认识这个对方，服务器这时给出的不算第一次见到：服务器删掉或弄坏记录（或者删掉记录密钥那个秘密），再换上自己的主公钥，正是这个样子。这时按房间找对方，但用户在这台手机上确认之前什么都不发（项目方 2026-12-17 的决定：先确认对方再发）。“已有历史”看自己在不在房间里，不看房间里有没有消息：直连和经中继传的消息本来就不在服务器上，选了“绝不使用服务器”的私聊房间里一条也没有，服务器也可以把消息扣下。本机没有登记、自己已经加入（`join`）的私聊房间都算，对方还没有接受的也算：登记对方的时候就会写对方记录，所以已经加入却读不到，就是丢了、弄坏了或者被扣下了。这时：
  - 对方是谁，先看房间是谁建的，这由房间编号证明，服务器改不了（T23）。对方建的房间，对方只能是建房的那个账号：用户当初接受的就是它的请求。服务器往这样的房间里再加账号，也骗不到用户去选，只提示多出了一个账号。
  - 自己建的房间，当初邀请了谁只有服务器说得出，它藏得起原来的对方，也添得上别人，所以看成员：除自己以外只有一个账号的，对方就是它；多于一个的，由用户选定对方，选定之前不发送任何东西，也不登记谁。选定时先核对那个账号的身份，没有身份的选不了。
  - 这样找到的对方标明没有经过本机确认。用户确认之前，这段私聊不发房间密钥，不发也不应答牵线，不发请求和回执，也不回填历史。这就是 WP4 的 `IdentityCheck::action` 收到 `Registration::Lost` 时答 `Ask` 的情形：核对的结论是“没有异议”也先问，除非这把主公钥已经核对过（`verified`：当面核对过，或者 Matrix 的用户验证）；结论是警告的照旧拒绝，“没有绑定”的只有当面核对过才到得了这一步。
  - 每一段各自确认。同一个账号还有别的私聊、那边的记录读得到，也不拿来替这一段作证：这一段的对方是不是他，仍然只有服务器说过。没有确认完之前，和他新发起或接受一段私聊，同样先问用户。
  - 用户确认之前不写对方记录（WP4 的 `identity.md`“对方记录”）。确认之后按确认的结果登记、开始发送，写一份 `source` 是 `confirmed` 的记录：原来没有记录、是 `Unreadable` 或者 `source` 是 `membership` 的写；`OtherRecordKey` 的也写，因为这台手机刚拿到记录密钥，别的那把封的谁也读不了了（WP4 的 `sealed-record.md`“换了之后重新封装”）；`NewerFormat` 的始终不改写；账号还没有记录密钥时，等有了再写。所以确认之前再只从服务器恢复一次，要再确认一次；记录是更新的 App 写的，每次都要。
  - 读到 `source` 是 `membership` 的对方记录（按成员找到、没有经过确认的登记，现在的版本不写），和读不到一样处理：不交给 WP4 的 `remember_peer_record`，交给 `IdentityCheck::action` 的是 `Registration::Lost`，不是 `Registration::Key`。这样的记录打得开也不说明什么：里面的主公钥是服务器当时给出的，没有人确认过。WP4 的 `RecordedIdentity` 没有 `source`，交给 `remember_peer_record` 就成了接受的身份；当成 `Registration::Key` 交给 `action`，服务器一直给出同一把冒充的主公钥，`action` 就答 `Proceed`。
- 记录密钥还在取回时（`unseal` 报 `USIR_SECURITY_RECORD_KEY_PENDING`），等它取回再读记录，不算读不到。这之前这些私聊不显示，也什么都不做；它们的对方发来请求，或者用户找他们发起私聊，先问用户。
- 只有还没有接受的私聊请求（自己在房间里还是 `invite`）按第一次联系处理（上面第一点和 R1）：App 还没有登记过对方，也没有写过对方记录，用户接受的时候才登记。

剩下的限制（R2）：

1. 自己账号所在服务器的运营者可以扣下或弄坏对方记录，或者删掉记录密钥那个秘密。这段私聊就退回到按成员找对方，对方是谁、身份密钥是什么都只有服务器给出的；用户在这台手机上确认之前什么都不发，所以服务器换上的身份要等用户确认才用得上，界面在确认时说明对方没有经过本机确认，最好当面核对。他还可以把这个房间说成还没有接受的邀请，或者整个藏起来（WP4 威胁模型的 R11 是同一类）：用户看到的是熟人重新发来请求，或者这段私聊不见了，要自己再接受或者再发起一次，这时按第一次联系处理（R1）。
2. 他也可以拿出一条旧的记录。这只有在对方早先的身份密钥已经落到他手里时才有用。
3. 社群里其他成员的身份不在记录里。只从服务器恢复后要重新记，相当于重新首次见到；其中当面核对过的成员，身份被换掉时也只是显示成没有核对过，没有提示。
4. 只在原来那台手机上的，服务器给不回来：拉黑了谁（等做了服务器上的忽略名单才有），“绝不使用服务器”和“隐藏 IP”（它们从不写到服务器上，R07-11），等着回答的请求的附言和来源社群。所以恢复以后两个传送设置都是关的，要用户重新打开；手机登记了对方就告诉他新的设置，在这之前对方照旧的来。App 要在恢复以后提醒用户重新设置。
5. 用户在原来的手机上删掉了的私聊，自己账号所在的服务器能把它摆回来：房间、标记和旧的对方记录都在它手里。新手机上又会出现这段私聊，对方仍然是记录里的那个人。对方记录被它删掉的，也只会多出一个等用户确认的对方。

对方账号所在服务器的运营者碰不到这条记录。

### 三、对照源码核实对方记录依据的 SDK 行为

计划制定时对照 matrix-sdk 0.20.0 和 matrix-sdk-crypto 0.20.0 的源码核对过三点。这里在同一版本上再核对一遍，结论和“技术方案”页写的一致，没有要在 G1 之前提出的出入。

2026-12-22 在仓库现在锁定的 0.20.1（`core/Cargo.toml`）上又核对一遍，结论不变：表里引用的文件只有两个改过，`src/room/mod.rs` 加了一个 SDK 自己重新邀请时不带历史的方法，`src/store/mod.rs` 改了导入交叉签名私钥之后什么时候算核对过自己的身份，都不在表里引用的函数里。倒数第二行是这一次加的，最后一行是 2026-12-23 加的。0.20.1 修的六条安全公告（RUSTSEC-2026-0699 到 0704）里，和这份模型有关的是两条：0704，这台手机刚建的加密房间在服务器扣下加密设置时被当成不加密（T22）；0699，身份里多出来的、没有核对过的密钥被当成主公钥（T10），从 0.20.1 起，带一把以上公钥的交叉签名密钥一律不收。其余四条在 SDK 自己的核对流程和导入私钥里，私聊不用。

| 依据的行为 | 源码里的位置 | 结论 |
| --- | --- | --- |
| 别人身份的记忆只在本机：第一次见到的主公钥被记住（pinned），“曾经核对过”是本机的标记 | matrix-sdk-crypto `src/identities/user.rs` 的 `OtherUserIdentityData`：`pinned_master_key` 和 `previously_verified` 两个字段存在本机的加密存储里；`identity_needs_user_approval` 只在和记住的不同时为真；`has_verification_violation` 只在曾经核对过时为真 | 一致。新手机的加密存储是空的，第一次见到什么就记什么 |
| 服务器上的密钥备份只有房间密钥 | matrix-sdk-crypto `src/backups/mod.rs` 的 `BackupMachine::backup_keys` 只接收入站的群组会话（`InboundGroupSession`） | 一致。备份里没有别人的身份，也没有“曾经核对过” |
| 秘密存储可以存取自定义的秘密 | matrix-sdk `src/encryption/secret_storage/secret_store.rs` 的 `SecretStore::put_secret` 和 `get_secret` 接受任意 `SecretName` | 一致。WP3 的 `conformance.rs::app_secrets_in_secret_storage` 在真实服务器上存取过 |
| 房间的账号数据可以读写 | matrix-sdk `src/room/mod.rs` 的 `Room::account_data` 和 `Room::set_account_data_raw` | 一致。WP3 的 `conformance.rs::state_events_and_room_account_data` |
| 用旧设备验证新设备时，SDK 只代传它自己的几把密钥，不代传自定义的秘密 | matrix-sdk-crypto `src/store/mod.rs` 的 `Store::export_secret` 只给三把交叉签名私钥和密钥备份的解密密钥（`m.megolm_backup.v1`），别的名字记一条“Unknown secret was requested”后不给 | 一致。所以记录密钥要由旧设备另用 `org.usir.device.record_key` 交给新设备（WP4） |
| 已知的设备换不了签名密钥，只在它一直没有从服务器的回答里消失时成立 | matrix-sdk-crypto `src/identities/device.rs` 的 `DeviceData::update_device`：Ed25519 密钥变了是 `SigningKeyChanged`；`src/identities/manager.rs` 的 `update_or_create_device` 因此拒绝这次更新。同一个文件里，`/keys/query` 的回答缺了一台存着的设备（`deleted_devices_set`）就把它删掉 | 不能依赖。服务器先说这台设备没有了，下一次回答里同一个编号配别的密钥，就会当成新设备收下（审核线程 2026-12-22 用真的客户端试出来的）。所以发的时候核对的是马上要加密给的那一份设备密钥，不是设备编号（T10） |
| SDK 自己的收件策略挡不住换掉的身份 | matrix-sdk-crypto `src/session_manager/group_sessions/share_strategy.rs`：`CollectStrategy::IdentityBasedStrategy` 把房间密钥发给成员当前身份签过的设备，只有“曾经核对过、后来变了”的才报错（`VerifiedUserChangedIdentity`），只是和记住的不同的照发 | 一致。所以“只认登记的主公钥”要由 WP3 的密钥规则来做（ADR 0008），不能交给 SDK |
| SDK 默认不管加密消息的设备有没有签名，照样解密（T22 依赖这一条） | matrix-sdk `src/client/builder/mod.rs` 的 `decryption_settings` 默认是 `TrustRequirement::Untrusted`；matrix-sdk-crypto `src/machine/mod.rs` 的 `sender_data_to_verification_state` 只在结果里标出 `UnsignedDevice`；`src/olm/group_sessions/sender_data.rs` 的 `KnownSenderData` 给每个会话记着签过发送设备的主公钥 | 服务器可以往对方的账号里塞一台设备，用它加密一条消息，手机解得开，发送人写的是对方。所以收消息时也要核对设备是不是登记的主公钥签过的 |
| SDK 解密房间消息时不查重放：同一份密文放在另一个事件里再来，照样解开（T13 因此靠消息编号去重） | matrix-sdk-crypto `src/machine/mod.rs` 的 `decrypt_megolm_events`：`InboundGroupSession::decrypt` 一起给出的消息序号（`message_index`）被丢掉，哪里都不记 | 计划里没有这一条。送达协议按密文里的消息编号只保留一份，不依赖 SDK（`delivery/tests.rs::every_copy_is_confirmed_and_stored_once_per_path`） |

升级 SDK 时，这张表和 ADR 0008 的“影响”一节一起重新核对。

## 接受的剩余风险

- R1 首次联系时信任服务器转交的身份（见上文第一点）。当面核对或身份声明之后才不依赖服务器。
- R2 只从服务器恢复之后的五点限制（见上文第二点）。
- R3 双方的服务器知道两个账号在什么时候牵过线、发过请求和提醒，能从探测的往返推断对方是否在线；中继知道自己一侧用户什么时候在通信、流量多大。内容看不到（R07-19、R07-25、R07-36）。
- R4 直连时对方看得到本机各个接口的地址和公网地址。只在对方同意之后，接受时 App 提示这一点，并可以当场选择隐藏 IP（R07-27）。
- R5 中继看得到自己一侧用户的地址。开启“隐藏 IP”的用户的地址只有自己账号所在的服务器知道（R07-40）。
- R6 传送设置只能约束官方 App：对方用修改过的客户端时，仍然可以把收到的消息存到服务器上，或者转给别人（R07-11）。
- R7 第一条握手消息没有前向保密。能解开牵线消息的人就能拿到预共享密钥，但这已经是端到端加密本身被攻破的情形。
- R8 对方同意之后，可以让我的手机向最多 64 个地址（包括内网地址）发连通检查。它看不到回答的内容，只能知道连没连上。自己的服务器也能让手机去探测最多 10 个地址，它给的名字解析出来的也算在内：中继的地址是它写的，可以写成内网里的。探测是 20 个字节，没有回答就再发几次；写明经 TCP 的，手机先和那个地址建立连接再发。只有会回答 STUN 的设备才算通，它同样看不到回答的内容。
- R9 二维码里的一次性密钥在屏幕上：同时拍到二维码、又在同一网络里的人，可以和旧手机抢着连新手机。NKpsk0 让他冒充不了新手机；他能完成握手，但签不出旧手机的第一帧，所以他只能让这次迁移失败。服务器配合他时（替账号登记一台他的设备），常规账号的第一帧他签得出来，还要过用户输进新手机的六位数字，旧手机连不上，他没有数字（WP4 的 [迁移协议](../protocol/wp4-migration.md) 第 3、4、7 节）。
- R10 局域网里的人可以让面对面迁移的二维码作废，只能捣乱：新手机自己换一张继续等，连着三张这样，迁移才结束，由用户换一个网络再试。
- R11 服务器可以从流量的样子猜出传送设置：选了“绝不使用服务器”的私聊房间里没有消息事件，开启“隐藏 IP”的用户总在用自己的中继。用户允许经服务器的那一条，服务器看得到它的大小和时间，密文留到保留期结束，和平常经服务器的消息一样（R07-21）。
- R12 网络断开后，通道要约 16 秒才判定断开（验证 11）。这期间发出的消息靠送达协议的确认和补发兜底，不会丢。
- R13 私聊删掉以后，手机的加密存档和之后做的备份文件里仍留着对方的账号 ID 和主公钥，不留聊天内容。这是为了认出换了身份再来的同一个账号（T10）。能打开存档的人看得到用户和谁私聊过，这样的人本来也看得到还在的私聊。这一点要告诉用户：删除私聊的确认框（C1 `delete_chat` 的说明，WP8 的界面）和隐私说明（WP10 汇总的要点）各写一句。用户没有私聊过、但当面核对或确认过的账号也这样留着。
- R14 手机收到私聊请求，用户还没有看到或回答，对方的服务器就可能知道这台手机正开着。有三种途径，都只说明手机连着网，说明不了用户看没看见：
  - 显示请求之前要核对是谁发来的，手机向自己的服务器查对方的主公钥。对方在别的服务器、这台服务器上又没有人和它同在一个房间时，Synapse 每次都去问对方的服务器。每个请求查一次，次数的上限见 T12。查得到时用户看得到这个请求，可以拒绝或拉黑；换着账号发请求的服务器，每换一个账号都能多看几次。
  - 用户关掉“同社群成员可以直接发起私聊”以后，手机自动拒绝同社群成员的请求，发起人和他的服务器看得到是什么时候拒绝的。每天的上限见 T12。
  - Matrix 本来就有的：谁都可以把一台手机放在服务器上的一次性密钥领完，再看它什么时候补上新的。这和私聊引擎无关，不收请求也一样。
- R15 服务器可以扣下传送设置的改动：对方刚选了“绝不使用服务器”，我的手机还不知道，消息照旧以密文存到服务器，直到下一次连上通道（`Hello` 带着双方的设置）或者设置再发一次。对方的手机看得到这些消息是经服务器来的。
- R16 已经同意的对方看得出我的 App 什么时候开着：开着才应答他的邀请和 `watch`，才有通道。官方 App 不把这个状态给用户看，改过的客户端可以记下来。两部手机要直接连上，就得互相知道这一点；不想让他知道，只能拉黑他或者删掉私聊。
- R17 撤回以后，这条消息还可能留在几个地方（R08-09）：
  - 对方的手机上，直到它听到撤回为止：它可能离线，服务器也可能把撤回扣下。看过的、截了图的、用修改过的客户端存下的，收不回来。
  - 对方的手机上，一直留着：对方还没有听到撤回，用户就换了手机，而新手机上没有这条消息（没有备份，只从服务器恢复，或者备份做在这条消息之前）。撤回只记在旧手机上，没有人再去告诉对方。
  - 撤回之前做的备份里，不论是哪一方的。恢复了这样的备份，这条消息又会显示。
  - 服务器的数据库里。删除以后 Synapse 谁也不给，但是密文默认再留 7 天才抹掉（`redaction_retention_period`）。它没有密钥，读不出内容。
  - 手机不知道的一份。服务器收下了消息而回答丢了，App 又正好在同步带回这一份时退出；或者消息还在发送，用户撤回后马上删掉了私聊。这一份密文留到保留期结束，对方的手机听过撤回，不会显示它。
  - 反过来，撤回也带走证据：对方在被举报之前撤回，收到的人手机上没有了内容，服务器也核对不了那一份（结果是 `redacted`）。举报的核对在提交时当场做完，之后才撤回的不受影响。服务器 7 天内本来还取得到原文，但是那样运营者会看到发送的人已经删掉的内容，现在不做，要做先问项目方（[ADR 0003](../adr/0003-report-evidence-decryption.md)）。
- R18 从旧的备份导入以后，备份之后做的几件事会倒回去：取消的拉黑又生效；没有发出去过就撤回的消息不留痕迹，备份会把它带回来，和别的一样等用户决定；对方在备份之后撤回、旧手机已经回执过的消息，备份里还是原文，会重新出现，对方的手机不会再说一遍；这台手机上删掉的私聊又出现，但是已经结束，只能看。先登录、后导入的，在导入之前新手机不知道旧手机上拉黑了谁、是不是不接受同社群成员的请求，所以这样的请求会显示出来；导入以后，拉黑了的标明已拉黑，别的留给用户回答。对方在备份之后才打开“绝不使用服务器”的，他的手机要看到新手机才会说出来，在那之前新手机还照旧的来，和 R15 一样。

## 第一阶段之内补进来的部分

- 私聊引擎：请求和同意、登记和写对方记录、经服务器收发消息、传送设置的交换、在线探测、直连和经中继、撤回、从备份文件和旧手机导入、只从服务器恢复时按对方记录登记，都已经有了，测试写在上面的表里。
- 与 WP3 的第一组对抗测试：告警变成会话的状态在 `core/usir-dm/tests/devserver/apps.rs`。用备份文件恢复后登记和恢复前一致：`tests/engine/backup.rs::a_backup_file_brings_the_chats_back_as_they_were`。只从服务器恢复时按对方记录登记：`tests/engine/restored.rs`。G1 的部分在 `core/usir-dm/tests/devserver/main.rs`：邀请由这一方自己的客户端发出，和服务器以它的名义编出的事件相同。开发环境不给测试管理员账号，管理接口也只能再加一个账号进来，所以不用它。
- 第二组对抗测试（只从服务器恢复，G3 之前）的每一条在 `tests/engine/restored.rs` 里都有，对着假的服务器跑；在两台真的服务器上的，和 WP3、WP4 一起另做，其中一条：自己已经加入的私聊房间里一条消息都没有，又读不到对方记录，核对的结论是“没有异议”，发送之前仍然先问用户。文件、服务器上的忽略名单的威胁，随它们的实现补进来。

# 0008 密钥接收者的规则：包装 matrix-sdk 的两个存储来执行，不改 SDK

- 状态：提议
- 日期：2026-12-17
- 提出方：wp3
- 影响的工作包：wp4、wp5、wp6

## 背景

计划要求房间密钥只发给该收到的人，服务器不能把范围扩大：

- 社群的频道：只有社群的成员收到，也就是社群空间里的人。App 给用户看的成员列表取自空间（[ADR 0002](0002-community-space-is-the-source-of-truth.md)），服务器却可以用 Synapse 的管理接口把一个账号只加进频道，列表里看不到它（WP6 和审核线程 2026-12-22 提出）。
- 频道的创建者（社群所在服务器的服务账号 `@usir-service:<服务器>`）永远收不到房间密钥。服务账号从不上传加密密钥（`server/synapse-modules/usir_synapse/common/service.py`），但服务器可以替它造一台带密钥的设备，也可以说频道是别的账号建的。
- 私聊：只有 App 登记的对方收到，而且只在对方当前的主密钥（master cross-signing key）就是登记时的那把时才发。服务器可以把第三个账号加进房间（伪造邀请，或者用 Synapse 的管理接口直接加入），也可以替对方换一套身份。
- 没有登记对方的私聊房间不发任何密钥。
- 该加密的消息不能发成原文。matrix-sdk 发消息时只看服务器有没有给出房间的 `m.room.encryption`：同步里没有，单独问时服务器又答 404，它就把房间记成不加密，把原文交给服务器，也不报错。0.20.1 修了这台设备自己建的房间（RUSTSEC-2026-0704），受邀加入的和换了新手机的一方仍然这样（审核线程 2026-12-22 发现）。

matrix-sdk 0.20.0 没有现成的挂钩。在加密房间里发消息（`Room::send_raw`）时，SDK 先从状态存储读出房间的成员（`StateStore::get_user_ids`，已加入的，历史可见性不是 `joined` 时还有被邀请的），查询他们的设备，领取一次性密钥，再在 `GroupSessionManager::share_room_key` 里按收件策略挑出设备、为它们加密房间密钥，把带着待发请求的出站会话存进加密存储（`CryptoStore::save_changes`），然后才发出这些 to-device 消息。分发失败时 SDK 作废这个出站会话（`discard_room_key`），下一条消息用新的房间密钥。

我们用的收件策略 `CollectStrategy::IdentityBasedStrategy`（`KeyRecipients::CrossSignedDevices`）把密钥发给每个成员经交叉签名的全部设备。在这个策略下，把设备列入黑名单不起作用；成员换了身份，只要以前没有验证过，SDK 照样接受新身份（先用先信）。所以“只认登记的主密钥”只能由我们自己来做。

计划给的退路是给 matrix-sdk-base 打一个最小的补丁并提交上游，用的时候写记录。

## 决定

1. 接口（C2，`core/usir-types/src/matrix.rs`）：
   - 每个要发消息的房间有一条 `KeyRule`：`Community { space }`，`Direct { peer, master_key }`，或者 `Unencrypted`（本来就不加密的房间，也就是自由加入的社群的频道）。规则由拥有房间的模块用 `MatrixGateway::set_key_rule` 设定，`key_rule` 读回。规则只在内存里：每次启动后，WP5 按登记的私聊、WP6 按已加入社群的频道重新设一遍，设好之前这个房间一条消息也发不出去。
   - 自己的账号经交叉签名的设备总是收到。
   - `Community { space }` 的收件人，是既在频道里又在 `space` 里的账号，两边都是已加入的和被邀请的一样算，再去掉频道的创建者（建房事件的发送者和 `additional_creators`）。自己不在空间里时不能发，答 `USIR_MATRIX_OUTSIDE_COMMUNITY`；`invite_with_history` 邀请的人不在空间里，也答这个，不发邀请，也不交历史。所以邀请的次序是先空间、后频道。不属于社群的房间可以写它自己，收件人就是除创建者以外的全部成员。
   - 有人离开空间（自己退出、被移出、被拉黑）以后，这个社群每个频道的下一条消息用新的房间密钥，哪怕他还留在频道里。
   - 写的时候该收到、却没有手机收的账号，以后换了手机可以来要，条件在 [0041](0041-room-keys-that-a-phone-asks-for.md)。
   - 创建者要经过证明：房间版本 12 的房间 ID 就是建房事件的哈希，`MatrixGateway::room_creation` 用服务器给的发送者、时间和内容重算一遍，对得上才给出（`core/usir-types/src/room_creation.rs`）。对不上的，或者别的版本的房间，答 `USIR_MATRIX_ROOM_CREATION_UNPROVEN`，不能设成 `Community`；`room_creator` 对这样的房间答不知道。被邀请、敲门的时候，带来的建房事件没有时间，核对不了：`room_creation` 答不知道，`room_creator` 照对方说的给，只用来决定要不要让用户看见。
   - 加不加密由规则决定，服务器说了不算。`Community` 和 `Direct` 的房间，服务器没有给出 `m.room.encryption` 时答 `USIR_MATRIX_ROOM_NOT_ENCRYPTED`，只拒绝这一条，下一条再问服务器。`Unencrypted` 的房间其实加密了（社群刚从自由加入改成审核时会这样），答 `USIR_MATRIX_KEY_RULE_MISSING`，换成别的规则以后再发。
   - 没有规则的房间发消息，不管加不加密都答 `USIR_MATRIX_KEY_RULE_MISSING`；私聊的对方当前的主密钥不是登记的那把时答 `USIR_MATRIX_PEER_KEY_CHANGED`。
   - 故意不加密的消息只有一种：`MatrixGateway::nudge` 发的 `org.usir.dm.nudge`（叫对方上线）。内容固定是 `{"v":1}`，调用方给不了内容；它不用 SDK 的房间发，不经过上面这些判断，也不需要规则（WP5）。
   - 加密的房间里，服务器仍然读得到内容的消息不收，答 `InvalidInput`（`check_encryptable`）。这样的消息有两种：`m.reaction`（`NEVER_ENCRYPTED_TYPES`），matrix-sdk 在加密的房间里也总是把它发成原文；`m.relates_to` 里除了事件 ID 和关系的种类还有别的内容，Matrix 把整个 `m.relates_to` 放在密文外面。以后做表情回应要用我们自己的事件类型，表情放在 `m.relates_to` 外面，`rel_type` 不能是 `m.annotation`（Synapse 要求它带着表情）。
   - 房间换成另一条规则时，下一条消息用新的房间密钥。对方换了密钥之后，它的设备没有变，SDK 不会自己换；旧的房间密钥可能在对方旧的密钥备份里，旧的恢复密钥还解得开（WP5 指出）。换的过程里房间没有规则，什么也不发：不然新规则放行的消息可能还用着旧的房间密钥（审核线程指出）。
   - 设成 `Direct` 的房间不能再换成别的规则，答 `InvalidInput`：服务器把一段私聊列进社群时，社群的引擎不能把它的密钥放宽到整个社群，也不能让它发成原文。反过来可以：规则只在内存里，启动后可能是社群的引擎先设了规则，私聊的引擎要能设回来，而且只会让收件人变少（WP6 和审核线程商定）。
   - 以上被拒的情况都什么也不发出。
   - 同步时报告规则防住的情况，`SyncItem::KeyRuleAlert`：创建者有带加密密钥的设备（`CreatorDevice`，同时作废这个房间当前的房间密钥）；频道里有个账号已经 10 分钟不在空间里（`OutsideCommunity`，每个频道每 5 分钟和空间比一次，一次同步最多比 8 个，等得最久的先比；对账器把退出的人移出频道要几分钟）；私聊里有第三个账号被邀请或已加入（`ExtraMember`）；私聊的对方的主密钥变了（`PeerKeyChanged`）。每种情况每个客户端只报一次，重新设定房间的规则后再报；`MatrixGateway::repeat_alerts` 之后，还是那样的也再报一次。`usir-core` 在各模块重新开始时调用它：iPhone 上 App 退到后台再回来、导入备份文件以后，客户端还是原来那一个，听过告警的模块却已经结束了，该做的核对可能只做到一半。私聊里第三个账号的时间线事件不交给调用方。
   - `MatrixGateway::members` 读的是成员事件，不按规则收窄，App 能看到房间里真实的成员。`complete_members` 先向服务器补齐再给，就是挑收件人用的那一份。
2. 执行（`core/usir-matrix`）：建客户端时自己打开 SDK 的三个 SQLite 存储，用 `ClientBuilder::store_config` 传进去，其中两个包一层：
   - `KeyRuleStateStore` 包住状态存储，只改 `get_user_ids`：社群的频道只留空间里的人，去掉创建者；私聊只留自己和对方；没有规则的房间只留自己。SDK 挑收件人时就只看到这些账号。
   - `KeyRuleCryptoStore` 包住加密存储，只改 `save_changes`：存入每个没有作废的出站会话之前，核对它的待发请求里每一台要收到房间密钥的设备。房间没有规则、或者规则没有收件人（`Unencrypted`），整个会话都拒绝，只给自己的设备也不行；有规则时自己的设备放行，账号不在规则里就拒绝；社群的频道，账号要在空间里，每把房间密钥的每个账号查一次，查过以后才离开的，为这把密钥排好的那几条照发；私聊的对方，要求存储里它当前的身份的主密钥就是登记的那把，这台设备有这套身份的自签名密钥（self-signing key）的签名，而且它的公钥就是房间密钥加密给的那把（`ShareInfo::Shared`；同一个设备 ID 可能刚换了密钥，见 [ADR 0013](0013-senders-by-device-key.md)）。拒绝时这次存储失败，SDK 的分发在发出任何 to-device 消息之前就失败，SDK 随即作废这个出站会话，`send_message` 按记下的原因答上面两个错误码之一。
   - 发消息之前先按规则检查一遍：有没有规则，房间在 SDK 里算不算加密，私聊的对方当前的主密钥对不对（不对时再向服务器查一次，以免本地存储还没更新）。大多数情况在进 SDK 之前就给出明确的错误；该加密的房间不加密，只有这一道能挡住，因为 SDK 发原文时不碰上面两个存储。
   - 社群的频道，发之前先把空间和频道的成员名单都补齐（SDK 的 `Room::sync_members`，名单缺了才问服务器）。有人在频道里、不在空间里时，再向服务器问一次空间的名单，再决定不给他：两个邀请从别的服务器一前一后过来，他可能刚进空间。同一个人 10 分钟里只为他问一次。SDK 准备房间密钥的那一会儿有人离开了空间，加密存储那一道会拒绝，`send_message` 自己再来一次，第二次名单里已经没有他。
   - 每次同步之后看有没有人离开了某个社群的空间（同步里有离开或拉黑的成员事件，或者这个空间的时间线漏了一段），有就作废这个社群各频道当前的房间密钥（`Room::discard_room_key`）。启动以后规则还没设、同步已经看到有人离开的，设规则的时候补上。
   - 房间加不加密还不知道时，由我们自己问服务器，不用 SDK 的询问。答“加密”才写进 SDK，答 404 不写；`Unencrypted` 的房间在发之前写成不加密。该加密的房间已经记成不加密时（例如先按 `Unencrypted` 发过）也再问一次，不然它会一直发不出去。写的时候拿着 SDK 的存储锁：“加密”盖在“不知道”和“不加密”上面，“不加密”只写在“不知道”上面，所以加密的房间不会改回去。
3. 不改 SDK，不用补丁。两个包装都只用 SDK 公开的 `StateStore`、`CryptoStore` 接口和 `StoreConfig`，其余方法原样转给里面的存储。

## 理由

- 存储是 SDK 公开的扩展点，不需要分叉，也不需要等上游。升级 SDK 时要做的是把新增的接口方法转过去，加上下面“影响”里的核对。
- 只收窄成员列表不够：从我们检查到 SDK 挑设备之间，服务器可以送来新的设备或者新的身份（同步、设备查询和发送是并发的），收窄的代码一旦有漏洞，也是悄悄地泄露。加密存储的这一道发生在 SDK 挑完设备之后，核对的正是马上要发出去的那些，所以没有这个空隙。
- 没有规则就一律不发，而不是“没有规则时照服务器说的来”：规则只在内存里，启动以后、规则设好之前的重发正好落在没有规则的时候，服务器再藏起加密设置，原文就出去了（WP6 指出）。所以“这个房间本来就不加密”也要由模块说出来，不能由服务器说了算。
- 检查加不加密和 SDK 自己的判断之间没有空隙：房间在这台设备上记成加密以后，不会再改回不加密。会改这个记录的只有四处，都拿着同一把存储锁：建房（只写加密）、同步里的状态事件（只有带算法的才写，撤回不影响）、我们自己的询问（不会把加密改成别的）、`enable_encryption`（改成不知道，我们不用）。
- 不用 SDK 的询问（`Room::request_encryption_state`），是因为它问之前看一眼是不是不知道，答案回来就直接写。服务器可以压着第一条消息的询问不答，先在同步里给出加密，等第二条消息过了检查、正在查对方的身份时才答 404，SDK 就把房间改回不加密，第二条发成原文（审核线程用真的客户端重现过）。按房间加一把锁也挡得住，但是那样 404 仍然会留下来：服务器答错一次，这个房间就再也发不出消息，除非同步里再给一次 `m.room.encryption`，而同步只给一次。
- 只靠加密存储这一道也守得住密钥，但私聊房间里一旦有第三个账号，每条消息都会失败；收窄成员列表让 SDK 从一开始就不挑它们，消息照常发给该收的人。
- 社群的收件人看空间，不看频道：空间的成员名单是社群成员的唯一依据，也是用户看得到的那一份。服务器仍然能把一个账号加进空间，这时每个成员都看得到它，需求 R09-20 写明了这个限制。
- 被邀请进空间、还没有接受的也算在内：审核人先邀请进空间，紧接着邀请进频道，这时申请人还没有接受；频道的历史从邀请时起就看得到，密钥要跟上。
- 有人离开空间就换房间密钥，不等他离开频道：SDK 只认频道的成员事件，对账器移出频道要晚几分钟，服务器不移出的话 SDK 永远不换。光不把新密钥发给他还不够，当前那把他可能已经从带历史的邀请里得到了（别的成员交出的密钥包里有大家当时在用的会话），这件事发消息的那台设备并不知道，它的名单里没有他。
- 考虑过而没有选的做法：
  - 把空间的成员缓存在内存里：发一条消息要读几次名单，但是都不慢（下面“影响”里有实测），缓存却多出一份会过期的名单，正好是不能错的地方。
  - 等空间和频道的名单对上了才发：别的服务器的消息晚到，或者服务器故意留一个账号在频道里，频道就没法用了。
  - 把不该收的设备列入黑名单：在 `IdentityBasedStrategy` 下不起作用。
  - 改用 `AllDevices` 策略加黑名单：会把密钥发给没有交叉签名的设备。
  - 只在发送前检查：挡不住上面说的并发。
  - 给 matrix-sdk-crypto 打补丁，加一个挑收件人的回调：能用，但每次升级都要带着补丁，直到上游接受。包装变得难以维护时再走这条路。
- 验证：“该加密的不发原文”用 `rooms_that_must_be_encrypted_never_send_in_the_clear`、`unencrypted_rooms_send_nothing_once_encrypted`、`messages_need_a_key_rule`、`messages_the_server_could_read_are_refused` 测，假实现和真服务器都跑；`core/usir-matrix/tests/requests.rs` 里的小服务器藏起加密设置、故意晚答、先答错一次，确认没有一条发成原文。真服务器上的两个对抗测试（`community_creators_never_get_room_keys`、`direct_chats_keep_third_accounts_out`）直接检查创建者和第三个账号没有收到发送方的任何 to-device 消息。故意改坏代码复核过测试是否灵敏：两道都去掉，两个对抗测试都失败（创建者和第三个账号收到了房间密钥）；只去掉成员列表的收窄，发送因加密存储的拒绝而失败，没有密钥发出；去掉设备签名的核对，“服务器替对方换身份”的单元测试失败。
- 社群的收件人和建房信息的验证：两边都跑的 8 个用例在 `core/usir-testkit/src/matrix/conformance/community.rs`，其中 `false_creations_are_found_out` 在真服务器这边让一个网关把同步里的建房事件改成别的账号。故意改坏真实客户端复核过，见下表。

  | 去掉或改掉 | 失败的用例 |
  | --- | --- |
  | 有人离开空间后，各频道换房间密钥 | `leaving_the_space_ends_the_room_keys` |
  | 不给之前再问一次服务器 | `only_members_of_the_space_get_room_keys` |
  | 交历史之前看他在不在空间里 | `history_goes_only_to_members_of_the_space` |
  | `room_creator` 照服务器说的给 | `the_ids_of_rooms_prove_their_creation`、`false_creations_are_found_out` |
  | 等 10 分钟再报告频道里多出来的人 | `accounts_outside_the_community_are_reported` |

## 影响

- WP5：登录或恢复会话之后，给每个登记过的私聊设 `KeyRule::Direct`，再发消息；用户接受对方的新密钥后，用新的主密钥重新设规则。要处理 `USIR_MATRIX_PEER_KEY_CHANGED` 和 `PeerKeyChanged`（提示用户对方的身份变了），`USIR_MATRIX_ROOM_NOT_ENCRYPTED`（服务器不承认这段私聊加密，告诉用户，不要一直重试），以及 `ExtraMember`（提示私聊里多了人）。第三个账号的消息不会交给 WP5。收到的不加密的消息事件会交给调用方，标着 `EventEncryption::Plain`：服务器自己就能写一条，私聊里不能当成对方说的话。
- WP6：启动后和加入社群时，给加密的社群的每个频道房间设 `KeyRule::Community`，写上社群的空间，给自由加入的设 `KeyRule::Unencrypted`。启动时在第一次同步之前设，同步里看到有人离开空间才来得及换密钥。刚进一个频道，要等下一次同步带来建房事件才设得了（`NotFound`），频道的下一个事件来时再设。收到 `OutsideCommunity` 要让用户看得到：频道里有一个不是成员的账号，它看不到加密的内容。是不是加密的社群要记得住：需求 R09-11 规定加密过的社群不能改回自由加入，所以见过一次“审核”或“邀请”就一直当作加密的，服务器以后说成自由加入也不信。收到 `CreatorDevice` 要提示用户：服务器替服务账号造了设备。
- WP4：自己的设备仍然要经交叉签名才收到密钥，设备验证不受影响。对方身份变化的界面和 `PeerKeyChanged` 一起做。
- 风险和代价：
  - 升级 SDK 时逐项核对：`StateStore` 和 `CryptoStore` 的方法清单（新方法带默认实现时，包装不转过去就会用默认实现，悄悄地绕开里面的存储）；挑收件人是否仍然只读 `get_user_ids`；出站会话是否仍然在发出 to-device 消息之前带着待发请求存入；`PickledOutboundGroupSession::requests` 和 `ShareInfo` 是否仍然给出收件的设备和加密给的公钥；房间密钥是否仍然只经 `save_changes` 和 `save_inbound_group_sessions` 存进来（`core/usir-matrix/src/key_rooms.rs` 靠它记下有哪些房间，导出时照着读）。两个对抗测试在真服务器上跑，任何一道被绕开都会失败。0.20.1（2026-12-22 升级）和 0.21.0（2026-12-23 升级）都对照源码核对过，这些都没变，下面两项也是。
  - 升级 SDK 时还要核对加不加密的判断：
    - 房间加密时，`prepare_message_like_event` 仍然只有 `m.reaction` 不加密，密文外面仍然只抄 `m.relates_to`（`OutboundGroupSession::encrypt`）。
    - 改加密记录的仍然只有上面“理由”里的那几处（找 `RoomInfo::set_encryption_event` 和 `mark_encryption_state_*`）。
    - 会自己问服务器的 SDK 方法（找 `latest_encryption_state` 的调用处）都列在 `core/clippy.toml` 里，我们的代码一用就过不了 clippy：`latest_encryption_state`、`request_encryption_state`、`enable_encryption`、`send_attachment`，还有 `notification_mode`（没有设过通知方式时它也会问，做通知的人容易用到）。
  - 房间 ID 只说明这个房间就是这份建房事件，不说明发送者真的签过：服务器仍然编得出一个从来没有建过的房间，说是任何账号建的。所以规则里写哪个空间，由社群的模块凭自己知道的来定（邀请链接里的空间 ID、频道和空间的建房事件里一样的 `org.usir.origin`），网关不替它判断。
  - 社群的房间都要是版本 12。Synapse 1.167 建房默认用它；以后的默认版本变了，`room_creation` 要先认得新的版本，不然新建的社群发不出消息。
  - 每条消息要多读几次成员名单。5000 人的空间和频道，读一次名单约 11 毫秒，对两份名单不到 1 毫秒，一条消息多读 5 次左右（开发机，发布构建，加密的 SQLite 状态存储），手机上还没有量。真的问服务器只在名单缺了的时候。
  - 升级 SDK 时还要核对社群这部分用到的：`Room::discard_room_key` 仍然先在内存里作废再写存储（写失败时下一条消息照样换密钥，所以我们不管它的错误）；`Room::sync_members` 仍然只在名单缺了时问服务器，邀请之后、时间线漏了一段之后仍然算缺；已加入的房间，状态存储里的建房事件仍然是同步给的完整的那份（`RawAnySyncOrStrippedState::Sync`），邀请带来的是另一种。
  - 升级 SDK 时还要核对成员名单（`core/usir-matrix/src/lists.rs`，[ADR 0028](0028-sync-loop.md) 第 15 条），因为密钥照它给：
    - 同步要存的东西（`StateChanges`）仍然带着 `sync_token`，整份名单的那一次仍然不带：靠这个分得出哪一次是同步说的；
    - 两种仍然拿着同一把存储锁（`state_store_lock`），一次存完才有下一次；
    - 名单没有存成时，SDK 仍然不当它问到了（`Room::are_members_synced`）；账号自己离开、加入一个房间以后，仍然当名单不全；
    - 账号刚加入的房间，同步带来它以后 `Room::is_state_fully_synced` 才为真；
    - 同步带来一个对设备来说是新的房间时，要存的东西里仍然有它的建房事件（`m.room.create`），别的同步里没有：靠这个看出服务器丢过又找回来的房间；
    - 只有被邀请和敲门时，SDK 才丢掉一个房间以前的状态。
  - `CreatorDevice` 依赖 SDK 跟踪创建者的设备：创建者作为成员出现在同步里时，SDK 会查询它的设备。
  - 规则不落盘。设规则之前发消息会失败（`USIR_MATRIX_KEY_RULE_MISSING`），不会把密钥发错人。

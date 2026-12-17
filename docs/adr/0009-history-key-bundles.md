# 0009 历史密钥包只放保留期内用过的会话：在加密存储里筛选，不改 SDK

- 状态：提议
- 日期：2026-12-17
- 提出方：wp3
- 影响的工作包：wp6

## 背景

社群的新成员要能读到加入之前、保留期内的频道消息（R06-13）。WP6 的验证 05（`docs/verification/05-encrypted-history-sharing.md`）确认 matrix-sdk 0.20.0 的 MSC4268 可以做到：邀请时邀请人的设备把这个房间的 Megolm 会话打成一个密钥包，加密后作为文件传到服务器，再用 to-device 消息把文件的地址和密钥发给被邀请人经交叉签名的设备；被邀请人在同步到邀请之后加入时取下这个包，晚到的包在加入后一天之内也收。

问题是包的大小（#214）。SDK 建包（`build_room_key_bundle`）时把加密存储里这个房间的全部会话都放进去（`CryptoStore::get_inbound_group_sessions_by_room_id`），不管它们用在多久以前的消息上。每个会话约 529 字节，SDK 每台发言的设备每 100 条消息或每 7 天换一个会话，成员离开后也换。验证 05 算出：繁忙的频道一年后约 1 万个会话、5.5 MB，一次批准（30 个频道）约 155 MB；包按“系统”类别的文件计数，每个账号每天 1 GB，一位管理员一天只够批准约 6 人，约 3.6 年后单个频道的包超过 20 MB、邀请发不出去（上传答 413 `M_TOO_LARGE`）。保留期之外的消息服务器早已删掉，交出它们的密钥没有用处。

另外，SDK 只有一个客户端级别的开关（`ClientBuilder::with_enable_share_history_on_invite`）：打开后它的每次邀请（`Room::invite_user_by_id`）都建包，关掉则都不建。SDK 没有让调用方挑选会话的挂钩，`InboundGroupSession` 也不带时间。

## 决定

1. 接口（C2，`core/usir-types/src/matrix.rs`）：
   - `MatrixGateway::invite` 不交出任何历史；新增 `invite_with_history(room, user, since)`，交出这台设备见过在 `since` 或之后发出的消息里用过的会话。`since` 由调用方给，WP6 用“现在减去频道的保留期”。
   - 只在规则是 `KeyRule::Community` 的房间里，而且永远不给房间的创建者：没有规则答 `USIR_MATRIX_KEY_RULE_MISSING`，私聊和创建者答 `InvalidInput`（ADR 0008 的规则同样管住历史）。
   - 包上传失败时（例如 413 `M_TOO_LARGE`）错误保留服务器的码，邀请没有发出；历史可见性是 `joined` 或 `invited`、或者邀请人还没有交叉签名时不建包，照常邀请。
   - 同一个 PR 还加了 `MatrixGateway::event`（按 ID 取一个事件，能解密就解密）和 `CryptoGateway::export_room_keys`（举报用的会话导出，ADR 0003），不属于本记录；按 ID 取到的加密事件也算“见过被用到”。
2. 执行（`core/usir-matrix`）：
   - 客户端打开 SDK 的开关，但 `invite` 不经 SDK 的 `invite_user_by_id`，自己发邀请请求，再像 SDK 那样标记成员列表要重新读（`mark_members_missing`），所以普通邀请不建包。
   - `invite_with_history` 先按规则检查，再在 `history` 模块登记这个房间的截止时间，然后调用 SDK 的 `invite_user_by_id`；无论成功、失败还是被取消，截止时间都随之撤掉。一个客户端同时只做一个带历史的邀请。
   - ADR 0008 的加密存储包装 `KeyRuleCryptoStore` 回答 `get_inbound_group_sessions_by_room_id` 时只给出见过在截止时间或之后用过的会话；没有登记截止时间（带历史的邀请之外）时一个也不给。matrix-sdk 0.20.0 里只有建包调用这个方法。
   - “最近一次用到的时间”按会话存在加密存储的自定义值里（键 `org.usir.session_seen|<房间>|<会话 ID>`，8 字节的毫秒数），只往后改：
     - 同步到的和按 ID 取到的加密消息，记消息的 `origin_server_ts`；
     - 自己发的消息，记加密的时间（SDK 每加密一条消息就把出站会话存一次，包装在这时记下），这样发完马上邀请也包括刚发的消息；
     - 从密钥包导入的会话（只有它们带 `forwarder_data`），记导入的时间（WP6 的建议），后加入的管理员可以接着把历史交给更晚的人。
     - 后两种按 `MatrixConfig::clock`，App 传系统时钟；没有时钟时不记，这些会话就不进以后的包。
   - 从备份恢复的会话不记时间，在这台设备再见到它被用到之前不进包：SDK 建包之前先把这个房间的整个备份下载下来，不排除的话备份会把所有旧会话带回来。
3. 筛选以会话为单位。一个会话最多用 7 天或 100 条消息，所以 `since` 之前至多一个星期的部分消息也能读到。
4. 不改 SDK，不打补丁。用的是 ADR 0008 已经包着的加密存储和 SDK 公开的自定义值接口。

## 理由

- 建包时筛选，不删会话：本机的存档和举报导出还要用这些会话解密旧消息。
- 按“见过被用到”的时间，而不是会话的建立时间：`InboundGroupSession` 没有时间；一个会话可能很早建立、一直用到最近。消息的时间用服务器给的 `origin_server_ts`，和 `since` 在同一个时钟上。
- 默认一个也不给：SDK 以后在别处也调用这个方法时，不会悄悄地把会话交出去；升级时核对。
- 考虑过而没有选的做法：
  - 自己导出、筛选、建包、加密上传、发 to-device 消息：要重写 MSC4268 的发送端，和 SDK 的接收端对不上的风险大，还要自己维护格式。
  - 保留期过后删掉旧会话（验证 05 提的另一种办法）：本机就再也解不开存档里的旧消息。
  - 给 matrix-sdk-crypto 打补丁，加一个挑选会话的回调：能用，但每次升级都要带着补丁，理由同 ADR 0008。
  - 普通邀请也建包、靠调用方事后清理：包一旦发出就收不回来。
- 验证：Matrix 一致性测试在假实现和本地 Synapse 上都跑：`invites_hand_over_history_only_when_asked`（带历史的邀请交出、普通邀请不交出、不给创建者）、`history_invites_leave_out_older_messages`（截止时间之前最后一次用到的会话不交出）、`members_who_joined_with_history_pass_it_on`（导入的会话能接着交出）、`history_invites_hand_over_messages_just_sent`（发完马上邀请）、`history_invites_need_a_community_rule`。故意改坏代码复核过测试是否灵敏：去掉截止时间的筛选，`history_invites_leave_out_older_messages` 失败；导入的会话不记时间，`members_who_joined_with_history_pass_it_on` 失败；自己发的消息不记时间，`history_invites_hand_over_messages_just_sent` 失败。

## 影响

- WP6：
  - 社群的邀请（审核通过、管理员邀请）用 `invite_with_history(room, user, 现在减保留期)`，每个频道一次；群公告和群文件始终可见（R06-13），`since` 可以用 0。
  - 上传失败（`M_TOO_LARGE` 等）时邀请没有发出，按验证 05 的兜底处理。
  - 被邀请人的设备要在同步看到邀请之后再加入，否则它在加入时不收包。
  - 包的大小随保留期内的会话数变化。SDK 在邀请人邀请之后（以及加入之后）的下一条消息换一个新会话（重新读成员列表时，MSC4268 带来的预防措施），批准越多的频道会话越多。
  - 合并后请重测验证 05 的“繁忙”“一年”和后加入的管理员这几种情形。
- WP5：私聊不交出历史，不用改。
- WP3 自己：`usir-core` 组装时给 `MatrixConfig` 传系统时钟。
- 已知的缺口：
  - 同步的时间线有缺口（`limited`）而没有往回翻页时，缺口里的消息用到的会话没有记下；存档的翻页做好以后，翻页取到的消息也记。
  - 从备份恢复的设备，恢复的会话要等再见到它们被用到才进包。
  - 本机时钟不准时，自己发的消息和导入的会话的时间跟着偏；之后同步到的消息用服务器的时间更新（只往后改）。
- 升级 SDK 时逐项核对：`get_inbound_group_sessions_by_room_id` 是否仍然只被建包使用，建包是否仍然经它取会话；从包导入的会话是否仍然带 `forwarder_data`，备份导入的是否不带；出站会话是否仍然在每次加密之后存入；`invite_user_by_id` 是否仍然先建包、上传失败时不发邀请；成员列表重新读取时是否仍然换会话（一致性测试 `room_key_exports_need_the_earliest_index` 会发现变化）。上面的一致性测试在真服务器上跑，任何一项变了都会失败。

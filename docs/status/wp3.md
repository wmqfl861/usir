# WP3 客户端核心底座

- 阶段：第一阶段（到 G1）
- 更新时间：2026-12-17

## 做到哪一步

第三批：资料字段（WP4 发布和核对身份声明要用，字段是 `org.usir.identity`）。

- 接口（C2）：`profile_field(user, field)` 读任何账号的资料字段，每次问服务器，别的服务器的账号由服务器经联邦去问；没有这个字段和没有这个账号都是 `None`（Synapse 对两者都答 404 `M_NOT_FOUND`）。`set_profile_field(field, value)` 写自己账号的字段，`None` 删除，删除没有的字段也算成功。`displayname` 和 `avatar_url` 不经它写（服务器会连带改写每个房间的成员事件，以后另有方法）。
- 服务器的限制照原样交回（`InvalidInput`，保留服务器的码）：值不能是 `null`（`M_INVALID_PARAM`），字段名最长 255 字节（`M_KEY_TOO_LARGE`，读和删也一样），整份资料的 JSON 最多 64 KiB（`M_PROFILE_TOO_LARGE`）。这些都在本地 Synapse 1.167 上实测过。
- 假实现按账号存一份资料，限制相同。
- 测试：一致性测试新增 `profile_fields_are_public`、`profile_fields_have_limits`；`usir-matrix/tests/devserver.rs` 的 `profile_fields_across_servers` 由 hs1 的账号写、hs2 的账号经联邦读到。`usir_testkit::devlogin::DevServer::second_from_env()` 给以后的联邦测试用（默认 `http://127.0.0.1:8009`，可用 `USIR_DEV_SECOND_HOMESERVER` 改）。

第二批：房间和成员的操作（WP6 的社群要用）。

- 接口（C2）：`join_via`（按 `public`、`restricted`、`knock_restricted` 的加入规则加入，带 `via` 服务器；受限规则拒绝时是单独的码 `USIR_MATRIX_RESTRICTED_JOIN_DENIED`，被拉黑这类拒绝仍是服务器的码）、`knock`（带理由，比如入群问题的答案）、`kick`、`ban`、`unban`（都带理由）、`room_state`（一次向服务器取房间的全部当前状态事件，带发送者和事件 ID）。
- 请求不再在 SDK 里重试：SDK 默认对 429 和 5xx 在真实时间上最多重试 15 分钟，现在失败立刻交回，429 带 `retry_after_ms`，调用方按 `Clock` 重试，界面也能显示“还在发”。
- 假实现模拟加入规则和权限等级（没有 `m.room.power_levels` 时创建者 100、其他人 0，踢人和拉黑要 50），邀请被拉黑的账号答 `M_BAD_STATE`，和 Synapse 一致。
- 测试：一致性测试新增 4 个，假实现和本地 Synapse 都跑：`restricted_rooms_let_in_members_of_the_named_rooms`、`knocking_asks_to_join`、`kicks_and_bans`、`room_state_lists_every_state_event`。`usir-matrix/tests/requests.rs` 用测试里的小服务器确认 429 和 502 都只发一次请求、受限规则的 403 换成自己的码而不带服务器的原文。

第一批：密钥接收者的规则。

- 接口（C2，`core/usir-types/src/matrix.rs`）：每个加密房间一条 `KeyRule`，社群的房间是 `Community`（房间的创建者，也就是服务账号，永远收不到房间密钥），私聊是 `Direct { peer, master_key }`（只有登记的对方，而且只在它当前的主密钥是登记的那把时）。没有规则的房间不发任何房间密钥。新增 `set_key_rule`、`key_rule`、`members`（不收窄的成员列表），同步里的 `KeyRuleAlert`（创建者有带密钥的设备、私聊里多出的账号、对方的主密钥变了），错误码 `USIR_MATRIX_KEY_RULE_MISSING` 和 `USIR_MATRIX_PEER_KEY_CHANGED`。私聊里第三个账号的事件不交给调用方。
- 真实实现（`core/usir-matrix`）：包装 matrix-sdk 的状态存储和加密存储，前者让 SDK 挑收件人时只看到规则里的账号，后者在房间密钥发出之前核对每一台收件设备，不对就整个拒绝，什么也不发。不改 SDK。做法、理由和升级 SDK 时要核对的地方见 [ADR 0008](../adr/0008-key-recipient-rules.md)。
- 假实现（`usir_testkit::matrix::FakeMatrix`）按同样的规则发密钥、报告和过滤。
- 测试：Matrix 一致性测试新增 4 个，假实现和本地 Synapse 上的真实实现都跑：`messages_need_a_key_rule`、`community_creators_never_get_room_keys`、`direct_chats_keep_third_accounts_out`、`direct_chats_need_the_registered_master_key`。真服务器上的两个对抗测试直接检查创建者和第三个账号没有收到发送方的任何 to-device 消息。`usir-matrix` 的单元测试覆盖加密存储那一道的每种拒绝，其中“服务器替对方换身份”一项用真实的 `OlmMachine` 造出两套交叉签名身份。故意改坏代码复核过这些测试会失败，见 ADR 0008。

## 下一步

1. C2 的其余部分：带历史的邀请（只限社群、永不给创建者）和按事件导出会话密钥（WP4、WP6 的举报证据，`export_room_keys`）；按 ID 取事件，发送去重的事务 ID，登出，显示名和头像，忽略名单，推送，媒体；`CryptoGateway` 的验证状态、恢复密钥、自定义的加密密钥（`org.usir.record_key`）、身份变化（WP4 写 `IdentityProvider` 时一起定签名）。
2. 本地存档：SQLCipher 的表结构、迁移器、Linux 的 SecretStore；然后是验证报告 08（一百万条消息的冷启动、打开会话和翻页）。
3. `ServerApi`，第三方登录的随机数对照 C7 的测试向量；处理 WP3 的接口约定变更 issue（#13、#22、#31、#35、#46、#56、#66、#125、#142、#146、#159）。
4. `DiagnosticsApi` 和 `usir-core` 的组装；0B 第二步（#139）合并之后做 C1 的对象、Mock 和 Dart 绑定。

## 已经达到的验收标准

- 第 5 条（密钥接收者的对抗测试）：社群的创建者收不到房间密钥，它有带密钥的设备时报告；私聊里的第三个账号从双方都收不到房间密钥，它的消息也不交给双方；没有规则的房间不发任何密钥；对方的主密钥和登记的不一致时不发，接受新密钥之后才发。证据：`usir_testkit::matrix::conformance` 里的上述 4 个测试，在 CI 的 `test`（假实现）和 `devserver`（本地 Synapse）两项里运行；`usir-matrix/src/key_rules.rs` 的单元测试，包括 `peers_get_room_keys_only_on_devices_of_the_registered_key`。

## 没有解决的问题

- 社群规则里的创建者以账号自己的服务器报告的 `m.room.create` 为准。客户端和服务器之间的接口不给事件的哈希，客户端没法按房间版本 12 的规则用房间 ID 核对它（ADR 0008 的“影响”）。
- RUSTSEC-2026-0502（#6）：0B 定在 2027-01-31 复查。
- Android 上的 rustls-platform-verifier（#74），和 WP9 一起做。

## 正在等什么

- C1 的对象和 `usir-ffi` 的入口部分：等 0B 第二步（#139）把 `core/usir-ffi/` 和 `core/rust-toolchain.toml` 交给 WP3。
- 私聊规则的使用：WP5 每次启动后给登记的私聊设 `KeyRule::Direct`，这不挡 WP3 的其余工作。

## 需要的真实凭据

无

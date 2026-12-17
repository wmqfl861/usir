# WP5 私聊引擎与直连

- 阶段：第一阶段（到 G1）
- 更新时间：2026-12-17

## 做到哪一步

第一阶段先交付 `Transport` 和 `Signaling` 的接口和假实现，供 WP3（在 `usir-core` 里组装）、WP4（面对面迁移用同一条通道）和本工作包后面的工作使用：

- C2 的 `Signaling`（`core/usir-types/src/signaling.rs`）：C4 第三组六种牵线消息的读写和校验，每条消息带发出时间和有效期，收到时按本机时钟判断是否还新鲜（双方时钟的容差 30 秒，可以配置）。格式不对和过期的消息一律丢弃。`contracts/events/p2p/` 里的样例都能读进来并原样写回。
- C2 的 `Transport` 补上了通道的建立（`core/usir-types/src/transport.rs`）：`Connector` 发出或应答连接邀请，`ConnectAttempt` 给出对方是否应答（也就是在线探测）、通道、取消和各段耗时（牵线往返、收集候选、连通和握手），另有控制通道的帧长上限和建立失败时的错误码。
- 假实现（`core/usir-testkit/`）：`signaling::FakeSignalingNetwork` 是内存里的设备间消息，可以加延迟、丢消息、让设备离线积压、把某台设备的时钟调快调慢；`transport::FakeP2p` 真的走一遍牵线，按测试设定的路由给出直连、中继或不通，在测试时钟上按设定的耗时连上，交出可以注入故障的回环通道。
- 真实的 `usir_p2p::MatrixSignaling`（`core/usir-p2p/src/signaling.rs`）：经 `MatrixGateway` 收发加密的设备间消息。在假的 Matrix 上测过，包括两边的假连接器经它建立通道。
- 面对面迁移的入口（给 WP4）：`LocalConnector` 和 `LocalListening`，新手机 `listen` 得到二维码里的 `LocalInvite`（协议版本、新手机的公钥、一次性密钥、最多 4 个地址），旧手机扫码后 `dial`，两边拿到 `LocalChannel`（通道和握手摘要，旧手机签这个摘要证明自己是哪台设备）。一张二维码只接受一次握手。按 #181 的评审和 WP4 一起定的。假实现是 `usir_testkit::transport::FakeLocalNetwork`（可以模拟“不在同一网络”和“网络把手机互相隔开”）。
- 真实的面对面通道 `usir_p2p::local::LanConnector`：局域网 TCP，上面是 NKpsk0 握手和逐帧加密。新手机只在本机局域网接口的地址上监听（每个网段一个，不含移动数据和 VPN），只接受本机局域网网段来的连接，同时最多 8 个握手，每个限时 10 秒；旧手机只连同一网段的地址，被系统挡住或没有回应时在 20 秒内重试（iOS 第一次连接时弹“本地网络”权限窗口），被拒绝或握手失败就不再试。地址的判断 `local_address_allowed` 放在 `usir-types`，WP4 解析二维码时也用它。规则写在 `docs/protocol/wp5-session.md` 第 8 节，包括两个平台的本地网络权限。
- 真实的私聊通道 `usir_p2p::webrtc::WebRtcConnector`：webrtc-rs 0.21.4 的数据通道（带外协商的 0 号流，有序可靠），上面是 NNpsk0 握手和逐帧加密，前言绑定连接描述里真实的 DTLS 证书指纹。牵线照假实现的顺序：应答方立刻回应答，再分批发出候选；发起方收到应答后才开始收集，所以对方同意之前不发地址，并且知道是不是要只用中继。只用中继时双方都只收集中继候选，本机没有 TURN 服务器就立刻失败。不用多播 DNS；对方的候选只用 UDP 的 IP 地址（不收环回、链路本地、主机名和 TCP），最多 64 个。ICE 5 秒算断开、再 10 秒算失败，中继路径等直连 1 秒，每次尝试限时 30 秒。STUN 和 TURN 服务器每次尝试从 `IceServerSource` 取（接 C3 的 `getRelayCredentials`，由组装 `usir-core` 的一方接上）。做法写在 `docs/protocol/wp5-session.md` 第 2.1 节。
- 开发环境里的中继（`core/usir-p2p/tests/devserver.rs`，#301）：每个账号向自己的服务器要中继凭据（C3 `getRelayCredentials`，WP1 的 #54），在 CI 的 devserver 作业里跑。四种情形都通过：两台服务器各用自己的中继（经 UDP，和经 TCP）、同一台服务器的两个账号走同一台中继、有中继但不要求只用中继时仍然直连；只用中继时发出的候选全是中继候选，相关地址是 `0.0.0.0`。顺带核对凭据的格式（用户名的到期时间和标签、口令长度、地址数量）。
- 验证 11（中继）有了结论：通过，传输库继续用 webrtc-rs 0.21.4。报告是 `docs/verification/11-relay.md`：开发容器里另测了吞吐量（经中继约 46 Mbit/s，经 TCP 约 33 Mbit/s，直连约 246 Mbit/s）、线上的开销（每跳比载荷多约 15%，算每个用户占中继多少带宽用）、中继监听 443 端口、中继断掉后约 16 秒发现。安卓两种架构和 iOS 都能编译；不支持经 TLS 连接中继（首版不要求）；不会编译进 ring。公网测试环境上的复测在 G1 之后。

建立通道的规则（发起方收到应答之后才发自己的候选地址；任何一方要求只用中继，双方都只用中继；过期的邀请不建立连接，迟到的应答回一条 `bye`）写在 `docs/protocol/wp5-session.md` 第 2.1 节。另外两条：

- 双方同时发起时由私聊引擎处理（账号 ID 按字典序较小的一方的邀请胜出），不在 `Connector` 里。
- 文件通道（C5 里每个传输中的文件一条）放到第三阶段，和断点续传一起做。

证据：`core/usir-testkit/src/transport/connector/tests.rs`、`core/usir-testkit/src/transport/local/tests.rs`、`core/usir-p2p/src/local/tests.rs`（26 个测试，多数在真实的 TCP 连接上：握手、每一项不一致都失败并作废二维码、不完整和沉默的连接不算、并发上限、来源过滤、重试和时限、取消、分帧，调试输出不带密钥和地址）、`core/usir-p2p/src/webrtc/tests.rs`（本机回环上真实的 WebRTC，19 个测试：加密通道双向收发、最大的帧和连续 200 帧的顺序、连接描述不带候选、发起方的候选在应答之后、关闭、邀请过期和迟到的应答、取消和对方取消、30 秒时限、只用中继而没有中继、对方要求只用中继时发起方不发直连候选、随机数被改时双方握手失败、证书指纹被改时通道建不起来、只能接受邀请并且只能接受一次、候选和服务器的过滤、中继候选不带收集它的地址）、`core/usir-p2p/src/webrtc/attempt/tests.rs`（3 个确定性的测试：时钟在等待开始之前走了，期限也不推迟；邀请过期的同时到的应答也回一条 `bye`）、`core/usir-testkit/src/signaling/mod.rs` 和 `core/usir-types/src/signaling.rs` 里的测试，`core/usir-p2p/src/signaling.rs` 里的 `connectors_set_up_channels_over_it`。

送达协议（验证 10，结论通过）：

- `core/usir-dm/src/delivery/` 里的 `Delivery` 是一个不做输入输出的状态机：输入是发消息、通道开合、服务器发送的结果、收到的消息、回执和摘要、对方换设备或换身份、时间，输出是先写进存档的改动和之后要做的动作。三条路一次只走一条；消息编号去重，每个纪元里的序号从 1 起连续，混合逻辑时钟定显示顺序；对方换设备、换身份、自己从备份恢复到另一台设备、对方忘了回执时都开新纪元，没确认的消息用原来的编号和时钟重发，确认过的不再发。规则写在 `docs/protocol/wp5-delivery.md`。
- C5 的帧用纯 Rust 的 protobuf 编译器（protox）生成代码，生成器是 `core/usir-dm/protogen`（`cargo run -- --check` 核对生成的文件是否最新）。回执加了 `max_seq`，摘要改成（纪元，发过的最大序号，收到的回执），记在 `contracts/CHANGELOG.md`。
- 性质测试（`core/usir-dm/tests/delivery/`）在模拟的两台手机上随机组合通道开合、服务器丢失和保留期、发送失败、在任意一步杀进程、换身份、换设备和从较早的备份恢复，三组性质每组 2 万个用例通过；42 处人为改动全部被测试抓到。测试找到并修了两个真问题：重装后旧设备的一份迟到副本被算进新设备的编号，造成误确认；对方的摘要先到、经服务器的发送后完成时，服务器没送到的这条要等保留期过了才补发（WP4 跑测试时碰到，现在发完时也走通道发一次）。报告是 `docs/verification/10-delivery-ack.md`。

证据：`core/usir-dm/src/delivery/tests.rs` 和 `core/usir-dm/tests/delivery/`。

会话层（握手和帧的加密）：

- `core/usir-p2p/src/session/`：私聊的 WebRTC 通道用 `Noise_NNpsk0_25519_ChaChaPoly_SHA256`，面对面迁移用 `Noise_NKpsk0_25519_ChaChaPoly_SHA256`，用 `snow` 0.10.3。预共享密钥由邀请和应答的两个随机数（或二维码的一次性密钥）经 HKDF-SHA256 得出，前言绑定协议版本、房间、牵线会话、双方的账号、设备和 DTLS 证书指纹（面对面绑定二维码的其余内容）。`secure` 在任何一条整消息、有序的通道上做握手，交出逐帧加密的 `Transport`；认证不过的帧关闭通道。临时密钥取自注入的 `Rng`，测试可以复现。
- 协议文档 `docs/protocol/wp5-session.md`。测试向量 `contracts/testvectors/p2p/handshake.json`（两个会话、19 种绑定不一致、26 种被改过或重放的消息）和 `frames.json`（每种帧的编码），由 `tools/testvectors/wp5/` 里照 Noise 规范另写的 Python 参考实现生成，`tools/tests/test_testvectors_wp5.py` 用 libsodium 再算一遍；snow 和 prost 给出的字节与它们完全一致。这对应验收标准第 17 条的前半：随机数、账号 ID、设备 ID 和证书指纹任何一项对不上，握手都失败。

证据：`core/usir-p2p/src/session/tests.rs`、`core/usir-p2p/tests/vectors.rs`、`core/usir-dm/tests/frames.rs`。

威胁模型（`docs/threat-models/wp5-dm.md`，G1 安全评审的输入）：

- 覆盖牵线、直连和中继的通道、握手和帧、送达协议、传送设置、私聊只有两个人的密钥规则和对方记录、面对面迁移的通道。
- 写了 7 类攻击者和 21 个威胁，每个威胁写明应对和对应的测试；还没实现的标为计划。
- 写明了计划要求的三点：服务器伪造不了私聊请求的前提；只从服务器恢复时对方记录怎样起作用、剩下哪些限制；对照 matrix-sdk 和 matrix-sdk-crypto 0.20.0 的源码核实对方记录依据的行为。核实的结论和“技术方案”页一致，没有要在 G1 之前提出的出入。
- 核实时发现一点要由私聊引擎保证：SDK 发设备间消息只看对方当前的身份，所以引擎只能向登记的主公钥签过的设备发牵线、请求和回执，也只接受这些设备发来的（T10）。

验证 16（点对点版 Matrix 的进展）有了结论：通过（已经查明）。报告是 `docs/verification/16-p2p-matrix.md`：

- 官方的点对点项目 2026 年 7 月在 Element 重启，新的嵌入式主服务器 Neutrino 刚起步。它的说明文件写明不能在公网上安全使用，没有端到端加密，不和普通的 Matrix 互通，许可证是 AGPL。
- Pinecone 还是实验性的，Dendrite 只修安全问题。iroh 许可证宽松，但网络穿透和中继不是标准的 ICE 和 TURN，用不上各自服务器上的 coturn。
- 所以没有可以直接使用的成果，私聊按需求文档的方案在 Matrix 之上自研，就是现在的做法，各工作包的计划都不用改。DMLS 和匿名账号 ID 两个提案以后可能和密钥规则、密钥身份有关，G2、G3、G4 之前各重查一次。

需求追踪表（`docs/trace/`）：WP5 牵头的 52 行首版都填了。9 行指向已有的测试或验证报告：送达协议、牵线、中继、只用中继、保留期过后的补发，以及验证 10、11 和 16。其余 43 行写了计划，多数要等私聊引擎，已有的部分证据也写在里面。

## 下一步

1. 验证 2（容器网络里几种 NAT 组合的直连数值）。
2. 私聊引擎：请求、同意和登记（WP3 的密钥接收者规则，WP4 的身份检查和加密记录，WP1 #304 的私聊房间规则），在线探测、三级发送和后台重连；按 `ErrorKind::is_retryable` 和 `Clock` 重试；和 WP3 合作的第一组对抗测试。
3. C1 里 `ChatsApi` 和 `Conversation` 的私聊部分，补齐 G2 要用的签名并提交 Mock。

## 已经达到的验收标准

送达层的状态机已经满足第 2 条（性质测试，包括对方换设备和发送方从较早的备份恢复）、第 3 条（换设备后确认过的不重发，没确认的用原编号重发一次；换身份在用户确认前不发）和第 4 条（保留期过后状态是“对方未收到”，对方出现后自动补发），见验证 10；服务器一侧按私聊的保留期（默认 3 天）清除，WP2 在真实的 Synapse 上测过（`server/synapse-modules/tests/retention/test_synapse_retention.py`，#325）。这三条要等私聊引擎接上真实的服务器、存档和界面，在贯通测试里再过一次，才算整条达到。第 5 条和第 13 条只完成了送达层的部分。

第 7 条和第 6 条的第一句在通道这一层已经通过（验证 11）：两人不在同一台服务器时各经自己服务器的中继，同在一台服务器时经同一台中继，都能连通；任何一方要求只用中继时，双方交换的候选里只有中继地址。本机没有中继而要求只用中继时，通道立刻失败（`core/usir-p2p/src/webrtc/tests.rs`）；第 6 条的后两句（自己的服务器没有中继时不能开启“隐藏 IP”，对方开启而自己没有中继时按对方不在线处理）归私聊引擎和界面。私聊引擎接上以后，两条在贯通测试里再过一次；公网测试环境上的复测在 G1 之后。

第 17 条：协议文档公开，握手和帧的定义与实现通过同一批测试向量；随机数、账号 ID、设备 ID 和证书指纹任何一项对不上，握手都失败。真实的 WebRTC 通道上也过了一次：前言绑定的是 DTLS 连接里真实的证书指纹，双方完成握手；随机数在路上被改时双方握手失败；证书指纹被改时 DTLS 拒绝对方的证书，通道建不起来。这一条达到。

## 没有解决的问题

- 同一台服务器的两个人经中继时，中继要把数据发到自己的转发地址。云服务器的公网地址不在本机接口上时，要网络支持回环才通，只能在公网测试环境上测；不通时和 WP1 在部署上解决（见验证 11 的报告）。

## 正在等什么

- WP4 在迁移二维码（C7 `contracts/formats/links.md`）里补上新手机的公钥。面对面握手是 NKpsk0，`LocalInvite::public_key` 要从二维码里读出来；建议的写法已发给 WP4（#192 的核对）。
- 0B 第二步交出 `core/usir-ffi/` 之后，才能补 C1 里私聊的接口和 Mock。在那之前不改 `usir-ffi` 和 `core/rust-toolchain.toml`。
- WP4 的 `IdentityProvider` 已合并（#205），私聊的登记和身份事件对着 `FakeIdentity` 做；WP3 的附件通路到位之前，文件部分用假实现。
- WP9 的测量 App：真实手机网络下的第一批直连数据。

## 需要的真实凭据

无。

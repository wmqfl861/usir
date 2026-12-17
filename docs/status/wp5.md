# WP5 私聊引擎与直连

- 阶段：第一阶段（到 G1）
- 更新时间：2026-12-17

## 做到哪一步

第一阶段先交付 `Transport` 和 `Signaling` 的接口和假实现，供 WP3（在 `usir-core` 里组装）、WP4（面对面迁移用同一条通道）和本工作包后面的工作使用：

- C2 的 `Signaling`（`core/usir-types/src/signaling.rs`）：C4 第三组六种牵线消息的读写和校验，每条消息带发出时间和有效期，收到时按本机时钟判断是否还新鲜（双方时钟的容差 30 秒，可以配置）。格式不对和过期的消息一律丢弃。`contracts/events/p2p/` 里的样例都能读进来并原样写回。
- C2 的 `Transport` 补上了通道的建立（`core/usir-types/src/transport.rs`）：`Connector` 发出或应答连接邀请，`ConnectAttempt` 给出对方是否应答（也就是在线探测）、通道、取消和各段耗时（牵线往返、收集候选、连通和握手），另有控制通道的帧长上限和建立失败时的错误码。
- 假实现（`core/usir-testkit/`）：`signaling::FakeSignalingNetwork` 是内存里的设备间消息，可以加延迟、丢消息、让设备离线积压、把某台设备的时钟调快调慢；`transport::FakeP2p` 真的走一遍牵线，按测试设定的路由给出直连、中继或不通，在测试时钟上按设定的耗时连上，交出可以注入故障的回环通道。
- 真实的 `usir_p2p::MatrixSignaling`（`core/usir-p2p/src/signaling.rs`）：经 `MatrixGateway` 收发加密的设备间消息。在假的 Matrix 上测过，包括两边的假连接器经它建立通道。
- 面对面迁移的入口（给 WP4）：`LocalConnector` 和 `LocalListening`，新手机 `listen` 得到二维码里的 `LocalInvite`（协议版本、一次性密钥、最多 4 个地址），旧手机扫码后 `dial`，两边拿到的仍然是 `Transport`。假实现是 `usir_testkit::transport::FakeLocalNetwork`。真实实现走局域网 TCP，上面是同一套握手和帧，排在 G1 前一到两周之前能用。

建立通道的几条规则，在写进协议文档之前先记在这里：

- 发起方收到应答之后才发自己的候选地址。不在线或者不愿意应答的对方拿不到发起方的地址；应答方要求只用中继时，发起方也只给中继地址。
- 任何一方要求只用中继，双方都只用中继。
- 发起方只在自己的邀请按本机时钟还有效时接受应答，过期的应答回一条 `bye`。对方离线期间积压的邀请，在他上线后不会建立连接。
- 双方同时发起时由私聊引擎处理（账号 ID 按字典序较小的一方的邀请胜出），不在 `Connector` 里。
- 文件通道（C5 里每个传输中的文件一条）放到第三阶段，和断点续传一起做。

证据：`core/usir-testkit/src/transport/connector/tests.rs`、`core/usir-testkit/src/transport/local/tests.rs`、`core/usir-testkit/src/signaling/mod.rs` 和 `core/usir-types/src/signaling.rs` 里的测试，`core/usir-p2p/src/signaling.rs` 里的 `connectors_set_up_channels_over_it`。

## 下一步

1. 送达协议（`usir-dm`）和回环通道上用故障注入做的性质测试，包括对方换设备和发送方从较早的备份恢复，写成验证 10 的报告。
2. C5 的帧用纯 Rust 的 protobuf 编译器生成代码；用 `snow` 实现 NNpsk0 握手；测试向量和协议文档初版。
3. 用 webrtc-rs 0.21.4 实现 `Transport` 和 `Connector`，给出传输库的评估结论；中继凭据接 WP1 的接口；验证 2（容器网络里几种 NAT 组合的直连数值）和验证 11（中继的三种情形和带宽）。
4. 验证 16（点对点版 Matrix 的进展）的调研报告；牵线、握手、送达协议、传送设置和“私聊只有两个人”的威胁模型。
5. 需求追踪表里 WP5 牵头的行。
6. C1 里 `ChatsApi` 和 `Conversation` 的私聊部分，补齐 G2 要用的签名并提交 Mock。

## 已经达到的验收标准

还没有。第一阶段的交付见上文。

## 没有解决的问题

- [#58](https://github.com/wmqfl861/usir/issues/58)（中继凭据）留着，做中继时一并核对：TURN 凭据的格式，以及 `max_file_bytes` 作为 `Hello` 里经中继传文件的上限。

## 正在等什么

- 0B 第二步交出 `core/usir-ffi/` 之后，才能补 C1 里私聊的接口和 Mock。在那之前不改 `usir-ffi` 和 `core/rust-toolchain.toml`。
- WP3 的存档和附件通路，WP4 的身份和设备变化事件、记录密钥和加密记录的封装：到位之前用假实现。
- WP9 的测量 App：真实手机网络下的第一批直连数据。

## 需要的真实凭据

无。

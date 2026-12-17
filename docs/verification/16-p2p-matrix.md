# 16 点对点版 Matrix 的进展

- 负责方：wp5
- 状态：已有结论
- 结论：通过（已经查明）。官方的点对点项目目前没有可以直接使用的成果，私聊按需求文档的方案在 Matrix 之上自研，和现在的计划一致
- 日期：2026-12-17

## 要回答的问题和通过标准

需求文档验证表的这一项（R15-33）：查明官方的点对点项目有没有可以直接使用的成果；不通过时：没有就按本文的方案自研。开发计划“工作包”页的验证表：范围是全部，交付一份调研报告，G1 之前要有的结论是“报告完成”，没有备选。

“可以直接使用”按本项目的条件判断，缺一条就不算：

1. 能放进 App 的核心库：Rust，能在安卓和 iOS 上构建。
2. 许可证宽松：仓库只用宽松许可证的依赖，AGPL、GPL 和 LGPL 都不行。
3. 能和普通的 Matrix 服务器互通：账号、社群、私聊房间和经服务器的那一级都在普通的服务器上。
4. 有端到端加密，能在公网上安全使用。
5. 解决的是这里的问题：两台手机同时在线时直连，打不通时经各自服务器的中继；网络穿透和中继用标准的 ICE、STUN 和 TURN（R07-25、R07-38）。

## 做法

2026-12-17 查阅公开资料，来源列在下一节末尾：

- 项目方的状态页；
- Matrix.org 的博客和 2026 年会议的日程；
- FOSDEM 2026 “Matrix State of the Union” 的字幕；
- 各仓库的首页和说明文件。

仓库只看说明、许可证和状态，不读源码。Element X 安卓版的 P2P 分支是 GPL 类的 Matrix 客户端，按仓库规定不打开它的源码，只记下它的存在。

## 数据

### 官方的点对点项目的时间线

- 2020 到 2022 年：第一代 P2P Matrix。把 Dendrite 嵌进客户端，手机之间用 Pinecone 覆盖网络路由，做过网页、安卓和 iOS 的演示。之后停下。
- 2023 年 11 月：Matrix.org 基金会不再出资开发 Synapse 和 Dendrite，两者由 Element 接手，之后的贡献用 AGPL-3.0。Dendrite 现在处于维护状态，只修安全问题。
- FOSDEM 2026（2026 年 2 月）：Matrix 的项目负责人说 P2P 的工作已经重启，由荷兰国防部出资、Element 做，开源。思路是：
  - 不管用户跑的是哪种覆盖网络；
  - 用今天的 Matrix 服务器做存储转发，客户端一侧做简化的实现；
  - 暂时不会替代今天的 Matrix，但能在 LoRa 和网状网络上用。

  他同时说 “Anyone moving to matrix needs somewhere until we have peer to peer”，也就是现在还不能用。
- 状态页（页首写 2026-06-10 更新，记录里最新一条是 2026-08-27）：“P2P Matrix work has resumed at Element as of July 2026 thanks to funding from the Dutch Government”。新的嵌入式主服务器叫 Neutrino，蓝牙连接用 iroh，不打算再做覆盖网络。
- Matrix Conference 2026（2026 年 10 月 21 日）的演讲 “Next Generation Matrix: P2P, DMLS and more!”：把 P2P Matrix 称为 2026 年的主要项目。目标是把主服务器嵌进客户端、支持最新的房间版本、允许任意的覆盖网络，从而做到纯网状的通信、减少元数据。日程上写 4 月开工、7 月出第一批版本。同一场演讲还讲了 Project Tachyon：让 Matrix 跑在去中心化的 MLS（DMLS）上，服务器只经设备间消息转交 DMLS 的数据，不知道有哪些房间。这一部分还在研究阶段。

### 各个成果和本项目的条件

| 项目 | 是什么 | 现状 | 许可证 | 不满足的条件 |
| --- | --- | --- | --- | --- |
| Neutrino（`element-hq/neutrino`） | 嵌进客户端的轻量 Rust 主服务器，用来试验 P2P Matrix 的方言；经另一个仓库 `neutrino-iroh` 用 iroh 和蓝牙互联 | 说明文件写明：代码在 “very early stage” 公开；“very deliberately NOT SECURE for use on the public internet”，还不签名也不核对事件；只能加入、离开房间和发消息，没有端到端加密、文件、输入提示和回执；不和普通的 Matrix 互通 | AGPL-3.0-only | 2、3、4、5 |
| Element X 安卓版的 P2P 分支（`element-hq/element-x-android-neutrino`） | 把 Neutrino 以 UniFFI 的 `.aar` 嵌进 Element X 安卓版；状态页给了一个试用的 APK | 进行中 | GPL 类的客户端，不读源码 | 不是库，2 |
| Pinecone（`matrix-org/pinecone`） | 第一代的点对点覆盖网络路由，Go | 说明文件：“Pinecone is incredibly experimental still”；最新标签 v0.11.0；状态页把抗攻击和扩展到全球规模列为进行中；2026 年的新方向不再做覆盖网络 | Apache-2.0 | 1、4、5 |
| Dendrite（`element-hq/dendrite`） | 第二代主服务器，Go；第一代 P2P 演示里嵌在客户端 | 说明文件：“It is currently in maintenance mode, meaning only security fixes are being applied” | AGPL-3.0，2023 年 11 月之前的代码是 Apache-2.0 | 1、2、5 |
| iroh（`n0-computer/iroh`） | Neutrino 用的连接库：QUIC 加网络穿透，先打洞，打不通时经公共中继转发 | 在维护，生产中使用 | Apache-2.0 或 MIT | 5：不是标准的 ICE、STUN 和 TURN，中继要另建一套，用不上各自服务器上已经部署的 coturn（WP1） |
| ReP2P Matrix（论文，DOI 10.1145/3694809.3700741） | 从题目看，是给 P2P Matrix 加去中心化的中继，提高可靠性和性能；2025 年 5 月的 Matrix Live 介绍过 | 只查到题目，没有查到可用的软件 | — | 不是软件 |

### 来源

- 状态页：<https://arewep2pyet.com/>
- Neutrino：<https://github.com/element-hq/neutrino>
- Pinecone：<https://github.com/matrix-org/pinecone>
- Dendrite：<https://github.com/element-hq/dendrite>，基金会 2023 年的说明 <https://matrix.org/blog/2023/11/06/future-of-synapse-dendrite/>
- iroh：<https://github.com/n0-computer/iroh>
- Matrix Conference 2026 的演讲：<https://cfp.2026.matrix.org/matrix-conference-2026/talk/7GYBAP/>，录像列在 <https://2026.matrix.org/watch/>
- FOSDEM 2026 的字幕：<https://ftp.fau.de/fosdem/2026/aw1126/URX89L-matrix-state-of-the-union.vtt>
- Matrix Live 的两期：<https://matrix.org/blog/2025/05/09/this-week-in-matrix-2025-05-09/>（ReP2P Matrix）、<https://matrix.org/blog/2026/07/17/this-week-in-matrix-2026-07-17/>（P2P）

## 分析

- **目标不同。** 官方的 P2P Matrix 要做到没有服务器也能用 Matrix：每台手机自己跑一个主服务器，房间在手机之间联邦，可以走蓝牙、局域网和网状网络。本项目的私聊是另一回事。账号、社群、私聊房间和经服务器的那一级都在普通的服务器上；直连只是两台同时在线的手机之间的一条通道，服务器负责牵线、保存和补发。P2P Matrix 即使成熟了，也替代不了这里的三级传送、送达协议和保留期过后的补发。
- **现有的成果都不能直接用。**
  - Neutrino 刚起步，明说不安全、没有加密、不互通，许可证又是 AGPL。
  - Dendrite 只修安全问题，许可证也是 AGPL。
  - Pinecone 还是实验性的，而且 2026 年的新方向已经不用覆盖网络。
  - 唯一宽松、成熟的是 iroh，但它的穿透和中继不是标准的 ICE 和 TURN。换成它，要另建并运营一套中继，验证 11 已经在开发环境里跑通的 coturn 方案就用不上了。
- **方向是一致的。** Element 的新思路是“今天的服务器做存储转发，客户端做简化的那部分”。这和本项目“同时在线时直连，否则经服务器”的三级传送一致，没有冲突。
- **要关注的两件事。**
  - DMLS（Project Tachyon）如果进了规范，会改变房间密钥的分发方式，和“私聊只有两个人”的密钥规则（WP3 的 ADR 0008）有关。
  - FOSDEM 2026 上讲的匿名账号 ID：每个账号有一把签事件的账号密钥，用户 ID 在网络上是公钥。它和 WP4 的密钥身份有关。
  - 两者都还在研究或提案阶段，首版不受影响。

## 结论

通过：已经查明。官方的点对点项目目前没有可以直接使用的成果。私聊按需求文档的方案在 Matrix 之上自研，就是现在的做法：网络穿透和中继用 webrtc-rs 的 ICE、STUN 和 TURN，牵线经 Matrix 的加密设备间消息，送达协议自研。各工作包的计划都不用改。

## 复现命令

```sh
# 资料调研，没有要运行的程序。按“来源”里的地址重新查阅，
# 核对每个项目的说明文件、许可证和状态；Element X 的 P2P 分支不打开源码。
```

## 留到 G1 之后补的部分

- G2、G3、G4 之前各重查一次：
  - Neutrino 有没有加上签名、端到端加密和互通，许可证有没有变化；
  - DMLS 和匿名账号 ID 的提案进展到哪一步。
- 有变化时更新这份报告。要改计划的，先请项目方决定。

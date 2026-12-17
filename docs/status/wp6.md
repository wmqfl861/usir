# WP6 社群内核

- 阶段：第一阶段（到 G1），只差 C1 的签名和 Mock（等 0B 第二步）；第二阶段里不依赖未定接口的部分已开始
- 更新时间：2026-12-17

## 做到哪一步

- 验证 05“加密历史共享”做完，结论是通过，报告见 [05-encrypted-history-sharing.md](../verification/05-encrypted-history-sharing.md)，原型在 `core/spikes/wp6/history-sharing/`。两台开发服务器、30 个频道、11400 个会话：审核人逐个频道带着历史密钥包邀请，先群公告和群文件；新成员在全部频道读到全部历史，之后新建的频道也一样；群主关掉开关后聊天频道不交历史；审核人中途离线由另一位管理员补交；没人补交时聊天频道 24 小时后自行进入，只看到加入后的消息，群公告和群文件一直等；密钥包按 WP2 的系统类别计数，30 天后删除，当天额度用完时邀请发不出去。服务账号的对抗测试在现成的 SDK 上不通过，用 WP3 的密钥接收规则（#177）重跑后通过。系统类别的三个数值维持 20 MB、1 GB、30 天。
- `core/usir-community`（#184）：社群事件的解析、角色和权限表、加密社群里邀请的顺序和 24 小时兜底、App 自动接受哪些邀请、#76 的稍等重试、批量加入和批量邀请、管理操作是否生效、社群视图和成员列表的数据模型。只依赖 `usir-types`，时间都经 `Clock`。本次把 #76 的重试改成只对 WP3 给受限规则的码 `USIR_MATRIX_RESTRICTED_JOIN_DENIED` 稍等（#204），被拉黑等别的 403 不再白等，38 个单元测试。
- 举报消息（#203）：C4 的 `org.usir.report` 和 `org.usir.report.ack` 写定，发给群主和管理员的交叉签名设备，不发给被举报的人和服务账号；举报人的 App 按 1 小时、6 小时、之后每天重发 7 天，直到每个收件人确认；收件方的核对和每天 20 个的上限。
- 社群引擎（第二阶段，`core/usir-community/src/engine.rs`）：对着 C2 的 `MatrixGateway` 跟着账号的每个社群，读空间的全部状态，之后靠同步更新，算出视图和成员列表，也就是 C1 的 `CommunitiesApi` 和 `Community` 背后的真实实现。自己做的事：自由加入时本服务器的成员等对账器加入频道，另一台服务器的成员按受限规则自己加入（含 #76 的稍等）；申请就是带着入群问题答案的 knock，审核人的邀请自动接受；只自动接受已加入的空间列出的频道的邀请，伪造的、空间还没列出的、退出空间之后的都不接受，空间后来列出时再接受；加密社群里聊天频道 24 小时没等到邀请就自己加入并标明看不到加入前的消息，群公告和群文件一直等；每次启动和每次加入后给每个频道设 `KeyRule::Community`，服务账号有设备的告警交给用户；在内核之外加入的空间按建房者（服务账号）认出社群和它的服务器。社群记在存档的模块记录里（`community` 模块，不含普通成员），重启后读回、重读空间、重设密钥规则，没接受完的邀请也在，连不上服务器时视图照旧；网络断开等暂时的失败一分钟后再试。成员列表给普通成员不透明的句柄，不给账号 ID。18 个测试对着 `FakeMatrix` 和内存存档，故意改坏 13 处都能抓到。
- 社群引擎对着两台真实的开发服务器（`core/usir-community/tests/devserver.rs`，CI 的 core / devserver 一项跑）：hs1 上建自由加入的社群，本服务器的成员由对账器加入频道，hs2 上的成员经联邦加入空间、再按受限规则自己加入频道；普通成员的成员列表不带账号 ID；重启后读回存档、重设密钥规则；退出时先退频道再退空间，hs1 上看到的先后也是这样。另建申请后审核的社群：hs2 上的申请人带着入群问题的答案敲门，群主一侧数到这份申请、读到原样的答案；批准后申请人的 App 自动接受，对账器把他列进等待名单，群主逐个频道邀请（先群公告和群文件），申请人全部接受并设好密钥规则。两条测试在本地开发环境约 10 秒跑完；故意改坏 4 处（不自己加入频道、不接受批准、不接受频道邀请、不设密钥规则）都会失败。群主的邀请暂时是不带历史的普通邀请，等 #214 的带历史邀请接进引擎后换掉。
- 需求追踪表里 WP6 牵头的 28 行首版都写了测试或计划，`trace_table.py report --gate g1` 里 WP6 没有空行；社群引擎的测试补进了 R05-13、R06-03、R06-09、R06-10、R06-11、R06-13、R06-21、R06-25、R09-03，连真实服务器的两条补进了 R06-03、R06-10、R06-11、R06-25、R09-03，只有计划的剩 R04-18（群内昵称）。
- 接口约定变更的 issue：
  - #23（社群状态事件的等待名单、被拒的禁言、`server_info` 的限额和保留期）：`events.rs` 按新格式解析，`events::tests::status_reads_the_waiting_list` 覆盖，随 #184 关闭。
  - #143（举报的提交和证据）：社群本身和私聊的举报走 `submitReport`，成员和消息的举报走本包的 `org.usir.report`，分界写进了举报消息的说明，随 #203 关闭。证据的导出等 WP3、WP4 的 `export_room_keys`。
  - #32、#47（目录和举报的接口、目录搜索改 POST）：`DirectoryApi` 还没开始写，写时直接用 `POST /_usir/client/v1/directory/search`，不受影响。
  - #147（私聊的保留天数、每台服务器各自保留社群消息）：`dm_days` 不归本包；另一台服务器上的成员可能更早看不到旧消息，视图的保留期提示按成员自己服务器的 `server_info` 给出。
  - #160（社群预览）：加入前的预览按 `Preview` 显示，入群问题只在申请后审核的社群里有，成员数不含服务账号；`USIR_COMMUNITY_DISSOLVED`、`USIR_GOVERNANCE_COMMUNITY_BLOCKED` 和 `USIR_COMMUNITY_REMOTE_UNREACHABLE` 各有提示，写 `CommunitiesApi` 的预览时照此实现。
  - #176（举报的收件方预览 `previewReportRecipients`）：举报社群本身时，App 先用它列出收件方再提交；成员和消息的举报 7 天没人确认、App 提出改为向运营者举报这个社群时也先预览。举报人切换“转交”时再预览一次。
  - #180（`confirmMedia` 的核对）：群文件和频道里的文件在发出文件消息之后，用那条消息的事件 ID 确认；社群头像用空间的 `m.room.avatar` 事件确认。接 WP2 的文件接口时照此实现，现在的代码不受影响。
  - #186（服务器可达性 `getServerReachability`）：视图的“服务器连得上”（`view::Context::server_reachable`）取自它，结果最多一分钟前，不用更频繁地问；答 403 `USIR_GOVERNANCE_SERVER_BLOCKED` 时提示本服务器不和那台服务器打交道，不当作连不上。
  - #200（上架资料的分类改为目录的分类键）：App 写上架资料时只用 `GET /_usir/client/v1/directory/categories`（本服务器转发目录的分类）给出的键；`events.rs` 读上架资料时照旧，格式不对的由服务器拒绝。

## 下一步

- C1 的 `CommunitiesApi`、`Community`、`DirectoryApi` 写 G2 签名和 Mock：等 0B 第二步给出入口对象和 Mock 的生成机制（`core/usir-ffi` 在那之前归 WP0）。数据模型已经在 `usir-community` 的 `view` 里，签名直接用它。
- 社群引擎的审批一侧：审核人和补发邀请的管理员按 `invites_to_send`、`invites_for_waiting` 发邀请，用 WP3 的 `invite_with_history(room, user, since)`（since 按社群的保留期算，#214），等 WP3 的下一个 C2 PR。接上后用核心库在开发环境重跑验证 05 的“繁忙”和“一年”两种情形，加一项后加入的管理员批准新成员，放进 `tests/e2e/wp6/`。
- 建立社群和社群预览：等 WP3 的 `ServerApi` 有 `createCommunity` 和 `previewCommunity`；建立后用引擎的 `adopt` 跟上新社群。
- 频道的未读数接 WP3 的频道会话；管理操作、群公告、群文件和群内昵称是第三阶段。
- 凭用户链接或二维码邀请时（第三阶段），用 WP4 的 `usir_security::links` 和 `IdentityProvider::check_contact` 核对对方（#205 已合并，替身是 `usir_testkit::identity::FakeIdentity`）：`verdict()` 是 Consistent 照常；Unbound 只显示，不算已核对；Changed 在用户确认之前按身份变了处理；Warning 显示警告，不当作本人。只有当面核对时的扫码才算已核对。
- 视图的“服务器连得上”：引擎有 `set_server_reachable`，取值来自 WP2 的 `getServerReachability`，经 WP3 的 `ServerApi`；上架资料的分类用目录给出的分类键（WP2 的 #187）。

## 已经达到的验收标准

- 验证 05 有结论（通过）：[05-encrypted-history-sharing.md](../verification/05-encrypted-history-sharing.md)，原始数据在 `core/spikes/wp6/history-sharing/results/`（`main.json`、`scale.json`、`keyrule.json`）。
- 社群视图的数据模型：`core/usir-community/src/view.rs` 及其单元测试（#184）。
- 举报消息的定义：`contracts/events/report/`（#203），`python3 tools/ci/contracts.py validate` 通过。
- C1 接口对象的 G2 签名和 Mock：还没有，等 0B 第二步。

## 没有解决的问题

- 历史密钥包里是邀请人存着的这个频道的全部会话，不限于保留期，频道越老越大。繁忙的频道一年后一次批准约 155 MB，一位管理员每天的 1 GB 只够批准 6 人左右；约 3.6 年后单个频道的包超过 20 MB，这个频道的邀请发不出去。要请 WP3 在建包时只放保留期内的会话，或者在保留期过后删掉旧会话，见报告的“结论”。
- 新成员要在 30 天内接受邀请：之后密钥包被删除，接受后看不到加入前的内容，群公告和群文件也一样。要由管理员撤回邀请再邀请一次，App 在第二阶段给出这个操作。
- 成员列表里普通成员看不到别人的账号 ID（只有群主和管理员看得到），这是本包的默认，界面需要时由 WP8 提出。

## 正在等什么

- WP0：0B 第二步的 C1 入口对象和 Mock 生成机制，之后写 C1 签名。
- WP3：带历史的邀请 `invite_with_history(room, user, since)`（保留 `M_TOO_LARGE`，包里只放 since 之后用到的会话，#214）和按房间和事件导出会话（下一个 C2 PR）；`ServerApi` 的社群接口（建立、预览、可达性）。
- 项目方：ADR 0003 第 3 种做法（举报证据每条消息一个密钥）的决定，影响举报证据的导出。

## 需要的真实凭据

无

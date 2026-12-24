# WP1 威胁模型：私聊的服务器端规则

- 负责方：wp1
- 范围：服务器模块的 `usir_synapse.dm`：建房只放行私聊模板、按房间的类别放行加入和邀请、私聊只有两个账号、私聊请求和“叫对方上线”的频率、私聊开始时重新问对方的设备，以及开发包里关掉这些规则的开关。私聊协议本身、App 一侧“私聊只有两个人”的密钥规则和对方记录见技术方案的“私聊只有两个人”和 WP5 的威胁模型；登录和注册见 [wp1-login](wp1-login.md)。
- 依据：技术方案“社群在 Matrix 上的实现”（房间属于哪一类）和“私聊只有两个人”；C3 `contracts/http/dev.yaml`；错误码 `contracts/errors/dm.yaml`、`contracts/errors/common.yaml`；C4 `contracts/events/dm/`；`server/synapse-modules/README.md` 的“私聊的服务器端规则”
- 日期：2026-12-23

## 要保护的资产

| 编号 | 资产 | 为什么要紧 |
| --- | --- | --- |
| D1 | 私聊只有两个人 | App 不给第三个账号房间密钥（WP5），但第三个账号看得到谁和谁在私聊、什么时候发消息；改造过的客户端还可能把密钥发给它 |
| D2 | 私聊的模板：加密、只能邀请、历史不公开 | 不加密或公开的“私聊”，内容就落在服务器上、谁都能读 |
| D3 | 房间的类别 | 保留期、文件额度、目录和治理都按类别处理；本服务器的用户只在私聊和社群里，服务器不变成什么房间都能建的通用 Matrix 服务器 |
| D4 | 别人的注意力 | 私聊请求和“叫对方上线”都会推送到对方的手机上 |
| D5 | 规则本身只在开发环境能关 | 正式服务器上能关的话，上面几条都不成立 |

## 参与方和信任边界

```text
本服务器的用户（官方 App 或改造过的客户端）──Matrix 客户端接口──> Synapse ──回调──> usir_synapse.dm
其他服务器 ──联邦（邀请和它附带的状态、房间的事件）──> Synapse ──回调──> usir_synapse.dm
测试 ──/_usir/client/v1/auth/dev/dm_rules（只在开发包里）──> 开关
测试 ──/_usir/client/v1/auth/dev/delete_room（只在开发包里）──> 删掉一个房间
```

- 本服务器的用户：官方 App 守规矩；改造过的客户端可以用 Matrix 的标准接口任意发请求（攻击者 M）。
- Synapse 和模块：同一个进程。规则全在 Synapse 1.167 的回调里：`user_may_create_room`、`user_may_invite`、`federated_user_may_invite`、`user_may_join_room`、`check_event_allowed`、`on_new_event`。Synapse 对管理员不问建房、邀请和加入的回调（建房者自己加入新房间也不问），服务账号由规则自己放行；服务账号登录不了（[wp1-login](wp1-login.md) 的 T1），没人能借它的身份。
- 其他服务器：不可信，可能由恶意的运营者控制（攻击者 O）：它的用户可以邀请任何人，它可以往自己那边的私聊里放第三个账号，邀请附带的状态它想写什么都行。
- 本服务器的运营者：对这台服务器完全可信（攻击者 P），规则对它无效；开发包的开关就是在测试里扮演它。

## 攻击者和他们的能力

| 编号 | 攻击者 | 能做什么 | 假设做不到的 |
| --- | --- | --- | --- |
| M | 本服务器上用改造过的客户端的用户 | 有自己的账号，任意调用 Matrix 客户端接口和 `/_usir` | 改服务器的代码、绕过 Synapse 的回调 |
| N | 骚扰者，可以用官方 App | 反复发私聊请求、叫对方上线 | — |
| O | 其他服务器的运营者 | 任意构造联邦请求，包括邀请附带的状态和房间的状态 | 改本服务器 |
| P | 本服务器的运营者 | 一切，包括关掉规则、往私聊里放账号 | 没有假设：对这台服务器完全可信 |

## 威胁、应对和测试

测试路径都相对于 `server/synapse-modules/`；“集成”指真实 Synapse 上的 `tests/integration/test_dm.py`，“端到端”指开发环境两台服务器上的 `tests/e2e/wp1/dm_rules.py`。

| 编号 | 威胁 | 攻击者 | 应对 | 测试 |
| --- | --- | --- | --- | --- |
| T1 | 普通账号建群聊、公开房间或空间，把本服务器当成通用的 Matrix 服务器 | M | `user_may_create_room` 只放行私聊模板（`USIR_DM_TEMPLATE_REQUIRED`）；升级房间也经过它，请求里没有邀请，所以普通账号不能升级房间 | `tests/dm/test_rules.py::test_ordinary_accounts_create_dms_only`；集成 `test_ordinary_accounts_create_dms_only`（公开房间、空间、没有标记、不加密、邀请两个人、升级）；端到端的模板一段 |
| T2 | 建一个“像私聊”的房间，但不加密、能公开加入、历史公开，或者带别名、带第三方邀请、邀请多人 | M | 模板逐项检查：只邀请一个别人；`preset` 不写或是两种私聊的；不公开、不要别名；没有 `type`；`initial_state` 里有 Megolm 的加密和合法的 `org.usir.dm`，没有成员事件、空间和社群的标记、第三方邀请；加入规则只能是 `invite`，历史不能是 `world_readable`；同一个状态写了几次的，以最后一次为准（Synapse 也是） | `tests/dm/test_template.py` |
| T3 | 私聊建好以后改设置：换加密方式、改加入规则、公开历史、改写或冒写 `org.usir.dm`、写空间和社群的标记 | M | `check_event_allowed` 在 Synapse 建立事件之前拒绝本服务器的用户写这些状态（`USIR_DM_TEMPLATE_REQUIRED`） | `test_rules.py::test_users_do_not_break_a_dm`、`test_state_that_keeps_a_dm`；集成 `test_the_template_stays_as_it_is` |
| T4 | 往私聊里邀请第三个账号 | M | `user_may_invite` 拒绝（`USIR_DM_THIRD_ACCOUNT`），本服务器的和别的服务器的账号都一样 | `test_rules.py::test_no_third_account_is_invited`；集成 `test_a_dm_has_two_accounts`；端到端两台服务器各试一次 |
| T5 | 一个人先离开、再邀请第三个账号，凑成“任何时刻只有两个人” | M | 任何成员身份都算，离开的也算：房间里出现过的账号超过两个就拒绝 | `test_rules.py::test_no_third_account_is_invited`；集成 `test_a_dm_has_two_accounts` |
| T6 | 作为第三个账号加入：恶意的服务器放行了邀请，或者房间允许直接加入 | M、O | `user_may_join_room` 拒绝；别的服务器发来的邀请，本服务器知道这个房间时也拒绝；加入前不知道的房间，加入后发现是有第三个账号的私聊，马上退出 | `test_rules.py::test_a_third_account_invited_by_the_other_server_cannot_join`、`test_a_dm_of_another_server_with_a_third_account_is_left_at_once`；端到端：hs2 关掉规则扮演恶意的运营者，hs1 拒绝它的邀请，两台都关掉时邀请进来、hs1 再打开后加入被拒 |
| T7 | 本服务器的用户加入两类之外的房间（别的服务器的群聊、公开房间） | M | 本服务器知道的房间，加入前按类别拒绝（`USIR_ROOM_NOT_ALLOWED`）；别的服务器的房间加入前不知道是什么，Synapse 也只在加入前问，所以加入后马上查一次，不是两类的 35 秒后再查一次，仍然不是就让用户退出 | `test_rules.py::test_users_do_not_join_other_rooms`、`test_a_room_unknown_before_the_join_is_checked_after_it`；集成 `test_users_join_dms_and_communities_only`；端到端：加入 hs2 的普通房间，35 秒后退出 |
| T8 | 伪造邀请附带的状态，让两类之外的房间的邀请通过 | O | 附带的状态只决定收不收邀请，没人核对过；加入以后按真正的房间状态再查一次，同 T7。这时读到的状态由 Synapse 按联邦的规则核对过，1.167.1 之前的版本正是在这一层有漏洞（[wp1-login](wp1-login.md) 的 T63），所以服务器不能低于这个版本 | `test_rules.py::test_invites_from_other_servers_by_the_state_they_carry`、`test_an_invite_in_synapses_own_event_class`、`test_an_invite_without_state_is_refused`；端到端：hs1 拒绝 hs2 普通房间的邀请 |
| T9 | 让加入后的检查把用户从合法的社群房间里踢出去：社群的状态晚到，或者一时认不出 | O、自然发生 | 第一次查不认识的，35 秒后再查一次才退出（比 WP2 记住“不是社群”的 30 秒长）；有第三个账号的私聊以外，从不在第一次检查就退出 | `test_rules.py::test_a_community_room_known_late_after_the_join_is_kept`；端到端：加入 hs2 的社群，第二次检查之后还在 |
| T10 | 大量私聊请求骚扰别人，或者被拒以后再邀请一次绕过计数 | N、M | 新建私聊和再次邀请对方都是私聊请求（`dm.request`），WP10 的用量检查按发起人每天计数（`governance.dm_requests_per_day`，默认 30），超过答 `USIR_DM_REQUEST_LIMIT_EXCEEDED` 带 `retry_in_ms`；在房间建立之前拒绝，不留下空房间 | `test_rules.py::test_too_many_dm_requests`、`test_inviting_the_other_account_again_is_a_dm_request`、`test_the_limits_of_governance`；集成 `test_nudges_and_dm_requests_are_limited`；端到端（宽松限速下第 31 个） |
| T11 | 反复“叫对方上线”刷对方的推送，或者把它发进群里 | N、M | `org.usir.dm.nudge` 只能发进私聊（别处答 `M_FORBIDDEN`），每小时对同一个人计数（`governance.nudges_per_hour`，默认 3），超过答 `USIR_DM_NUDGE_LIMIT_EXCEEDED` 带 `retry_in_ms`；它同时也算发消息的频率 | `test_rules.py::test_a_nudge_counts_towards_the_other_account`、`test_nudges_go_into_dms_only`、`test_the_limits_of_governance`；集成 `test_nudges_and_dm_requests_are_limited`；端到端的第 4 次 |
| T12 | 和被屏蔽或不互通的服务器的用户建私聊 | M | 建房之前问 `ctx.policy.server_allowed`（`USIR_GOVERNANCE_SERVER_BLOCKED`），房间不会建出来 | `test_rules.py::test_a_dm_with_a_blocked_server_is_refused_before_the_room_exists` |
| T13 | 被暂停的账号继续发私聊请求 | M | 用量检查对被暂停的账号答 403 `M_USER_SUSPENDED`，原样交回 | `test_rules.py::test_a_suspended_account_gets_the_checks_answer` |
| T14 | 开发包出现在正式服务器上：开关把规则关掉，`delete_room` 让任何账号删掉任何房间 | P（失误）、M | 开发包在开发域名以外拒绝加载，发布的镜像里没有它；部署自检核对开关的路径答 404（开发包在时不带令牌答 401） | `tests/dev/test_dev_login.py::test_module_refuses_to_load_on_a_real_server`、`test_the_dm_rules_are_switched_for_the_whole_server`；`server/deploy/selfcheck.py`（CI 的 `server / install` 每次跑） |
| T15 | 日志里留下谁和谁私聊、进了哪个房间 | 读得到日志的人 | 模块的日志不带账号、房间和内容；检查失败时只记异常的类型，不记 Synapse 的错误信息和调用栈（里面有房间和账号） | `test_rules.py::test_the_logs_name_no_account_or_room` |
| T16 | 用大量加入不认识的房间拖垮检查 | M | 等着检查的加入最多 1 万个，再多丢掉最早的；检查在一个后台任务里依次做；加入本身受 Synapse 的 `rc_joins` 限速 | 代码审查；`test_rules.py::test_a_room_unknown_before_the_join_is_checked_after_it` |
| T17 | 消息发给了对方的旧手机，新手机解不开：这台服务器记着的对方的设备名单是旧的。两台服务器只在有共同的房间时互相告知新设备，解散的社群的频道，每台服务器在自己知道解散以后 10 到 20 分钟删，停过机的可能晚几天才知道，中间换的手机没有人告知后删的一方 | 自然发生 | 邀请（发出的和收到的）和加入的那一刻，对方的名单不再当成最新的，下一次查就去问对方的服务器。自己发出的邀请在建立之前就标好：Synapse 不等模块处理完自己的事件就回答 App | `test_rules.py` 的 `test_the_devices_of_the_other_are_asked_for_anew`、`test_they_are_marked_before_the_invite_is_made`、`test_so_are_those_of_who_started_a_dm_from_elsewhere`；端到端：换了手机的人在邀请和加入时都被重新问到 |
| T18 | 借邀请让这台服务器去查不相干的人的设备：别的服务器的账号往已有的私聊里邀请任何人，一个邀请换一次查询；被查的人的服务器正好停着时，原来还记着的名单也用不上了 | O，在两台服务器上各有账号的 M | 只标由自己的服务器签过名的人：发出邀请的、加入的、建房的；被邀请的人只在邀请由本服务器的人发出时才标。没有记着名单的账号不动 | `test_rules.py::test_whom_another_server_invites_is_not_asked_for`；`tests/common/test_devices.py::test_only_lists_taken_for_current_are_rechecked` |
| T19 | 私聊早就结束了，数据库里还看得出谁和谁有过私聊、什么时候开始和结束 | 读得到数据库或者备份的人 | 本服务器最后一个人离开、或者请求没有答应满 90 天以后，整个房间删掉，连同 Synapse 自己漏掉的成员变动记录（WP2，`retention/left.py`，[验证报告 06](../verification/06-retention-and-quota.md) 的发现 11）。在那以前留着，是因为举报还要靠它核对（[wp10-governance](wp10-governance.md) 的 T4）。备份里的等备份过期 | `tests/retention/test_left_rooms.py`；真实 Synapse 上的 `tests/retention/test_synapse_left_rooms.py`；两台服务器上的 `tests/e2e/wp2/test_retention.py` |

## 接受的剩余风险

- R1 两条规则挡的是改造过的客户端，挡不住运营者（P、O）：任何一台服务器的运营者都能在自己那边往私聊里放第三个账号、关掉规则。对运营者的防护在 App 一侧：只给登记的对方发房间密钥，房间里出现其他账号时告警（技术方案“私聊只有两个人”，WP5）。
- R2 加入前不知道的房间，从加入到退出（最多约 35 秒，加上后台任务的延迟）用户在房间里：对方看得到他加入，他按房间的历史可见性读得到历史。只有改造过的客户端会这样加入（官方 App 只进私聊和社群）。
- R3 别的服务器的房间只要状态合私聊的模板就算私聊，规则不知道它是不是真的一对一。房间里本服务器之外的账号，本服务器只能按它收到的状态数；内容仍靠 App 的密钥规则。
- R4 有过第三个账号的私聊（运营者放进去的）不再接受本服务器的用户的邀请和加入，原来的两个人离开以后也回不去：状态里看不出哪两个是原来的。App 对这种房间本来就告警，用户新建一个私聊。
- R5 普通账号不能升级房间，私聊也不行。房间版本 12 是现在的默认版本；以后要升级时由 App 新建私聊，或者由运营者升级。
- R6 Synapse 的服务器通知房间不合模板，用户进不去；U社 不配置服务器通知（服务器不能给用户发通知，公告在 App 和官网发布）。
- R7 规则依赖 Synapse 没写进文档的行为：回调返回二元组带出 U社 的错误码、`check_event_allowed` 抛出 `SynapseError`、Rust 实现的事件的 `unsigned` 不是 `Mapping`。集成测试和端到端检查钉住这些，升级 Synapse 时必须通过（`contracts/errors/README.md`）。
- R8 两个频率上限的计数在 WP10 的用量检查里，重启后清零；检查器现在不给剩余时间，`retry_in_ms` 是整个窗口（一天、一小时），比实际的长。
- R9 社群的频道只有半个 T17 的做法：别的服务器的人进社群时，他的名单重新问一次（WP2，`community/callbacks.py`）；本服务器的头一个用户进一个已经有很多人的社群时，不问里面的人，几千人要逐个问。所以在两台服务器删掉旧社群的频道之间换了手机、这时已经在新社群里的人，解不开后来的人在新频道里发的消息，直到自己发一条（Synapse 从加密消息里看到不认识的设备，会重新问）。

## 后续工作

- WP10 的检查器拒绝时给出剩余时间（`refuse(动作, retry_in_ms=…)`，`StateStore.expires_in_ms` 已经有了）。
- 别的工作包的测试都只建私聊模板的房间以后，开发环境改为两条规则默认都开，开关只留给对抗测试。
- 端到端检查放进每晚的流水线（WP0）。

<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# 0005 用量上限由掌握计数的子包执行，低档额度由 governance 统一给出

- 状态：提议
- 日期：2026-12-16
- 提出方：wp10
- 影响的工作包：wp10、wp1、wp2

## 背景

需求 R10-02 列出官方服务器要设上限的项目：每个账号能建立和加入的社群数，每个社群的成员数和频道数，每个账号的文件总量，注册、发消息、发私聊请求和“叫对方上线”的频率，数值由项目方在技术验证后确定。R10-03 要求密钥身份的新账号初始额度较低，使用一段时间后提高到和其他账号相同；计划的暂定值是注册后 7 天内为普通账号的五分之一。验收标准第 10 条：每一项超出时都被拒绝并返回对应的错误码，在后台调整数值后立即生效，密钥身份的新账号到期自动升档。

计划把用量检查定成公共部分的接口 `ctx.usage.check(账号, 动作)`，计数和账号分级由 WP10 实现。动手时发现三件事：

- 这些上限的计数大多已经在别的子包手里。WP2 建立社群时已经数着每个账号拥有的社群数（`community.max_owned`），频道数也是（`community.max_channels`），错误码 `USIR_COMMUNITY_LIMIT_EXCEEDED` 的 `limit` 取值里已经有加入的社群数和成员数，带着 `max` 告诉 App 上限是多少。WP1 发消息的频率在 Synapse 的 `check_event_allowed` 里按账号计数（#84），这是热路径，每条消息都要经过，不适合再做一次只答通过或拒绝的检查。
- 分级是“这一档的上限是多少”，不是通过或拒绝。
- 模块用服务账号代办的动作（建立社群、文件声明这类），Synapse 自己对被暂停账号的检查拦不住，因为发出请求的是服务账号。

## 决定

1. 每一项上限由掌握它的计数的子包执行，数值是那个子包的可调数值：

| 上限 | 执行方 | 可调数值和默认值 | 低档 | 超出时 |
| --- | --- | --- | --- | --- |
| 发消息的频率 | WP1，`common` | `common.messages_per_minute` 12，`common.message_burst` 10 | 两项各按低档取 | 429 `M_LIMIT_EXCEEDED` |
| 注册的频率 | WP1，`auth` | `auth.registrations_per_hour`，按网络地址 | 不适用 | 见 `client-auth.yaml` |
| 私聊请求 | WP10 计数，WP1 的 `dm` 放行前调检查（`dm.request`，新建私聊和再次邀请对方都算） | `governance.dm_requests_per_day` 30，每个账号每天 | 按低档取 | 403 `USIR_DM_REQUEST_LIMIT_EXCEEDED`，`retry_in_ms` 是窗口还剩多久（`errors/dm.yaml`） |
| 叫对方上线 | WP10 计数，WP1 的 `dm` 放行前调检查（`dm.nudge`，`target` 是对方） | `governance.nudges_per_hour` 3，每个账号对同一个人每小时 | 按低档取 | 403 `USIR_DM_NUDGE_LIMIT_EXCEEDED`，同上 |
| 中继每天的流量 | WP1，`relay`（按 coturn 的流量报告计数，[0011](0011-relay-traffic-cap.md)） | `relay.daily_mib` 2048（MiB），每个账号每个 UTC 日，手机和中继之间两个方向合计；0 不让用中继 | 按低档取 | 中继凭据答 429 `USIR_RELAY_QUOTA_EXCEEDED`，`retry_in_ms` 到下一个 UTC 日；正在经中继的会话被切断 |
| 每个账号拥有的社群数 | WP2 | `community.max_owned` 10 | 按低档取 | 403 `USIR_COMMUNITY_LIMIT_EXCEEDED`，`max` 报这个账号适用的值 |
| 每个账号加入的社群数 | WP2 | `community.max_joined` 200 | 按低档取 | 同上 |
| 每个社群的成员数 | WP2 | `community.max_members` 5000 | 不按低档（按社群算） | 同上 |
| 每个社群的频道数 | WP2 | `community.max_channels` 30 | 不按低档（按社群算） | 同上 |
| 每个账号的文件总量 | WP2 | WP2 定，计划建议 5 GB | 按低档取 | WP2 的错误码 |
| 每名成员在一个社群里的文件占用 | WP2 | WP2 定，计划建议 500 MB | 不按低档（按社群算） | WP2 的错误码 |

2. 低档额度由 `governance` 统一给出：`ctx.usage.scale(账号, 普通档的上限) -> int` 返回这个账号适用的整数上限（接口由 WP1 在 `common/usage.py` 定义，`governance` 装上实现）。账号 ID 是密钥身份的格式（`@k` 加 32 个字符，见 `contracts/formats/account-id.md`），并且 Synapse 记的注册时间（`creation_ts`）距今不到 `governance.low_tier_days`（默认 7）天的，在低档：上限取 `governance.low_tier_percent`（默认 20，最小 1）%，用整数向上取整，所以正数的上限至少为 1，0 仍是 0。其余账号原样返回。到期自动回到普通档，不用后台任务，也不用另建表。可调数值每次都现读，改了立即生效。

3. `ctx.usage.check(账号, 动作, **参数)` 由 `governance` 的检查器实现：
   1. 被暂停的账号，经过检查的动作一律答 403 `M_USER_SUSPENDED`（`admin-governance.yaml` 的 `suspendAccount`），是否暂停读 Synapse 的账号信息。所以模块用服务账号代办的入口都要在动手之前调检查：建立社群（`community.create`）、文件声明、中继凭据（`relay.credentials`）、私聊请求和叫对方上线。被暂停的账号还能做的事（登录、读、离开房间、撤回自己的消息）不走检查。用户自己经 Matrix 发出的事件，比如新建频道写空间的状态、审核人发邀请、加入，Synapse 已经拒绝被暂停的账号。Synapse 没有拒绝的有两样，由 `governance` 的 `suspended.py` 用同一个答复拒绝：改别人的成员状态（移出成员、解除拉黑、拒绝申请和收回邀请，在 Matrix 里和自己离开一样都是 `leave`），以及上传文件（暂停以前声明过的，和不用声明的小文件）。手机之间的消息照样放行，因为 App 读消息要靠它传密钥和回执；所以改过的 App 仍然能绕过服务器，在已经有的私聊里接着聊，对方可以拉黑它，停用以后也就不能了。
   2. 计数的只有上表中由 WP10 计数的两项。放行时计数，被拒的不计，所以调高上限立即有用；窗口从窗口里第一次计数开始。检查器拒绝时抛出 `UsageLimitExceeded`（`USIR_USAGE_LIMIT_EXCEEDED`），带着窗口还剩多少毫秒（`retry_in_ms`；上限是 0 时什么都不计，给一整个窗口）；调用方换成自己约定里的码，比如 `dm` 的两个码，把这个时间交给 App。计数放在 `ctx.state`，首版只有一个进程，放在内存里，重启后清零。
   3. 其他动作不计数，只做第 1 步。

## 理由

为什么不把所有计数都搬进用量检查：加入的社群数、成员数这类是状态，掌握它的是 WP2 的对账器，用量检查只能数“检查过几次”，数不出离开和被移出；发消息的频率在热路径上，已经有令牌桶。由执行方计数，数字只有一份，错误码还能带上 `max` 告诉 App 上限是多少。

为什么低档用整数而不是倍数：浮点乘法再向上取整会出错，`30 × 0.2` 在 Python 里是 `6.000000000000001`，取整成 7。`scale` 直接给整数，各子包不用各自处理取整。

为什么按账号 ID 和注册时间判断低档：账号 ID 的格式已经定死，看得出是不是密钥身份；注册时间 Synapse 本来就记着，读取有缓存。这样不需要 `auth` 在注册时另发通知，也不需要 `governance` 另存一张表，到期升档自然发生。代价是只有 U社 签发的两种账号 ID 能分出档位：开发环境和服务账号的 ID 不是这两种，都算普通档。

为什么暂停也放进用量检查：模块代办的动作由服务账号发出，Synapse 看到的是服务账号，不知道背后是被暂停的账号。每个这样的入口本来就要调用量检查，在这里统一拒绝，不用每个子包各查一次。

## 影响

- WP1：`common/usage.py` 加 `scale`（PR 85，检查器没有给出合理的整数时用普通档的上限并记错误日志），说明里写上被暂停的账号答 `M_USER_SUSPENDED`。发消息的频率两项各乘 `scale`。第二阶段的 `dm` 在私聊请求和叫对方上线放行之前调检查（#304 已接上，被拒时答 `errors/dm.yaml` 的两个码）。中继每天的流量上限乘 `scale`（#351，[0011](0011-relay-traffic-cap.md)）。测试替身加上注册时间和暂停状态。
- WP2：加 `community.max_joined` 和 `community.max_members`，按账号算的上限乘 `scale`；另一台服务器已在空间里时，它的成员加入挡不住，按 0002 的第二层由对账器事后处理。自己的 HTTP 入口在服务账号动手之前调检查。对账器替被暂停的成员加入时会被 Synapse 拒绝，当作跳过、下一轮再补。
- WP10：后台的账号页显示档位和升档时间（`admin-governance.yaml` 的 `Account.tier` 和 `tier_upgrade_ts`，取自 `governance` 的同一套判断）；各入口接入以后，每个入口补一条经接口的测试。默认值上线前由项目方确认。

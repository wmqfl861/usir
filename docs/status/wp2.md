# WP2 社群服务

- 阶段：第一阶段（到 G1）
- 更新时间：2026-12-16

## 做到哪一步

第一阶段的第二批：两台服务器上的测试和[验证报告 04（社群级操作的一致性）](../verification/04-community-consistency.md)，结论是通过。验证中发现并修好的问题：

- 对账器替成员发的加入、邀请和移出不再计入任何人的限速（`matrix.py` 经 Synapse 的成员处理器以 `ratelimit=False` 发出，钉在 Synapse 1.167.0）。服务账号本身的免限速由 WP1 在 PR 49 修好。
- 失败的成员操作在退避结束时重试，整轮失败的重试间隔从 2 秒起加倍；以前要等 30 分钟一次的全量对账。
- 收到变化时在库里记下社群有未完成的工作（升级脚本 `002_pending_passes.sql`），重启后先对账这些社群。启动对账结束时写一行日志，记社群数和耗时。
- 新的可调数值 `community.check_other_servers`（默认开）：关掉时本服务器不检查自己的用户写进其他服务器社群的内容，用来在测试里模拟没有 U社 模块的服务器。

两台服务器的测试在 `tests/e2e/wp2/`，运行方法见那里的 README。

第一批：对账器的最小实现和建立社群的接口（`usir_synapse/community/`）。

- 建立社群：`POST /_usir/client/v1/communities`。服务账号建房间版本 12 的空间，写入初始设置，把群主加入；对账器接着建综合聊天、群公告、群文件三个频道。检查保留期范围、每个账号能拥有的社群数、用量上限的接口，同一账号同时发起的第二个请求回 429。
- 对账器：从空间的当前状态算出每个频道应有的成员、权限等级、加入规则、加密、历史可见、名称和保留期事件，以服务账号的身份逐项执行。执行幂等，重启后先做一遍全量对账，此外每 30 分钟一遍（可调）。结果只在有变化时写回 `org.usir.community.status`。成员事件和权限事件带 `org.usir.cause`。
- 两层校验：本服务器用户写入的不合法事件在 `check_event_allowed` 里拒绝；其他服务器写入的由对账器核对，不执行、记下原因并改回已生效的内容。做法和理由见 [ADR 0002](../adr/0002-community-space-is-the-source-of-truth.md)。
- 已实现的管理操作：任命和撤销管理员、单人禁言（到期自动恢复，对象成为管理员时失效）和全员禁言、转让群主、更改加入方式（加密后不能改回自由加入）、新建和删除频道、解散社群。加密社群里没有发完的频道邀请记在对账结果里。
- 公共部分的接入：注销前的检查（还拥有社群的账号不能注销）、关闭社群的钩子、房间类别的判断、`server_info` 里的 `limits` 和 `retention` 两节。
- 接口约定：`org.usir.community.status` 的等待名单改为按人记录并设上限；`rejected` 加 `state_key`；`USIR_COMMUNITY_LIMIT_EXCEEDED` 也用于写入时的拒绝；`client-community.yaml` 用 `x-usir-server-info` 写明本包放进 `server_info` 的键。
- 测试：`tests/community/` 共 69 个，其中 6 个在真实的 Synapse 1.167.0 里运行（单台服务器）；`tests/e2e/wp2/` 有两台服务器上的 7 个测试和 2 个杀进程的测试。

## 下一步

1. 转让和解散的做法，包括其他服务器清除副本、释放额度；验证报告 07。
2. 保留期的按类别清除、清除后翻页、文件到期和额度的原型；验证报告 06。媒体部分要按认领列出社群的文件，供 WP10 的后台使用（`admin-governance.yaml`）。
3. 社群识别其他服务器上的社群之后告诉 WP10（目录要用）。
4. WP10 的建议：`org.usir.community.listing` 的 `category` 按目录的分类键格式校验，接口约定的改动单独开 PR。
5. 和 WP0 商量把 `tests/e2e/wp2` 接进每晚的流水线。

## 已经达到的验收标准

- 第 1 条（单台服务器）：空间和三个默认频道的权限等级、加入规则、标记事件和保留期事件。证据：`tests/community/test_reconciler.py::test_creating_a_community_sets_up_the_space_and_three_channels`；真实 Synapse 上的 `tests/community/test_synapse_community.py::test_a_new_community_has_its_space_and_three_channels`。

- 第 2 条：30 个频道上的移出、拉黑、禁言、任命管理员、全员禁言和更改加入方式，宽松限速和配置基线下都在 2.3 秒内全部一致；执行到一半用 SIGKILL 杀掉进程，重启后 1.3 秒补齐。证据：[验证报告 04](../verification/04-community-consistency.md)、`tests/e2e/wp2/test_restart.py`、`test_reconciler.py::test_a_pass_stopped_half_way_is_completed_after_a_restart`、`test_reconciler.py::test_after_a_restart_unfinished_communities_come_first`。
- 第 3 条：越权和格式不对的写入被拒绝；另一台服务器关掉检查后写入的对群主和管理员的禁言、格式不对的禁言，对账器不执行、写明原因并改回；群主不能直接改频道的权限和名称。证据：`tests/community/test_layer1.py`、`tests/e2e/wp2/test_federation.py::test_invalid_writes_of_a_server_without_checks_are_ignored_and_undone`、`test_synapse_community.py::test_layer_one_refuses_with_the_contract_codes`。
- 第 4 条：禁言在全部频道生效、到期恢复，对象在另一台服务器上时一样；对群主和管理员的禁言无效，另一台服务器的管理员写入的也一样；全员禁言时群主和管理员仍可发言。证据：`test_reconciler.py` 里的四个禁言测试、`tests/e2e/wp2/test_federation.py` 的禁言测试。
- 第 12 条：新建频道后本服务器的成员直接加入，其他服务器的成员收到邀请。5000 人的社群新建频道，本服务器的 4949 人 13 分钟内全部进入，另一台服务器的 50 人随后 11.4 秒内收到邀请。证据：`test_reconciler.py::test_a_new_channel_takes_in_everyone_at_once`、`tests/e2e/wp2/test_federation.py::test_a_new_channel_invites_the_members_of_the_other_server`、验证报告 04 的“5000 人的社群新建频道”。
- 第 13 条：另一台服务器上的成员加入、被移出、拉黑、解除拉黑和被禁言，各频道一致，耗时和本服务器的成员相同。证据：`tests/e2e/wp2/test_federation.py::test_members_of_the_other_server_follow_the_space`、验证报告 04 的表。

以下几条有了实现和测试，规模或时限的部分还没有全部测，算部分达到：
- 第 5 条：转让后两人的权限在空间和全部频道互换。证据：`test_reconciler.py::test_transferring_ownership_swaps_the_two_levels_everywhere`。
- 第 6 条（本服务器的部分）：解散后全体成员移出、房间删除、解散通知发出。证据：`test_reconciler.py::test_dissolving_removes_everyone_and_deletes_the_rooms`、`test_http_hooks.py::test_closing_a_community_dissolves_it`。
- 第 7 条：改为申请后审核后全部频道加密、新建频道也加密、改回自由加入被拒绝、对账器不代发已有频道的邀请。证据：`test_reconciler.py::test_switching_to_approval_encrypts_every_channel_and_keeps_new_members_waiting`、`test_layer1.py::test_an_encrypted_community_cannot_become_open_again`。社群预览接口在第二阶段。

## 没有解决的问题

- 大社群慢在 Synapse：社群包注册了 `check_event_allowed` 和 `on_new_event`，Synapse 就为每个事件取一遍整个房间的状态，受限加入时还要再取一遍。5000 人的频道里对账器每加一人 0.23 到 0.29 秒，每条消息 0.4 到 0.5 秒；推算 5000 人、30 个频道的社群每进来一人要忙 7 到 9 秒。默认的事件缓存（1 万条）装不下大社群同时在变的几个房间，会改从数据库读。建议 WP1 在配置基线里设 `event_cache_size`，并在验证 14 里定每个社群的上限；少取状态的办法放在第四阶段（验收标准 14）。详见验证报告 04 的发现 8。
- 另一台服务器的成员在大社群里每加入一个频道都要经社群的服务器远程加入，4500 人时每次 10 到 24 秒；大量设备变化引起的补取请求会被 `rc_federation` 限速，连带加入失败。见验证报告 04 的发现 9 和 10。
- Synapse 1.167.0 只要有模块注册了 `on_new_event`，每条新事件都会在 `synapse.logging.context` 里打出几条“Re-starting finished log context”警告。用一个什么都不做的 `on_new_event` 模块就能复现，是上游的问题，不影响功能，但日志量大（批量加人时每分钟 4000 多行）。社群包的 `on_new_event` 不等待任何操作，不再额外增加。可以在部署的日志配置里把这个日志器调到 ERROR。
- 对账器的成员操作用到 Synapse 的内部对象（成员处理器），升级 Synapse 时要由 `test_synapse_community.py::test_the_reconcilers_joins_and_invites_are_not_rate_limited` 把关。
- 配置基线下，审核人的频道邀请和成员接受邀请受 `rc_message` 限制，连续批准 10 人要 25 分钟。WP1 已决定调整配置基线，调整后重测。
- 另一台服务器的成员刚加入空间就加入频道时可能被受限规则拒绝，App 要稍等重试，见 issue #76（WP6）。
- 每个账号加入的社群数、每个社群的成员数这两项上限还没有接入，随第三阶段的用量上限一起做。

## 正在等什么

WP1 调整配置基线的 `rc_message`，不阻塞本包。

## 需要的真实凭据

无。

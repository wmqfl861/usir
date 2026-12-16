# WP2 社群服务

- 阶段：第一阶段（到 G1）
- 更新时间：2026-12-16

## 做到哪一步

第一阶段的第一批：对账器的最小实现和建立社群的接口（`usir_synapse/community/`）。

- 建立社群：`POST /_usir/client/v1/communities`。服务账号建房间版本 12 的空间，写入初始设置，把群主加入；对账器接着建综合聊天、群公告、群文件三个频道。检查保留期范围、每个账号能拥有的社群数、用量上限的接口，同一账号同时发起的第二个请求回 429。
- 对账器：从空间的当前状态算出每个频道应有的成员、权限等级、加入规则、加密、历史可见、名称和保留期事件，以服务账号的身份逐项执行。执行幂等，重启后先做一遍全量对账，此外每 30 分钟一遍（可调）。结果只在有变化时写回 `org.usir.community.status`。成员事件和权限事件带 `org.usir.cause`。
- 两层校验：本服务器用户写入的不合法事件在 `check_event_allowed` 里拒绝；其他服务器写入的由对账器核对，不执行、记下原因并改回已生效的内容。做法和理由见 [ADR 0002](../adr/0002-community-space-is-the-source-of-truth.md)。
- 已实现的管理操作：任命和撤销管理员、单人禁言（到期自动恢复，对象成为管理员时失效）和全员禁言、转让群主、更改加入方式（加密后不能改回自由加入）、新建和删除频道、解散社群。加密社群里没有发完的频道邀请记在对账结果里。
- 公共部分的接入：注销前的检查（还拥有社群的账号不能注销）、关闭社群的钩子、房间类别的判断、`server_info` 里的 `limits` 和 `retention` 两节。
- 接口约定：`org.usir.community.status` 的等待名单改为按人记录并设上限；`rejected` 加 `state_key`；`USIR_COMMUNITY_LIMIT_EXCEEDED` 也用于写入时的拒绝；`client-community.yaml` 用 `x-usir-server-info` 写明本包放进 `server_info` 的键。
- 测试：`tests/community/` 共 63 个，其中 5 个在真实的 Synapse 1.167.0 里运行（单台服务器）。

## 下一步

1. 两台服务器的集成测试，放在 0A 建好的联邦开发环境里：其他服务器的成员加入、被移出、被禁言，其他服务器的管理员写入不合法的设置。
2. “社群级操作的一致性”的验证报告（`docs/verification/04-*`）：30 个频道、连续批准 10 人、5000 人时新建频道，执行到一半杀掉进程再重启，并实测 `on_new_event` 的开销。
3. 转让和解散的做法，包括其他服务器清除副本、释放额度；验证报告 07。
4. 保留期的按类别清除、清除后翻页、文件到期和额度的原型；验证报告 06。

## 已经达到的验收标准

- 第 1 条（单台服务器）：空间和三个默认频道的权限等级、加入规则、标记事件和保留期事件。证据：`tests/community/test_reconciler.py::test_creating_a_community_sets_up_the_space_and_three_channels`；真实 Synapse 上的 `tests/community/test_synapse_community.py::test_a_new_community_has_its_space_and_three_channels`。

以下几条有了实现和测试，规模、跨服务器或时限的部分还没有测，算部分达到：

- 第 2 条：执行到一半停下、重启后补齐。证据：`test_reconciler.py::test_a_pass_stopped_half_way_is_completed_after_a_restart`。30 个频道、30 秒内一致还没有实测。
- 第 3 条：越权和格式不对的写入被拒绝，其他服务器的管理员写入的不合法禁言不执行、写明原因并改回；群主不能直接改频道的权限和名称。证据：`tests/community/test_layer1.py`、`test_reconciler.py::test_a_remote_admins_mute_of_the_owner_is_rejected_and_undone`、`test_synapse_community.py::test_layer_one_refuses_with_the_contract_codes`。
- 第 4 条：禁言在全部频道生效、到期恢复，对群主和管理员的禁言无效，全员禁言时群主和管理员仍可发言。证据：`test_reconciler.py` 里的四个禁言测试、`test_synapse_community.py::test_members_follow_the_space_and_a_mute_silences_them`。其他服务器上的成员被禁言要等两台服务器的测试。
- 第 5 条：转让后两人的权限在空间和全部频道互换。证据：`test_reconciler.py::test_transferring_ownership_swaps_the_two_levels_everywhere`。
- 第 6 条（本服务器的部分）：解散后全体成员移出、房间删除、解散通知发出。证据：`test_reconciler.py::test_dissolving_removes_everyone_and_deletes_the_rooms`、`test_http_hooks.py::test_closing_a_community_dissolves_it`。
- 第 7 条：改为申请后审核后全部频道加密、新建频道也加密、改回自由加入被拒绝、对账器不代发已有频道的邀请。证据：`test_reconciler.py::test_switching_to_approval_encrypts_every_channel_and_keeps_new_members_waiting`、`test_layer1.py::test_an_encrypted_community_cannot_become_open_again`。社群预览接口在第二阶段。
- 第 12 条：新建频道后本服务器的成员直接加入，其他服务器的成员收到邀请。证据：`test_reconciler.py::test_a_new_channel_takes_in_everyone_at_once`。5000 人时的耗时还没有实测。

## 没有解决的问题

- Synapse 1.167.0 只要有模块注册了 `on_new_event`，每条新事件都会在 `synapse.logging.context` 里打出几条“Re-starting finished log context”警告。用一个什么都不做的 `on_new_event` 模块就能复现，是上游的问题，不影响功能，但会增加日志量。可以在部署的日志配置里把这个日志器调到 ERROR，验证 04 时一并评估。
- 对账器的规则目前只在模拟的 Synapse 和单台真实 Synapse 上验证过，跨服务器的行为（远端加入、远端管理员的写入）要等两台服务器的测试。
- 每个账号加入的社群数、每个社群的成员数这两项上限还没有接入，随第三阶段的用量上限一起做。

## 正在等什么

无。

## 需要的真实凭据

无。

# WP2 社群服务

- 阶段：第一阶段（到 G1）
- 更新时间：2026-12-16

## 做到哪一步

第一阶段的三项验证都有了结论，都是通过：[验证报告 04（社群级操作的一致性）](../verification/04-community-consistency.md)、[验证报告 06（保留期、文件到期和额度）](../verification/06-retention-and-quota.md)、[验证报告 07（转让群主和解散社群）](../verification/07-transfer-and-dissolve.md)。

第三批：保留期和文件（`usir_synapse/retention/`、`usir_synapse/media/`），以及转让和解散在两台服务器上的验证。

- 保留期：按房间类别算出本服务器的有效保留期（聊天频道按社群的设置、在本服务器的范围内收紧；群公告、群文件和空间不按时间清除；私聊 `retention.dm_days`；其他房间 `retention.other_days`），每小时一轮调用 `purge_history`，带上本服务器用户的消息，两路并行。经联邦回来的过期消息在 `check_event_for_spam` 里拒绝，挡住清除后的回填。每轮一行只有数字的日志。
- 别的服务器上的社群：在状态还在时记下每个副本属于哪个社群、哪个社群已经解散（升级脚本 `retention/migrations/001_copies.sql`），解散后删除全部副本。只是成员都退出了的副本不删，和计划不同，见 issue #137。
- 文件：预留之后声明（四项上限）、上传时核对大小、发出后确认，24 小时没有确认的删除；聊天频道和私聊的文件随消息到期，群文件和群公告的不到期；没有声明的上传归入系统类别（20 MB、每天 1 GB、30 天）；按社群、成员和账号统计的占用；释放、按声明列出，以及给 WP10 后台的 `GET /_usir/admin/v1/communities/{space_id}/media`。文件被治理后台删除时经 `media_deleted` 归还额度。
- 对账器：解散时对方的服务器已经删了副本、成员已经退出，踢人被拒算作完成。
- 接口约定：`server_info.retention` 加可选的 `dm_days`。
- 测试：`tests/retention/` 29 个、`tests/media/` 20 个、`tests/community/` 73 个，其中 13 个在真实的 Synapse 1.167.0 里运行；`tests/e2e/wp2/test_retention.py` 在两台服务器上压缩时间测清除、清除后翻页、文件到期、转让和解散，`purge_scale.py` 测一轮清除的耗时。

第二批：两台服务器上的测试和[验证报告 04（社群级操作的一致性）](../verification/04-community-consistency.md)，结论是通过。验证中发现并修好的问题：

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

1. 第二阶段里不依赖未定接口的部分：自由加入和申请后审核两种方式下的跨服务器加入、社群预览接口和 `join_info`（放行前问 `ctx.policy`，WP10 的 PR 118），文件确认时用 WP1 新加的按编号读事件（PR 130）核对事件存在、发送者是声明者。
2. issue #137：成员都退出了的社群、解散时连不上的服务器上的副本，定期向社群的服务器确认社群还在不在（第三阶段，和解散、关闭社群一起）。
3. WP10 的建议：`org.usir.community.listing` 的 `category` 按目录的分类键格式校验，接口约定的改动单独开 PR。
4. 每个账号加入的社群数、每个社群的成员数两项上限，随第三阶段的用量上限一起接入。
5. 和 WP0 商量把 `tests/e2e/wp2` 接进每晚的流水线。`test_retention.py` 会改两台服务器的可调数值并各重启一次，约两分钟。

## 已经达到的验收标准

- 第 1 条（单台服务器）：空间和三个默认频道的权限等级、加入规则、标记事件和保留期事件。证据：`tests/community/test_reconciler.py::test_creating_a_community_sets_up_the_space_and_three_channels`；真实 Synapse 上的 `tests/community/test_synapse_community.py::test_a_new_community_has_its_space_and_three_channels`。
- 第 2 条：30 个频道上的移出、拉黑、禁言、任命管理员、全员禁言和更改加入方式，宽松限速和配置基线下都在 2.5 秒内全部一致；执行到一半用 SIGKILL 杀掉进程，重启后 1.4 秒补齐。证据：[验证报告 04](../verification/04-community-consistency.md)、`tests/e2e/wp2/test_restart.py`、`test_reconciler.py::test_a_pass_stopped_half_way_is_completed_after_a_restart`、`test_reconciler.py::test_after_a_restart_unfinished_communities_come_first`。
- 第 3 条：越权和格式不对的写入被拒绝；另一台服务器关掉检查后写入的对群主和管理员的禁言、格式不对的禁言，对账器不执行、写明原因并改回；群主不能直接改频道的权限和名称。证据：`tests/community/test_layer1.py`、`tests/e2e/wp2/test_federation.py::test_invalid_writes_of_a_server_without_checks_are_ignored_and_undone`、`test_synapse_community.py::test_layer_one_refuses_with_the_contract_codes`。
- 第 4 条：禁言在全部频道生效、到期恢复，对象在另一台服务器上时一样；对群主和管理员的禁言无效，另一台服务器的管理员写入的也一样；全员禁言时群主和管理员仍可发言。证据：`test_reconciler.py` 里的四个禁言测试、`tests/e2e/wp2/test_federation.py` 的禁言测试。
- 第 5 条：转让后原群主在空间和全部频道都没有管理权限，7 种管理操作都被拒绝，新群主都能做，之后新建的频道也跟着新群主；两台服务器上看到的权限 1.2 秒内换好。证据：[验证报告 07](../verification/07-transfer-and-dissolve.md)、`tests/e2e/wp2/test_retention.py::test_after_a_transfer_the_old_owner_has_no_rights_left`、`test_reconciler.py::test_transferring_ownership_swaps_the_two_levels_everywhere`、`test_layer1.py::test_ownership_goes_only_to_members_of_this_server`。
- 第 6 条：解散后全体成员移出、房间删除、目录下架的钩子被调用；另一台服务器删除全部副本（包括群公告和群文件）、删除文件、归还额度。证据：验证报告 07、`tests/e2e/wp2/test_retention.py::test_dissolving_removes_everyone_and_the_other_server_drops_its_copies`、`test_reconciler.py::test_dissolving_removes_everyone_and_deletes_the_rooms`、`tests/retention/test_retention.py::test_after_a_dissolution_every_copy_goes_even_once_its_state_is_gone`、`tests/media/test_media.py::test_files_in_another_servers_community_count_and_go_with_its_copy`、`test_http_hooks.py::test_closing_a_community_dissolves_it`。
- 第 8 条：聊天频道、群公告、群文件、私聊和其他房间按各自的规则清除，本服务器用户的消息一起清除；聊天频道的文件随消息到期，群文件留着。私聊的天数要等 WP1 的私聊分类接上才和“其他房间”分开（默认都是 3 天）。证据：[验证报告 06](../verification/06-retention-and-quota.md)、`tests/e2e/wp2/test_retention.py` 的前两个测试、`tests/retention/test_retention.py`、`tests/media/test_media.py::test_chat_and_dm_files_expire_with_their_messages`、真实 Synapse 上的 `tests/retention/test_synapse_retention.py::test_chat_channels_are_purged_by_the_communitys_days`。
- 第 9 条：hs2 保留 3 天、hs1 保留 20 天，hs2 先清除；hs2 的成员向前翻页拿不到过期的消息，hs1 补回来的事件在 hs2 上存成没有内容的事件，下一轮删掉。证据：验证报告 06、`tests/e2e/wp2/test_retention.py::test_each_server_purges_by_its_range_and_paging_back_brings_nothing_back`、`tests/retention/test_retention.py::test_expired_events_from_other_servers_are_refused`。
- 第 10 条：四项上限、24 小时没有确认的删除并归还额度、系统类别的三条限制。证据：验证报告 06、`tests/media/test_media.py::test_the_four_limits`、`test_unconfirmed_claims_expire_and_give_the_quota_back`、`test_uploads_without_a_declaration_are_the_system_category`、`test_system_files_go_after_their_days`，真实 Synapse 上的 `tests/media/test_synapse_media.py`。
- 第 12 条：新建频道后本服务器的成员直接加入，其他服务器的成员收到邀请。5000 人的社群新建频道，本服务器的 4949 人 13 分钟内全部进入，另一台服务器的 50 人随后 11.4 秒内收到邀请。证据：`test_reconciler.py::test_a_new_channel_takes_in_everyone_at_once`、`tests/e2e/wp2/test_federation.py::test_a_new_channel_invites_the_members_of_the_other_server`、验证报告 04 的“5000 人的社群新建频道”。
- 第 13 条：另一台服务器上的成员加入、被移出、拉黑、解除拉黑和被禁言，各频道一致，耗时和本服务器的成员相同。证据：`tests/e2e/wp2/test_federation.py::test_members_of_the_other_server_follow_the_space`、验证报告 04 的表。

以下几条有了实现和测试，还缺第二或第三阶段的部分，算部分达到：
- 第 7 条：改为申请后审核后全部频道加密、新建频道也加密、改回自由加入被拒绝、对账器不代发已有频道的邀请。证据：`test_reconciler.py::test_switching_to_approval_encrypts_every_channel_and_keeps_new_members_waiting`、`test_layer1.py::test_an_encrypted_community_cannot_become_open_again`。社群预览接口在第二阶段。
- 第 11 条：上传者和群主能释放文件，别人释放不了；群主按声明列出社群的文件和每名成员的占用，普通成员不能列出。管理员的同样权限还没有单独的测试。证据：`tests/media/test_media.py::test_files_are_released_by_their_uploader_or_the_communitys_admins`、`test_the_owner_lists_the_communitys_files`。文件在另一台服务器上时看到消息被删除就释放，在第三阶段。

## 没有解决的问题

- 大社群慢在 Synapse：社群包注册了 `check_event_allowed` 和 `on_new_event`，Synapse 就为每个事件取一遍整个房间的状态，受限加入时还要再取一遍。5000 人的频道里对账器每加一人 0.23 到 0.29 秒，每条消息 0.4 到 0.5 秒；推算 5000 人、30 个频道的社群每进来一人要忙 7 到 9 秒。默认的事件缓存（1 万条）装不下大社群同时在变的几个房间，会改从数据库读。建议 WP1 在配置基线里设 `event_cache_size`，并在验证 14 里定每个社群的上限；少取状态的办法放在第四阶段（验收标准 14）。详见验证报告 04 的发现 8。
- 另一台服务器的成员在大社群里每加入一个频道都要经社群的服务器远程加入，4500 人时每次 10 到 24 秒；大量设备变化引起的补取请求会被 `rc_federation` 限速，连带加入失败。见验证报告 04 的发现 9 和 10。
- Synapse 1.167.0 只要有模块注册了 `on_new_event`，每条新事件都会在 `synapse.logging.context` 里打出几条“Re-starting finished log context”警告。用一个什么都不做的 `on_new_event` 模块就能复现，是上游的问题，不影响功能，但日志量大（批量加人时每分钟 4000 多行）。社群包的 `on_new_event` 不等待任何操作，不再额外增加。可以在部署的日志配置里把这个日志器调到 ERROR。
- 对账器的成员操作用到 Synapse 的内部对象（成员处理器），升级 Synapse 时要由 `test_synapse_community.py::test_the_reconcilers_joins_and_invites_are_not_rate_limited` 把关。
- 另一台服务器的成员刚加入空间就加入频道时可能被受限规则拒绝，App 要稍等重试，见 issue #76（WP6）。
- 每个账号加入的社群数、每个社群的成员数这两项上限还没有接入，随第三阶段的用量上限一起做。
- 成员都退出了的社群不删副本，群文件和额度留着，和计划不同（按需求文档 R06-31 做）；这台服务器之后看不到群主删除文件，也看不到解散。解散时连不上的服务器也会留下副本。见 issue #137 和验证报告 07 的发现 4。
- 私聊房间还没有子包认作私聊（WP1 的 dm 子包在第二阶段），暂时按 `retention.other_days` 清除；`retention.dm_days` 要等分类接上才单独生效。私聊的文件按声明的类别到期，不受影响。
- 一轮清除对没有新消息的房间也调用一次清除接口，每个房间每路约 41 毫秒；房间多时跳过没有新事件的房间，放在第四阶段。30 个频道都满 5000 人时一轮清除的耗时是按 3 个频道的实测推算的（验证报告 06）。
- 加密房间里确认文件时核对不了事件是不是真带着这个文件，滥用的上限是四项额度。同一个账号的声明在一个进程里排队，Synapse 拆成多个进程时要改用数据库里的检查。
- Synapse 的任务调度偶尔让新排上的清除等到下一分钟才开始，两路并行之后没有再看到；每轮的日志记下耗时一秒以上的房间。

## 正在等什么

不停工。`retention.dm_days` 对私聊生效要等 WP1 的私聊分类（第二阶段），在那之前私聊按 `retention.other_days` 清除，默认值相同。issue #137 等审核线程在 G1 汇总时确认。

## 需要的真实凭据

无。

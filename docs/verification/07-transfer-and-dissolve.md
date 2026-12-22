# 07 转让群主和解散社群

- 负责方：wp2（配合：wp6）
- 状态：已有结论
- 结论：通过
- 日期：2026-12-16

## 要回答的问题和通过标准

需求文档验证表的这一项（R15-24）：转让后原群主没有管理权限。主方案已经由服务账号充当建房者；不达标时的备选是转让时换一批新房间。

开发计划“工作包”页给这一项定的范围：全部，包括解散后其他服务器清除副本并释放额度。对应 WP2 的验收标准：

- 第 5 条：转让群主后，原群主在空间和全部频道里都没有管理权限，新群主可以执行全部管理操作。
- 第 6 条：解散社群后，全体成员被移出，房间在本服务器上删除，目录下架的钩子被调用。另一台有成员参与的服务器随后清除这个社群的全部房间并释放文件额度，包括群公告和群文件。

相关的需求：R06-20（转让只限账号在同一台服务器上的成员，做法是对调两人的权限）、R06-22（解散后在各服务器上停止收发消息并从目录下架，其他 U社 服务器发现社群已经解散后清除副本并释放文件额度，被修改过的服务器无法强制）。

G1 之前要拿到的结论：由服务账号建房、转让时对调权限，能不能让原群主不留任何管理权限；解散能不能传到其他服务器，让它们删掉副本、释放额度。

## 做法

### 实现

**转让**。社群的房间都由社群服务器的服务账号建立（房间版本 12，建房者的权限不能收回，所以由服务账号而不是群主来当），群主和管理员的权限只来自权限事件里的 `users`。群主把社群设置 `org.usir.community.settings` 里的 `owner` 改成另一名成员（C4）。第一层检查（`check_event_allowed`）只接受本服务器上、已经在社群里的成员，其他的回 403 `USIR_COMMUNITY_UNSUPPORTED_CHANGE`。对账器随后在空间和每个频道里把新群主设为 90，把原群主从 `users` 里去掉，原群主回到普通成员的 0；之后新建的频道按新群主建。新群主原来是管理员的，服务账号同时把他从管理员名单 `org.usir.community.roles` 里去掉，否则他再把社群转让出去以后又变回管理员（2026-12-22 补上，WP6 发现；两台服务器的测试和 `tests/community/test_reconciler.py::test_an_admin_who_became_owner_keeps_no_rights_after_handing_on` 核对）。

**解散**。群主写入解散标记 `org.usir.community.dissolved`（只有群主的 90 能写）。社群服务器上的对账器：

1. 把社群记为“解散中”，不再重建，并调用公共部分的钩子 `community_dissolved`：目录部分（WP10）撤下上架，媒体部分释放这个社群在本服务器上的全部声明、删除文件。
2. 把全体成员移出每个频道并删除频道，再移出空间里的全体成员、删除空间。删除经 Synapse 的管理接口 `DELETE /_synapse/admin/v2/rooms/{room}`，连同历史一起清除。有成员没移出去时不删，重试的那一轮再来。
3. 治理后台的关闭社群（WP10 的 `closeCommunity`）经公共部分的钩子走同一条路。

**其他服务器上的副本**（`usir_synapse/retention/copies.py`、`purger.py`）。另一台 U社 服务器（下面以 hs2 为例）要在解散后删掉自己保存的副本，难点是到那时它往往已经认不出这些房间：社群服务器删房间之前先移出全体成员，而 hs2 上一旦没有本服务器的用户留在房间里，Synapse 就丢掉这个房间的当前状态（发现 1）。所以 hs2 事先记下它需要的两件事，存在 `usir_retention_copies` 和 `usir_retention_dissolved` 两张表（升级脚本 `retention/migrations/001_copies.sql`）：

- 每个副本属于哪个社群：每轮清除时记，本服务器的用户被别的服务器移出房间时也记。
- 社群已经解散：解散标记从社群的服务器传来时记。

两件事都在 `check_event_for_spam` 里记。Synapse 对经联邦收到的每个事件在存下之前调用它，这时房间的状态还是移出之前的。它也在 Synapse 按房间规则检查事件之前，所以模块自己核对：解散标记的发送者要在空间里，并且按空间的权限等级能写这个事件。之后的一轮清除（每小时一轮）删除这个社群的全部副本，群公告和群文件也在内；媒体部分在下一次到期检查（每 10 分钟）时，释放本服务器的用户在这个社群里的全部声明、删除文件，额度归还。

解散标记到不了的两种情形（发现 4）另有办法：对留着副本的每个社群，hs2 每天向社群的服务器取一次 `join_info`，对方答已经解散（410 `USIR_COMMUNITY_DISSOLVED`）就照收到标记处理（`usir_synapse/retention/existence.py`）。

只有解散会删除副本。本服务器的成员只是都退出了的社群，副本留着，消息按时间清除，本服务器用户上传的群文件也留着（群文件保留到群主删除为止，R06-31）。这一点和计划不同，见[验证报告 06](06-retention-and-quota.md) 的发现 4 和 issue #137。

### 检查

1. 两台服务器上的测试 `tests/e2e/wp2/test_retention.py` 的后两个，环境同验证 06（压缩时间：清除每 5 秒一轮，文件的到期检查每 5 秒一次），在提交 cab1d68 上跑。社群建在 hs1。
   - 转让：hs1 上的群主把社群转给 hs1 上的另一名成员，hs2 上有一名成员。等两台服务器上看到的 4 个房间的权限都换好，原群主再做 7 件事：改社群设置、任命管理员、改频道清单、写入解散标记、移出成员、在群公告里发言、删除别人的消息。新群主做同样的事，外加新建一个频道、把原群主移出，最后解散。
   - 解散：hs2 上的成员往群文件里发一个文件，群主在群公告里发言，然后解散。看 hs1 删除 4 个房间、hs2 删除 4 个副本、hs2 上的成员不再在这些房间里、文件不能再下载、账号的占用回到 0。
2. 单元测试，模拟的 Synapse：
   - 转让：`tests/community/test_reconciler.py::test_transferring_ownership_swaps_the_two_levels_everywhere`，`tests/community/test_layer1.py::test_ownership_goes_only_to_members_of_this_server`。
   - 社群服务器上的解散：`test_reconciler.py::test_dissolving_removes_everyone_and_deletes_the_rooms`（钩子被调用、全体成员移出、房间删除），`test_reconciler.py::test_a_kick_refused_because_the_member_just_left_counts_as_done`，`tests/community/test_http_hooks.py::test_closing_a_community_dissolves_it`，WP10 的 `tests/directory/test_submitter.py::test_dissolving_and_closing_are_submitted`（目录撤下上架）。
   - 其他服务器上的副本：`tests/retention/test_retention.py::test_after_a_dissolution_every_copy_goes_even_once_its_state_is_gone`、`test_copies_go_when_the_community_was_dissolved`、`test_a_marker_from_someone_who_may_not_write_it_dissolves_nothing`、`test_copies_that_this_servers_users_left_stay_and_lose_their_messages_by_time`、`test_this_servers_own_communities_are_never_deleted_as_copies`。
   - 文件：`tests/media/test_media.py::test_a_dissolved_community_releases_its_files`、`test_files_in_another_servers_community_count_and_go_with_its_copy`。

## 数据

原始数据在 `tests/e2e/wp2/results/2026-12-16/e2e-retention-loose.txt`。计时从写入设置或解散标记的请求返回开始。

### 转让（验收标准 5）

| 检查 | 结果 |
| --- | --- |
| hs1 和 hs2 上看到的 4 个房间的权限：新群主 90，原群主不在 `users` 里 | 1.2 秒 |
| 原群主改社群设置、任命管理员、改频道清单、写入解散标记、移出成员、在群公告里发言、删除别人的消息 | 7 件都被拒绝（403） |
| 新群主改社群设置、任命管理员、新建频道、在群公告里发言、删除消息、移出原群主、解散 | 都成功；新频道里新群主是 90，原群主不在 `users` 里 |

### 解散（验收标准 6）

| 检查 | 解散后多久 |
| --- | --- |
| hs1 删除 4 个房间 | 2.3 秒 |
| hs2 删除 4 个副本（包括群公告和群文件），hs2 的成员不再在其中 | 3.3 秒 |
| hs2 删除 hs2 的成员发在群文件里的文件 | 10.9 秒 |
| hs2 上这个账号的占用回到 0 | 随后 |

这是压缩时间下的数。正式的设置下，hs2 在解散后的下一轮清除删除副本（最多 1 小时），再在下一次到期检查释放文件（最多再 10 分钟）。

## 发现和处理

1. **没有本服务器用户的房间，Synapse 会丢掉它的当前状态。** 最后一个本服务器的用户离开房间后，Synapse 删除这个房间的当前状态，只留房间的建立者。社群服务器解散时先移出全体成员，所以 hs2 收到解散标记、要删副本时，已经认不出哪些房间属于这个社群。早先的实现在端到端测试里能通过，靠的是副本类别 10 分钟的缓存；缓存没有命中的一次，hs2 没有删除副本，测试超时失败。现在改为在状态还在时把需要的东西记进库里（见“做法”），模拟的 Synapse 也照这个行为丢状态，回归测试 `test_after_a_dissolution_every_copy_goes_even_once_its_state_is_gone`。
2. **另一台服务器可能先删了副本。** hs2 看到解散标记就可能删副本，它的成员随之退出；hs1 的对账器再移出这名成员时得到 403，以前记成警告并重试。现在对方已经不在房间里时算作完成，回归测试 `test_a_kick_refused_because_the_member_just_left_counts_as_done`。
3. **解散标记要自己核对写入者。** `check_event_for_spam` 在 Synapse 按房间规则检查事件之前调用，所以模块只认空间里有权限写解散标记的人写的标记；不在空间里的人、权限不够的成员写的都不算，回归测试 `test_a_marker_from_someone_who_may_not_write_it_dissolves_nothing`。
4. **解散时连不上的服务器留下副本。** 社群服务器移出全体成员后马上删除房间。解散时连不上的那台服务器恢复以后，已经收不到这些房间的事件，副本和它的用户上传的文件都留着，在那台服务器上的成员看来社群还在，只是收不到别人的消息。成员在解散前就都退出了的服务器也一样，看不到解散。第三阶段已改（issue #137 里提的做法）：留着副本的服务器每天经公开接口 `join_info` 问一次社群的服务器，启动后也很快问一次，答已经解散就在下一轮清除删掉副本，文件随后释放。社群的服务器长期保留解散的记录，什么时候问都答得出。只认“已经解散”这一种回答：对方连不上，或者答不认识这个社群（比如那台服务器重装过），都不删，因为别的服务器上的成员可能还在里面聊天。不打交道的服务器不问。一次最多问 20 个社群，一分钟一次，等得最久的先问；同一台服务器这次没有回答，它的其他社群下次再问。两台服务器上的测试 `tests/e2e/wp2/test_retention.py::test_a_server_that_missed_the_dissolution_drops_its_copies_after_asking` 把两种情形都走一遍：hs2 停着的时候 hs1 解散两个社群，其中一个社群里 hs2 的成员事先已经退出，hs2 启动以后副本、文件和额度都清掉。
5. **原群主留在社群里。** 转让后原群主是普通成员，可以自己退出；转让本身只改权限，不改成员。

## 结论

通过，不需要改用备选方案（转让时换一批新房间）。

- 房间由服务账号建立，转让就是对调两人的权限：两台服务器上看到的空间和全部频道 1.2 秒内都换好，原群主的 7 种管理操作都被拒绝，新群主都能做，之后新建的频道也跟着新群主。转让给其他服务器的成员在写入时就被拒绝。
- 解散后社群服务器移出全体成员、删除全部房间、调用目录下架的钩子；另一台有成员参与的 U社 服务器删除全部副本，群公告和群文件也在内，并删除它的用户上传的文件、归还额度。被修改过的服务器无法强制，需求文档已经写明。

对其他工作包的影响：WP6 的 App 转让时只列出账号在同一台服务器上的成员（写入时也会被拒），解散写入解散标记；解散后房间从服务器上消失，手机上已有的内容由 App 的存档保留（R06-22）。WP10 的目录经 `community_dissolved` 撤下上架，已经接好。

## 复现命令

```sh
tools/dev/env.sh up
cd server/synapse-modules
python3 -m pytest -q tests/community tests/retention tests/media
cd ../../tests/e2e/wp2
python3 -m pytest -q -s -p no:cacheprovider test_retention.py -k "transfer or dissolving or missed"
```

`test_retention.py` 开始时改两台服务器的可调数值、各重启一次，结束后复原，不适合和别的测试同时跑。

## 留到 G1 之后补的部分

- 两台服务器的测试接进每晚的流水线（流水线归 WP0）。

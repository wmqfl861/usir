# WP2 社群服务

- 阶段：第四阶段（第一阶段已经做完，G1 还没到，先做第二到第四阶段里不依赖未定接口的部分）
- 更新时间：2027-01-02

## 做到哪一步

第一阶段的三项验证都有了结论，都是通过：[验证报告 04（社群级操作的一致性）](../verification/04-community-consistency.md)、[验证报告 06（保留期、文件到期和额度）](../verification/06-retention-and-quota.md)、[验证报告 07（转让群主和解散社群）](../verification/07-transfer-and-dissolve.md)。

第五十三批（第四阶段）：新建频道时，本服务器的人一批批一起进；加密的社群里群主和管理员最后进（验证报告 04 的发现 40）。

- 问题：成员一个接一个进新频道，300 人约一分钟，5000 人十多分钟。加密的社群里，先进去的人这时说的话，后进去的人永远读不出来（#1706，WP8 查到的）。
- 现在 300 人 5 秒，5000 人 51 秒（`usir_synapse/community/together.py`）；群主和管理员等别人都进了、邀请也发了才进，别的服务器迟迟不答时不一直等它。App 不用改。
- 服务器加第 36 版。测试写在发现 40 里。

第五十二批（第四阶段）：清除过旧消息以后，服务器还记得哪里缺消息（验证报告 06 的发现 12）。

- 问题：服务器停了一两个小时，或者和别处断开过，少收的消息要等有人往回翻才去要。Synapse 清除一个房间的旧消息时，把“还缺哪些”忘了，以后再也没有人去要，前后两段直接连在一起。写“还补不到消息的地方有记号”的约定时查到的。
- 现在清除以后照样记着（`usir_synapse/retention/gaps.py`），翻到那里就补回来；按期删掉的不算缺的。App 不用改。
- 服务器加第 33 版。测试：`tests/retention/test_gaps.py`，两台真的服务器上的 `tests/retention/test_synapse_gaps.py`。

第五十一批（第四阶段）：数据库短短地出一次错以后，该做的马上接着做（验证报告 04 的发现 39）。

- 问题：磁盘满了几秒，或者数据库正在重启，那一刻的任命、撤销、禁言没有写进每个频道，要等最多半小时。WP0 查到的。
- 现在两秒以后就再试。给做随机操作的程序加上“磁盘满了几秒”，又查到三处同类的：新开的频道没有人进得去，申请人写的回答没有删掉，解散的社群里有的频道权限没有收回去。照着代码又找到一处。都改了，App 不用改。
- 服务器加第 32 版。测试写在发现 39 里。做随机操作的程序每晚也有磁盘满的时候；它还少放过一种情形（冻结的权限正在写下去时，同一刻的邀请和加入都不算数，被邀请的人那里留着一个没有用的邀请），1 月 2 日红过一次，改好了。

第五十批（第四阶段）：另一台服务器关着的时候谢绝邀请、撤回申请、解散社群，它回来以后也知道了（验证报告 04 的发现 37、38）。

- 问题：第四十九批里还差的一处。自己这边算数，对方的服务器一直显示“已邀请”“申请中”，私聊请求也一样，因为只告诉它一次。
- 现在没有告诉成的记在库里，等它回来再告诉（`usir_synapse/common/withdrawals.py`，WP1 同意放在 `common/`）。原来的 `community/withdrawals.py` 只管撤回申请，并了进去。App 不用改。
- 申请人、被邀请的人的服务器上还有别人在社群里时，有两种谢绝、撤回原来不算数或者被拒绝，也一起改了（发现 37 的后两段）。
- 社群解散的时候另一台服务器关着，它回来以后来问，原来答 403，那边的人一直还在里面；现在解散了的社群也答。
- 服务器加第 30 版，数据库加一张小表 `usir_common_withdrawals`。测试：`tests/common/test_withdrawals.py`；两台真的服务器上多一条 `test_synapse_two_servers.py::test_who_declined_while_the_other_server_was_away_is_not_waited_for_once_it_is_back`，原来那一条 `test_what_goes_to_a_server_for_the_first_time_is_there_once_it_is_back` 里加上解散的，在原来的代码上都失败。

第四十九批（第四阶段）：一台服务器关着的时候发生的，它回来以后都知道（验证报告 04 的发现 36）。

- 问题：头一次发给它的丢了；另一台服务器的人全退出了社群，它还当他们在里面；申请的人不知道自己被谢绝了；停机前一刻写的没有发出去。它回来以后，头一次去它那里的社群还可能有一两个小时进不去。
- 现在这几样都会到，App 不用改。改在 `usir_synapse/common/reconnect.py` 和 `usir_synapse/community/removals.py`：后一个原来管“我的人被移出之前有什么”，现在也管“你的最后一个人退出之前有什么”，问得到的一样多。
- 还差一处：社群的服务器关着的时候，别处的人谢绝邀请、撤回申请，它回来以后不知道（第五十批改了）。
- 服务器加第 29 版。测试：`tests/common/test_reconnect.py` 和 `tests/community/test_removals.py` 各多几条；真的服务器上多一条 `test_synapse_two_servers.py::test_what_goes_to_a_server_for_the_first_time_is_there_once_it_is_back`，原来那一条里加上全退出了的。

第四十八批（第四阶段）：停过的服务器一回来，马上和别处接上（验证报告 04 的发现 35）。

- 问题：连不上一台服务器时，Synapse 隔一会儿再试，每次多隔一倍，最长一周，听见那台服务器说话才马上接着发。停过的服务器开机以后，要是没有人先写点什么，停了多久，别处写的最多还要差不多那么久才来，也没有提示。测试和开发环境里的间隔改成了 2 到 30 秒，所以一直没有看出来。
- 现在启动以后给有共同房间的每台服务器发一个空的事务，断了网又接上也一样（`usir_synapse/common/reconnect.py`，WP1 同意由 WP2 写）；正式的配置里，间隔是 1 分钟起、最长 2 小时，不到 9 分钟的停顿每 10 秒试一次（`server/deploy/synapse/production.yaml`）；找不到一台服务器在哪里的，只记两分钟，原来是一小时。停 11 分钟的，原来回来以后再等约 8 分钟，现在 4 秒。App 不用改。
- 服务器加第 28 版，第四十六批改的也写在里面。
- 测试：`tests/common/test_reconnect.py`；`tests/deploy/test_deploy_files.py` 多一条；两台真的服务器上一条，`test_synapse_two_servers.py::test_a_server_that_was_away_gets_what_was_written_as_soon_as_it_is_back`，在原来的代码上等不到。

第四十七批（第四阶段）：做随机操作的程序每晚也跑，每次换新的人。

- e2e-nightly 多一个任务 `people`：36 组人，每组 300 步，约二十分钟，自己起服务器，不用开发环境。PR 里照旧是同样的 60 步。没过时日志里写着种子、最后的经过和哪里不对，和别的每晚测试一样开 issue；怎样看写在 `CONTRIBUTING.md`。
- 先在本机跑了一百组。不对的几组都查清了，社群服务没有错，是程序还不懂那时候该怎样，改好了，再跑 36 组都对：群主刚把社群转给一个人，同一刻管理员把这个人拉黑，转让就不算数；邀请发出的同一刻，发的人没有了邀请的权限，邀请也不算数；同一个人在两台手机上同时进、出一个频道，哪个在后面都可以；运营者解散以后又点了冻结，还是解散。冻结社群的同一刻刚加入的、刚解除拉黑的，也不算数。手机也改成和我们的 App 一样：离开了的房间，原来知道的还留着。

第四十六批（第四阶段）：谢绝邀请、撤回申请，正好和邀请撞在同一刻，两边说的也一样了。

- 问题：另一台服务器的人一收到邀请就谢绝，他的服务器来要离开的模板，社群这边还没有存下邀请，就答他没有受邀。他自己那边记下了谢绝，社群这边一直显示“已邀请”。撤回申请的同一刻被邀请，也可能这样。两台真的服务器上，一收到就谢绝的 24 次里有 23 次，撤回和邀请差 0.1 秒以内的 12 次里有 2 次。
- 现在离开和加入一样，等路上的邀请存下（`usir_synapse/community/crossings.py`）。模板给出以后才发的邀请可能还是算数，5 秒以后服务账号再邀请他一次（`usir_synapse/community/applications.py`）。同样的 36 次，两边都一样。App 不用改。
- 顺带：拉黑的人同一刻自己也被拉黑，他拉黑的人其实还在社群里，这边却把那个社群从“账号在哪些社群里”的表上划掉了，到下一次完整核对才补回来。现在先看房间里的状态（`usir_synapse/community/joins.py`）。
- 测试：`tests/community/test_crossings.py` 多四条，`test_applications.py` 多两条，`test_joins.py` 多一条；真的 Synapse 上一条，`test_synapse_two_servers.py::test_who_declines_as_soon_as_they_are_invited_is_not_invited_any_more`，在原来的代码上失败。

第四十五批（第四阶段）：刚进社群就被移出或者拉黑的人，他自己的服务器也知道了（验证报告 04 的发现 34）。

- 问题：一台新的服务器上的头一个人进来，同一刻被拉黑。他的服务器还没有拿全这个房间，核对不了“移出”，来问又被拒绝，因为它的人已经不在里面了。他看到的社群照旧，写的话谁也收不到。两台真的服务器上 24 次里有 23 次这样。
- 现在社群的服务器答它他进来以前房间是什么样，10 分钟内有效，别的照旧不给（`usir_synapse/community/removals.py`）；再把移出告诉它一次（`usir_synapse/community/introductions.py`）。App 不用改。
- 服务器加第 26 版。
- 测试：`tests/community/test_removals.py` 多 26 条，`test_introductions.py` 多 5 条；真的 Synapse 上两条，`test_synapse_two_servers.py::test_who_is_removed_as_soon_as_they_come_in_gets_to_know_it` 和它后面的一条，后一条用另一台服务器的签名把能问的问一遍。

第四十四批（第四阶段）：两个人同一刻进社群，各自是自己那台服务器上的头一个，也马上互相知道了（验证报告 04 的发现 33）。

- 问题：其中一台服务器不知道另一个人进来了，要等空间里再有变化，可能是几天以后。加密的社群里，App 只把密钥交给空间里的人，那个人也就读不出这边写的话。在三台真的服务器上试出来的，九次里九次都这样。
- 现在有人从一台新的服务器进了空间或者频道，社群的服务器过 2 秒把房间里最新的一条再发给它一次，30 秒以后再发一次，它收到了就会来要前面的（`usir_synapse/community/introductions.py`）。App 不用改。
- 服务器加第 25 版。第四十三批的两处也写进这一版的说明。
- 测试：`tests/community/test_introductions.py` 六条；真的 Synapse 上一条，三台服务器，`test_synapse_two_servers.py::test_two_servers_that_come_in_at_the_same_moment_know_of_each_other`。

第四十三批（第四阶段）：申请加入的同一刻被拉黑，申请人也听得到结果。

- 问题：服务器收下了申请、答了成功，和拉黑合并以后它却从来不算数。审核的人看不到，也没有哪个事件会结束它，申请人那边一直显示在等。社群同一刻不再接受申请，或者同一刻解散了，也是这样。随机操作的程序找到的。
- 现在社群的服务器收到申请 5 秒以后再看一眼（`usir_synapse/community/applications.py`）。它不算数，就照第 5.3 节告诉申请人：被拉黑了、没有通过，或者社群解散了。没有通过的可以再申请。
- 申请的同一刻被邀请，邀请算数，可是申请人自己的服务器要是后存下申请，也一直显示在等。两台真的服务器上，差 50 毫秒以内的 40 次里有 19 次这样。现在 5 秒以后服务账号再邀请他一次，都变成被邀请。
- 接口约定里 `application_closed` 的说明跟着改，App 不用改。
- 测试：`tests/community/test_applications.py` 多七条；真的 Synapse 上一条，`test_synapse_merges.py::test_who_applies_just_as_they_are_banned_is_told`。

第四十二批（第四阶段）：从备份恢复以后，有新人从第三台服务器进来，备份之后来的人也不再被移出频道（验证报告 04 的发现 32）。

- 问题：恢复以后要先向别的服务器问清楚备份之后的事，再动社群。新人的服务器也被当作问到了，可是它刚从这里进来，没有更多可说的。这里就当什么也没有丢：备份之后来的人再说话就被移出频道，想再进也进不去，备份之后新建的频道也不找了。在三台真的服务器上试出来的。
- 现在恢复以前就在社群里的服务器答了，才算问到。频道里有、空间里没有的人，先问过他自己的服务器，才决定要不要移出频道（`usir_synapse/community/recovery.py`、`reconciler.py`）。
- 一直没有谁能说的社群，记号一直留着，不碍事；问过一次以后，检查全部社群时也不再排在最前面（`community/__init__.py`）。
- 新人进来也不用再等 15 秒，1 秒左右就进来了。
- 服务器的版本说明加第 23 版。
- 测试：`tests/community/test_recovery.py` 多一节。`test_synapse_two_servers.py` 现在起三台真的服务器，约 40 秒，和两台时差不多。

第四十一批（第四阶段）：从备份恢复以后，恢复的那几秒里写的也收得到；前面的哪里都没有了，后面的照样接上；往回翻时一台没有的，接着问下一台（验证报告 04 的发现 29 到 31）。

- 刚问出来对方在里面，这里正好有人在写，那一条还是没有发给他。现在五秒以后补一条接在两边后面的事件，手机上看不到，他的服务器收到就来要前面的。
- 备份之后、对方进来之前，这里写过两条以上的：他进来的那一条和他说的头一句收不进来，他没有再写的话，这里一直当他没有来。现在改问他的服务器他进来之前房间是什么样子，就收得进来（`usir_synapse/common/beginnings.py`）。每台服务器都这样做，往回翻到这样的地方也不再少两条。
- 补社群的事件时，中间有一段哪里都没有了的，其余的照样一条一条补，不再只要最新的十条（`community/catch_up.py`）。
- 用三台真的服务器再量，又找到一处，和恢复没有直接关系：往回翻时先问到的那台服务器自己也缺一段的，Synapse 就停在那里，不问下一台，更早的都看不到。现在接着问，最多五台（`common/older_messages.py`）。
- 服务器的版本说明加第 21 版。
- 测试：`tests/common/test_beginnings.py`；`test_lost_rooms.py`、`test_older_messages.py`、`test_catch_up.py` 和 `test_recovery.py` 多几个。往回翻的两份测试现在也跑 Synapse 自己选服务器、挨个去问的那一段。两台真的服务器上的 `test_synapse_two_servers.py` 换成更难的情形：对方的手机只等新消息、不往回翻，他进来以前和以后都有人写过。

第四十批（第四阶段）：服务器从备份恢复以后，备份之前邀请的、备份之后才来的人也接得上（WP5 提出，验证报告 04 的发现 29）。

- 问题：恢复的服务器当他还没有来，这里写的不发给他，两边都看不出来。私聊和自己的社群都是这样，在两台真的服务器上试出来的。
- 恢复以后，社群的空间里写着名字的人，不管在不在里面，他们的服务器都问；私聊问一个星期（`usir_synapse/community/recovery.py`，`usir_synapse/common/lost_rooms.py`）。来了的，把这段时间这里写的补发过去。
- 路上找到另一处错：备份时谁也不认识的服务器后来写来了，问过它、它也答了，却当没有答，备份之后新建的频道换成了空的。Synapse 列出房间里有哪些服务器的一个函数，第一次的答案一直用下去，现在不只靠它。
- 不用容器就能起两台真的 Synapse 了（`tests/community/two_synapses.py`，三秒），`test_synapse_two_servers.py` 每个 PR 都跑，约 30 秒。
- 服务器的版本说明加第 20 版，第三十七、三十八批改好的几处也写在里面。
- 还差的一点在第四十一批改好：恢复之前里面说过的，对方的服务器上不全的话，有时接不上。

第三十九批（第四阶段）：做随机操作的程序放进仓库，每个 PR 都跑一遍。

- 七个人在一台真的 Synapse 上随便做事，每次停下来，就核对空间、频道、预览和手机上看到的是不是都照大家最后的决定。人们怎样做事写在 `server/synapse-modules/tests/community/wp2_people.py`，他们决定了什么、服务器上应该是什么样子写在 `wp2_world.py`。
- 比第三十七批多了这些：几个人同一刻做事，还没有答完就关掉服务器；删消息、置顶、名称和简介、入群问题、上架、名额满了、注销账号、运营者冻结和关闭社群；什么也没有变的时候重启，服务器一个字也不写。
- 每个 PR 跑同样的 60 步，约 25 秒（`test_synapse_people.py`）。想多跑，用 `--runs`，每次的人和操作都不一样（命令见验证报告 04）；不对时说出种子，和怎样走到那一步的。

第三十八批（第四阶段）：接着用随机的操作查，又找到一处错，改好了。

- 禁言到期的那一刻正好有人进出或者改名字，这次到期会被漏掉，被禁言的人要多等最多半小时才能说话。现在每一轮对账都看有没有禁言结束了，定的钟也不再晚响（验证报告 04 的发现 28）。
- 测试：`tests/community/test_reconciler.py` 多两个，在原来的代码上都失败。

第三十七批（第四阶段）：用随机的操作把自己查一遍，找到三处错，都改好了。

- 做法：七个人在一台真的 Synapse 上随便加入、退出、拉黑、禁言、任免、转让、改频道，中途重启服务器；每次停下来，就核对空间、频道和手机上看到的是不是都照最后的决定。程序在第三十九批放进了仓库。
- 频道删掉以后，`status.pending_invites` 里还写着有人在等它，要到下一次全面检查才去掉，最多 30 分钟。现在同一轮就去掉。
- 改了名字或者头像、马上就退出的人，会被放回来。Synapse 在后台把新名字一个房间接一个房间地写，写法是再加入一次，没有看人还在不在。现在轮到时先看（`usir_synapse/community/new_names.py`）。
- 群主一秒里连着撤掉一位管理员、禁言他、再任命另一位，禁言没有生效；新任命的那位马上退出的话，撤掉的又成了管理员。对账器只看得到每一种设置的最后一条，把中间的错当成不合法的改了回去。本服务器的用户写的，写入时已经查过，现在除了设置不再查第二遍（ADR 0002 第 1 条）。
- 测试：`tests/community/test_new_names.py`、`test_rules.py`，`test_reconciler.py` 多三个，真实 Synapse 上的 `test_synapse_community.py` 多一个，在原来的代码上都失败。

第三十六批（第四阶段）：换掉的头像，手机没有请服务器删的，服务器自己删（WP10 提出，隐私说明里写着头像到删掉或者注销为止）。

- 问题：账号资料里的头像，每个文件的编号记在手机上，换掉以后由手机请服务器删旧的（WP6 的 #1407）。丢了手机、只从服务器恢复的人，新手机不知道旧头像的编号，旧的文件就一直留在服务器上，到注销才删，以前的成员事件里还写着它的地址。
- 现在服务器每天看一次每张确认过的头像（`usir_synapse/media/expiry.py`）：资料里没有头像了，或者显示的是另一张确认过的，这一张就删掉。资料显示的那张还没有确认时先不删，手机一天没有连上的话要换回去。
- App 不用改，照旧马上自己请服务器删。服务器已经删掉的答 404，App 当作删好了。
- 测试：`tests/media/test_media.py` 多两个，真实 Synapse 上的 `test_synapse_media.py` 多一个。

第三十五批（第四阶段）：一台服务器上有很多社群时，重启后的检查匀开来做（验证报告 04 的发现 27）。

- 启动以后和之后每 30 分钟，对账器把每个社群看一遍，补上漏掉的变化。原来一个接着一个，社群多时 Synapse 从启动起一直忙着，正好是手机都重新连上来的时候。现在每看完一个就歇一会儿，重启后最多占一半的时间，平时最多占二十分之一。上次没有做完的照旧最先补，中间不歇。
- 在有 401 个小社群的服务器上量：重启后发一条消息，中位数从 69 毫秒降到 50 毫秒，没有在检查的时候是 44 毫秒。
- 文件到期的检查、旧消息的清除也在这台服务器上量过，都只要几秒，不用改。
- 测试：`tests/community/test_reconciler.py::test_a_look_at_every_community_leaves_synapse_time_for_its_users`。测量是 `scale.py many`。
- 顺带的两件：`tests/e2e/wp2/test_recovery.py` 的一个测试，最后两边都再说一句话；需求追踪表的 R05-14 补上服务器备份的测试。
- App 现在写明一个文件最大多大（WP8 的 #1373）。运营者把 `media.max_file_bytes` 调得比 Synapse 的 `max_upload_size` 还大时，按 Synapse 的算，`server_info` 和声明文件时说的是同一个传得上去的数。

第三十四批（第四阶段）：服务器从备份恢复以后，有三种情形没有补上。把每晚的测试连着跑一遍时查到，从第 11 版起就有。

- 空间补齐了、某个频道没有问到的，那个频道停在备份时的样子，不再问。现在过一阵再问，问到为止（`usir_synapse/community/recovery.py`，ADR 0002 第 13 条，验证报告 04 的发现 26）。
- 备份之后新建的频道，对方一时没有回答，就当成没有了、换成一个空的，别的服务器过十分钟删掉原来那个的副本。现在等约一小时，期间空间里照旧写着原来的。
- 对方说了有新的事件、去取的时候断了，原来当成没有缺的。
- 测试：`tests/community/test_recovery.py`、`test_catch_up.py` 和 `test_merges.py`，在原来的代码上都失败。测试里假的别的服务器现在分得出正忙、断了、不在里面、这个房间出了问题，和 Synapse 报的错误一样。两台服务器上的 `tests/e2e/wp2/test_recovery.py` 每晚跑。

第三十三批（第四阶段）：社群的协议写成公开文档，给第三方实现者看（R15-15，#1056）。

- [空间、频道和对账](../protocol/wp2-communities.md)：社群在 Matrix 里怎样表示，怎样认出它的频道，每个设置谁能写、查些什么，三种加入方式，每件事写下去以后随后发生什么，怎样结束，消息留多久，文件，凭什么信别人的话，客户端和两种服务器各自最少要实现什么。
- 手机那一侧（密钥给谁、以前的消息由谁交给新成员、消息的编号、昵称、举报）是 WP6 的[另一篇](../protocol/wp6-communities.md)（#1165），两篇互相指过去。
- 测试：`tests/community/test_protocol_doc.py` 拿文档里的例子、表格和数字，和代码、约定、Synapse 算出来的房间 ID 逐个核对，改了一边没有改另一边就失败。`tests/e2e/wp2/test_plain_server.py` 用一台没有 U社 模块的 Matrix 服务器，照文档把申请、进频道、说话、禁言、退出和解散走一遍，每晚跑。

第三十二批（第四阶段）：申请加入时填的回答，申请有了结果就抹掉（写协议的公开文档时查到）。

- 问题：回答写在敲门事件里，和别的成员事件一样发给空间里的每个人。App 只给审核的人看，但是每个成员的手机和他们的服务器都收得到，后来加入的人往回翻也找得到，一直到社群解散。申请之前的提示和隐私说明只写了审核的人和服务器。
- 现在批准、拒绝、拉黑、撤回、换了一个回答，或者社群解散，社群的服务账号就删除这个敲门事件，各台服务器上的回答跟着没有了，只看得到有过这次申请（`usir_synapse/community/knocks.py`，ADR 0002 第 14 条）。中途重启、没有删成的，下一轮补上。
- 申请人自己的服务器在社群里没有人时，听不到删除，自己抹掉存着的那一份。
- 仍然是这样的：等结果的时候成员读得到；数据库里的原文再留一天；一直没有人处理的申请，回答一直在；升级以前就有了结果的，留到社群解散。约定里写明了，App 的提示和隐私说明由 WP6、WP8、WP10 照实改。
- 测试：`tests/community/test_knocks.py`，真实 Synapse 上 `test_synapse_community.py` 多一个；两台服务器上的 `tests/e2e/wp2/test_answers.py`，在原来的代码上都失败。

第三十一批（第四阶段）：谁和谁有过私聊，服务器不再一直留着（验证报告 06 的发现 11，WP10 写隐私说明时查到）。

- 问题：清除只管消息，Synapse 不删没有人的房间。双方都删掉的私聊、没有答应的请求，数据库里一直看得出是谁和谁、什么时候开始和结束，没有聊天内容。
- 本服务器的人都离开满 90 天以后，每天问遍全部房间的那一轮把整个房间删掉（`usir_synapse/retention/left.py`），连同 Synapse 删房间时漏掉的成员变动记录（`usir_synapse/common/deletion.py`）。删掉以后把数据库的每一张表搜了一遍，没有哪一行还同时写着两个人。
- 为什么是 90 天：双方的服务器凭这个房间认出举报说的真有这段私聊，删早了，骚扰的人离开再等几天就躲得过。约定里写明了（`client-governance.yaml` 0.8.1、`public-governance.yaml` 0.6.2）。
- 社群的房间不在内：成员都退出的副本照旧，等 issue #137。
- App 不用改：关机更久的手机，在“我在哪些房间里”里找不到它，照对方已离开显示。
- 测试：`tests/retention/test_left_rooms.py`，真实 Synapse 上的 `test_synapse_left_rooms.py`，两台服务器上 `tests/e2e/wp2/test_retention.py` 多一个，在原来的代码上都失败。

第三十批（第四阶段）：第 13 版合并以后的几处小修。

- 恢复的服务器去问一个房间，对方答“你的人不在里面”（403），是正常的：备份之后退出或者被移出的人就是这样。日志里不再为它记警告。
- 安全评审建议升级 Synapse 时复核的两处，各有一个测试，写在下面“升级 Synapse 时要看的地方”。
- 约定 `org.usir.cause` 的说明补上私聊：自己的服务器屏蔽了对方的服务器，让用户退出私聊，离开事件里也写着原因。服务器一直这样写，App 照它告诉用户是谁结束了私聊（WP5，#961）。

第二十九批（第四阶段）：从备份恢复以后，备份之后才开始的私聊、才加入的别的服务器上的社群，那边有人一写就回来（验证报告 04 的发现 25）。

- 问题：恢复的服务器不认识这些房间。别的服务器写来的，它答收到、然后丢掉，两边都没有提示；它的用户往里面写，一律被拒绝。
- `after-restore.sql` 记下它不知道的是哪一段时间。以后有不认识的房间写来，就向写来的服务器问房间的状态，里面有自己的用户在那段时间里签过名的加入，就让他重新加入（`usir_synapse/common/lost_rooms.py`，WP1 同意由 WP2 写）。频道回来以后，它的空间也这样找回来，别的频道由 App 自己加入。
- 备份之前就有本服务器的人在里面的社群，频道由 Synapse 自己接上，空间没有人写，会一直停在备份时的样子：之后进来的人看不到这个社群，新频道和拉黑也不知道。现在频道里来了消息，就向写来的服务器问一次空间最新的事件，缺的交给 Synapse 去接。
- 在 5000 人、30 个频道的社群上试过：完全不认识它的，下一条消息以后频道 2.6 秒、空间 9.6 秒回来，Synapse 多用 63 MiB 内存；空间落在后面的，1.4 秒，3 MiB。
- 不能借这个把人放进没有进过的房间，条件写在威胁模型 wp1-login 的 T66。问得有限；从来没有恢复过的服务器一次也不问。
- 回不来的写在部署说明的“从备份恢复”里。服务器的版本说明加第 13 版。
- 测试：`tests/common/test_lost_rooms.py`，用真实的签名和事件；两台服务器上 `tests/e2e/wp2/test_recovery.py` 多两个，三个私聊和一个社群，和一个备份之前就有人在里面的社群，在原来的代码上都失败。

第二十八批（第四阶段）：进频道由社群的服务账号担保（验证报告 04 的发现 21）。

- 频道只让空间的成员加入，每次加入都写明由谁担保。Synapse 在能邀请的人里随便挑一个，挑中的管理员后来卸任的话，别的服务器落后一截又接着说话、或者社群的服务器从备份恢复以后，由他担保进来的人会先掉出频道，再由对账器补回来。现在写的都是服务账号，它的权限谁也收不走（`usir_synapse/community/restricted_joins.py`），本来就不会掉。
- 测试：`tests/community/test_restricted_joins.py`，真实的 Synapse 和两台服务器上各加一处。

第二十七批（第四阶段）：社群所在的服务器从备份恢复以后，先从别的服务器补齐，再对账（验证报告 04 的发现 22）。

- 问题：恢复的服务器不知道备份之后的事。备份之后才进来的、别的服务器的成员在频道里说话，它在空间里找不到这个人，就把他移出各个频道，他自己也回不来；拉黑、任命、转让和新建的频道也都退回备份时的样子。
- `install.sh --restore` 给每个社群做一个记号（`server/deploy/postgres/after-restore.sql`）。启动以后，对账器先向还有人在里面的服务器要来缺的事件，照这台服务器当初见到的先后补上，备份之后新建的频道重新加入，补好以前不动社群（`usir_synapse/community/recovery.py`、`catch_up.py`）。没有人回答就先照备份里的用，过一阵再问，收到其中一台的消息时很快再问；频道里已经听说、空间还不知道的人，问到以前不动。
- 只在恢复以后问：没有记号的社群，别人发来什么都不会让服务器去问。
- 补不回来的写在部署说明的“从备份恢复”里。服务器的版本说明加第 11 版；只要社群所在的服务器升级，成员的服务器不用。
- 顺带修了三处：社群所在的服务器停机一阵，别处的管理员那时解除的禁言又被加上，是第 10 版带进来的（发现 23）；刚解除拉黑、马上又进来的人进不了频道（发现 24）；别的服务器发来、按房间的规则不算数的事件，日志里不再每条留一个错误（`common/room_state.py`，WP1 同意）。
- 测试：`tests/community/test_recovery.py`、`test_catch_up.py`；两台服务器上 `tests/e2e/wp2/test_recovery.py` 的三个，在原来的代码上都失败。`test_late_events.py` 多一个：别的服务器停机一阵再回来。

第二十六批（第四阶段）：一台落后了一截的服务器接着说话，社群里已经定下的事不再被撤回去（验证报告 04 的发现 21，安全更新）。

- 问题（自己复查时发现）：别的服务器断线或者从备份恢复以后，它的人写的消息接在旧的后面，每台服务器都要把两边合起来推算房间的状态。这时已经卸任的管理员做的拉黑、移出和禁言，前任群主改的设置（包括转让）会作废；社群还能自由加入时进来、后来改成要审核的成员会出去。
- 社群所在的服务器每一轮对账先看空间少了什么，看到哪里记在库里。少了就由服务账号写几个事件，让两边再合一次，全部补回来；合不回来的再做一遍。补好以前对账器不往下做，不照被撤回的样子去改频道。频道里的置顶也这么补。
- 5000 人的社群里少了 3672 个成员，6.3 秒补回来，内存多用 18 MiB，没有人被移出频道。接连不断地来时，最多占十分之一的时间。
- 日志里写明是哪个事件引起的，运营者查得到是谁写的（`server/deploy/README.md`）。
- 服务器的版本说明加第 10 版，安全更新。只要社群所在的服务器升级，成员的服务器不用。
- 测试：`tests/community/test_merges.py`，真实的 Synapse 上 `test_synapse_merges.py`；两台服务器上 `tests/e2e/wp2/test_late_events.py` 的两个，在原来的代码上都失败。

第二十五批（第四阶段）：成员在一个社群里单独的头像传得上来了（R04-18，WP6 提出）；账号注销以后，它的头像从服务器上删掉。

- 问题：App 传文件之前要声明它属于哪一类，成员只在一个社群里用的头像哪一类都不算。不声明的上传 30 天后就删掉。
- `declareMedia` 的 `kind` 多一种 `member`，带上社群。在社群里的人都可以，被禁言的也可以，社群冻结的时候不行；算进社群的文件空间和这名成员的用量，不到期。确认用账号自己在空间里的成员事件，社群在别的服务器上时也一样，因为这个事件是他自己的服务器发出的。
- 成员离开社群时文件留着，再进来时还是原来的样子（App 把群内的昵称和头像记在账号里，离开以后也在）；换掉或者去掉以后由 App 释放。空间里的事件谁也删不掉，所以不用像群文件那样每天去看它被删除了没有。
- 顺带查到：账号注销以后，资料里的头像不再显示，文件却一直留在服务器上。现在账号注销或者被运营者停用时，它的各种头像当成没有确认的，一天之内删掉。这个版本以前注销的账号不补做。
- `listCommunityMedia` 给每个文件写上 `kind`，群主分得清社群的头像和成员的头像。
- 测试：`tests/media/test_media.py` 里名字带 picture 的几个，真实 Synapse 上的 `test_synapse_media.py::test_pictures_are_confirmed_by_the_event_that_shows_them_and_the_profile` 和 `test_the_pictures_of_a_deleted_account_go_with_it`。

第二十四批（第四阶段）：同时被禁言的人太多时，频道的权限还改得动（验证报告 04 的发现 20，安全更新）。

- 问题（自己复查时发现）：每个频道的权限事件逐个列出群主、管理员和被禁言的人，一个事件最多 64 KiB。名单放不下以后，移出和拉黑照旧，禁言、全员禁言、任命和撤销管理员、转让在频道里都不再生效，被撤销的管理员在频道里还留着权限。
- 一个社群同时最多禁言 200 人（`community.max_muted`，服务器可以改）。再禁言一个的，写入时拒绝；别的服务器上的管理员写的，由对账器改回。延长和解除不受影响。
- 不管上限设成多少，名单都放得下：群主和管理员排在前面，剩下的地方才给被禁言的人。已经放不下的社群，升级以后自动恢复。
- 接口约定：`USIR_COMMUNITY_LIMIT_EXCEEDED` 的 `limit` 多两种，`muted_members` 和 `admins`；`server_info.limits` 多一项 `muted_members`。App 遇到不认得的 `limit` 会说“到了服务器的上限，现在不行”，要写得更明白由 WP6、WP8 定。
- 服务器的版本说明加第 6 版，安全更新。
- 测试写在验证报告的发现 20 里；真实的 Synapse 上也确认过，原来的代码会这样。

第二十三批（第四阶段）：加密的社群里，别的服务器的人换过手机以后进来，新手机读得到别人发的消息（验证报告 07 的发现 12）。

- 问题：两台服务器只在有共同的房间时互相告知用户的新设备。一个社群解散以后，社群的服务器 10 到 20 分钟后删掉频道，别的服务器最多要 1 小时 10 分钟。这中间换的手机，先删的一方不再告知，后删的一方却以为名单还是最新的；两个人再在另一个加密的社群里遇到，新手机解不开收到的消息，直到自己发一条。私聊由 WP1 解决了（#542 的安全评审提出），社群还没有。
- 别的服务器的人进社群的空间时，重新问一次他的设备（WP1 的公共函数 `common/devices.py`）。这个社群在哪台服务器上都一样；只问进来的这一个人，进各频道时不再问。
- 名单会变旧的那段时间缩短到几分钟：社群的服务器每分钟看一次有没有到时间的频道，原来 10 分钟一次；别的服务器到了时间就提前做一轮清除，不等下一个整点，两轮至少隔 10 分钟。
- 从备份恢复的服务器也会这样：别的服务器的人在备份之后换的手机，早就告知过，不会再说一遍。现在恢复时把记着的名单都标成要重新问，启动以后逐个问完（WP1 的 `server/deploy/postgres/after-restore.sql`）。
- 留下的限制：本服务器的头一个用户进一个已经有很多人的社群时，不问里面的人，几千人要逐个问。写在 WP1 的威胁模型 R9。
- 测试：`tests/community/test_devices.py`，`tests/retention/test_retention.py` 里“dissolved community”的三个；两台服务器上 `tests/e2e/wp2/test_federation.py::test_whoever_comes_from_the_other_server_has_their_devices_asked_for_anew` 和 `test_a_server_restored_from_a_backup_asks_for_the_devices_of_others_anew`，在原来的代码上都查不到新手机。

第二十二批（第四阶段）：“建立社群”没有收到回答时再发一次，不会多建一个（WP6 提出）。

- 问题：App 发出“建立社群”以后没有收到回答（断网，或者服务器正好重启），不知道建成了没有。再发一次就多建一个，也多占一个名额，每个账号最多 10 个。
- 做法：App 给请求一个随机的编号 `request_id`，重发时不变。服务器把编号和社群一起记下，至少记一天（升级脚本 `005_requests.sql`）；同一个账号用同一个编号再来，得到同一个社群，不再看上限（ADR 0002 第 3 条）。不带编号的请求和原来一样。
- 写测试时发现：服务器正好在建空间的中途停掉，会留下一个没有设置、谁也进不去的空间，一直占着群主的一个名额。现在同一个编号再来就当作没有建成，重新建；没有人再来的，下一次全量对账把它去掉，至少过一分钟。建了一半的频道由对账器补齐，这一条原来就有，补了测试。
- WP2 的两份 HTTP 约定里漏写的回答补上了，例如建立社群的 401、413 和 429。以后漏写测试会失败：模块在 WP2 的测试里给出的每个回答都和约定核对，约定里的每个接口都要在（`tests/contracts.py`，原来只管 WP1 的接口）。
- 顺带：名字、简介、头像地址里有 U+0000 或半个代理对的，答 400；文件的几个接口不再收末尾带换行的编号。
- 测试：`tests/community/test_http_hooks.py` 里“the same request again”的几个；`tests/community/test_contracts.py`；真实 Synapse 上的 `test_synapse_community.py::test_a_creation_that_is_sent_again_makes_one_community`；`tests/e2e/wp2/test_restart.py::test_a_creation_cut_off_by_a_restart_makes_one_community` 在建社群的五个时刻杀掉服务器。

第二十一批（第四阶段）：成员被移出社群，他自己的服务器却不知道，现在补得上了（验证报告 04 的发现 19）。

- 问题：成员的服务器停机时他被移出，恢复以后每个房间只收到补发的一条，不一定是“移出”；是的话也缺了前面的消息，接不上，去要又被拒绝，因为它的人都不在房间里了，只好丢掉。成员在自己的服务器上还在社群里，写的消息谁也收不到。验证报告 04 的发现 11、13 各留下一种少见的情形，结果也是这样。
- 社群的服务器：补发给对方的一定是“移出”；对方来问时，把移出之前的最后 20 条和那时的房间状态告诉它，更早的、之后的照旧不给（`usir_synapse/community/removals.py`）；看到早就被移出的人还在写消息，说明他的服务器从备份恢复过，就把“移出”再发一次（`usir_synapse/community/reminders.py`）。
- 成员的服务器：他离开空间一分钟以后还留在频道里的，以他的名义退出，写明起因（`usir_synapse/community/departures.py`）。停机比频道的保留期还长时，频道的“移出”再也接不上，靠这一步；不退的话，他以后再进这个社群，那个频道对他是坏的。
- 约定 `org.usir.cause` 的说明写上这种离开事件，App 不用改；服务器的版本说明加第 4 版。
- 测试：`tests/community/test_removals.py`、`test_reminders.py`、`test_departures.py`，共 40 个；两台服务器上 `tests/e2e/wp2/test_missed_removals.py` 的四个，在原来的代码上都失败。为此 `harness.py` 能把一台服务器备份、再照 `install.sh --restore` 的做法恢复，也能用一台服务器的签名去问另一台（`signed_requests.py`）。

第二十批（第四阶段）：大社群和跨服务器的几处改进，多数是别的线程指出的。

- 大社群里去掉一个频道，不再把里面的人一个个移出：先收回发言的权限，10 分钟后连同里面的人一起删，和解散社群时一样（ADR 0002 第 10 条，验证报告 04 的发现 16）。5000 人、30 个频道的社群里，去掉频道以后紧接着拉黑一个人，从 12 分钟降到 6.7 秒。没有接受的邀请、别的服务器上的副本和频道里的文件跟着处理。接口约定的说明一起改了，App 不用改。
- 改名字、换头像不再被当成重新进社群（WP6 发现，发现 17）：自己退出过的频道不会又被拉回去，等待邀请的时间也不从头算。
- 接受别的服务器的社群的邀请时，成员自己的服务器最多等 3 秒，等邀请成了房间的一部分再加入（`usir_synapse/community/crossings.py`，发现 18）。App 在邀请刚到时就接受，原来要走远程加入，5000 人的频道里要 7 到 12 秒，现在 2 秒。
- 一台服务器补齐刚加入的大房间的那几秒里，它的人发的消息会压着不送出去，要等这台服务器上再有别的事；现在轮到了马上送（`usir_synapse/community/held_back.py`，发现 15）。
- 事后从别的服务器补来的旧消息，清除够不到的，到期以后也抹掉内容（安全评审指出，验证报告 06 的发现 9）。
- 读别的服务器的回答时加上大小上限，256 KiB（WP10 指出，#681）：社群的公开资料、互通的探测、有没有解散、邀请的签名。
- 声明文件要排队时，后一个请求的日志原来丢掉了请求编号，改好了（WP10 指出）。
- 服务器的版本说明加第 3 版（`server/deploy/RELEASES.md`），安全更新。#658 修好的漏洞写在第 2 版里（WP10 的 #688）。
- 测试：验证报告里各条发现写明了回归测试。两台服务器上新增 4 个：`test_federation.py::test_a_message_sent_while_a_channel_is_completed_does_not_wait_for_the_next`、`test_whoever_accepts_an_invitation_at_once_waits_for_it_on_their_own_server`，`test_retention.py::test_removed_channels_go_on_both_servers_and_the_others_stay`、`test_messages_fetched_later_go_in_time_where_no_purge_gets_to_them`。

第十九批（第四阶段）：别的服务器乱写消息的深度，也不能让我们提前删掉没到期的消息，或者让到期的一直留着。

- 问题（自己复查时发现，验证报告 06 的发现 9）：Synapse 按深度清除房间的历史，深度由写消息的服务器自己填，收下时不核对。房间里任何一台服务器，私聊的对方也算，填得很深就让以后的消息永远清不掉，填得浅一点就让别人的新消息和旧的一起被删掉；不能发言的人发来的、没有收进历史的消息也做得到。
- 做法：清到哪里由模块自己定（`usir_synapse/retention/history.py`），只到历史里第一条还没到期的消息为止；到期了又清不到的逐条抹掉内容，只留下谁在什么时候发过。不拒收任何消息：那样会让一台服务器有办法使别人的正常消息也被拒掉。
- 顺带：没有东西可删的房间不再排一次清除任务。
- 测试：`tests/retention/test_retention.py` 新增 6 个；真实 Synapse 上 `test_messages_go_in_time_and_none_early_whatever_depth_a_server_claims`，三种乱写的办法；`tests/e2e/wp2/test_retention.py::test_whatever_depth_a_server_claims_messages_go_in_time_and_none_early` 和 `test_a_message_that_arrives_too_late_does_not_keep_the_ones_before_it`。

第十八批（第四阶段）：到期清除只问有消息到期的房间；大社群所在的服务器上一轮清除的耗时写进验证报告 06（验收标准 14 的后一半）。

- 问题：每小时一轮清除，对每个按时间清除的房间都要问一次 Synapse，没有东西可删也要 30 到 100 毫秒。私聊多的服务器上大多数房间几天没有消息，5 万个房间的一轮要十几分钟。
- 做法：Synapse 存下事件之前，模块记下“这个房间这个小时来过事件”（`usir_synapse/retention/hours.py`，升级脚本 `002_hours.sql`，每个房间每小时只写一次库），一轮只问最早的那个小时已经到期的房间。有几种事件不经过模块，所以启动后的第一轮和每天一轮仍然问遍全部；清除失败的、从别的服务器收回过期消息的房间，下一轮一定再问。
- 5000 人、30 个频道的社群所在的服务器上，1041 个按时间清除的房间，平时一轮从 15.2 秒降到 0.2 到 0.5 秒；每天问遍全部的一轮 5 到 9 秒，启动后的第一轮约 26 秒。
- 顺带：一台服务器加入大社群时，会一下收到以前全部被移出的人的事件，记下副本的那一行原来每条都写一次库，现在只写一次。
- 测试：`tests/retention/test_retention.py` 新增 7 个；测量 `purge_scale.py`。

第十七批（第四阶段）：自由加入的社群里，另一台服务器的成员也由服务账号邀请进已有的频道，在自己的服务器上加入；验证报告 04 补上大社群的数字（验收标准 14）。

- 做法：另一台服务器的成员进空间以后，服务账号马上邀请他进每个频道，原来只在新建频道时邀请（ADR 0002 第 4 条）。受邀的人由自己的服务器签发加入，不用社群的服务器放行，既不走远程加入，也不会因为社群的服务器还没收到他加入空间的事件而被拒绝。加密社群不变，已有频道仍由审核人的 App 邀请。App 接受邀请就行（WP6），邀请没到之前自己加入也可以。
- 5000 人、30 个频道的社群：另一台服务器后来的成员进完全部频道从约 200 秒降到 14 秒，紧接着头一个来的第二个成员从几分钟降到 47 秒；头一个成员仍要将近 4 分钟，慢在他的服务器取回成员名单。
- 同一个社群里再新建一个频道，11.4 分钟全体成员进入，每加一人的耗时不再随人数增长。量的时候发现 PostgreSQL 的一项默认设置不适合固态硬盘，改掉以后新建频道降到 7.7 分钟，移出从 5.2 秒降到 2.4 秒，新成员进完频道从 4.7 秒降到 3.3 秒（验证报告 04 的发现 12）。WP1 已经在正式部署和开发环境里改好（#566）。
- 邀请和成员自己的加入不会撞在一起（`usir_synapse/community/crossings.py`，验证报告 04 的发现 13）：两件事从房间的同一个状态出发时，成员的服务器会漏掉紧接着的移出，他在自己的服务器上一直还在频道里。现在邀请还在路上，加入就等它入库；加入还在路上，就先不邀请。
- 不答邀请的服务器拖不住社群（安全评审指出，验证报告 04 的发现 14）：邀请要等对方的服务器签名，它收下请求不答，整个社群的移出和禁言原来都得等，一个这样的用户就能拖 4 分钟。现在让人进频道放到每一轮对账之后做，一有别的事就停下；房间最多等 8 秒，不答的服务器过一阵再问（`usir_synapse/community/reconciler.py` 的 `_let_in`，ADR 0002 第 4 条）。新建的频道进几千人的时候，移出也不用再等。
- 收到邀请才认识的房间，Synapse 不记是谁建的，社群解散后就不删副本；现在一律去读建房事件（`usir_synapse/retention/purger.py`，验证报告 07 的发现 11）。
- 一个漏洞：每天向社群的服务器问一次有没有解散时，别的服务器能建一个自称属于那个社群的频道，替它回答“已经解散”，让这边删掉副本。现在只问空间的建房者所在的服务器，建房者只从建房事件里读：Synapse 列表里记着的那一个，别的服务器改得掉（安全评审指出，验证报告 07 的发现 10）。
- 测试：`tests/community/test_crossings.py`；`tests/community/test_arrivals.py`；`tests/community/test_reconciler.py` 里邀请的几个；`tests/retention/test_retention.py` 里解散的几个；`tests/e2e/wp2/test_federation.py::test_an_invited_member_of_the_other_server_joins_without_the_first_servers_help` 和 `test_a_removal_right_after_joining_everything_at_once_reaches_the_other_server`，`test_retention.py` 解散的两个改成先收到邀请再加入；测量 `scale.py remote`。

第十六批（第四阶段）：解散社群时没有在同步的手机，以后也能知道社群解散了（#526 第 1 条）；5000 人、30 个频道的社群，解散从 5.4 小时降到 21 分钟，10 秒后就谁也不能再发言。

- 问题一：原来移出全体成员后马上删除全部房间，Synapse 对已经删掉的房间什么都不说，所以当时锁着屏、关着机的手机永远不知道社群解散了。现在频道 10 分钟后删，没有聊天内容的空间留 7 天（`community.dissolved_days`），里面有解散标记和自己被移出。
- 问题二：原来把每个人从每个频道移出，5000 人、30 个频道的社群要 5.4 小时。现在先把各频道的权限全部收回，成员只从空间移出一遍，频道连同成员一起删（ADR 0002 第 10 条，[验证报告 07](../verification/07-transfer-and-dissolve.md) 的发现 6 到 9）。其他服务器上的副本照同样的步骤删。
- 直接清除房间时，Synapse 不会把没有共同房间的人的设备名单作废，以后开始的私聊会漏掉对方的新设备；模块自己补上（`usir_synapse/common/deletion.py`，在 WP1 的公共部分）。
- 测试：`tests/common/test_deletion.py`；`tests/community/test_reconciler.py`、`tests/retention/test_retention.py` 里解散的几个；真实 Synapse 上 `test_a_phone_that_was_off_learns_that_the_community_is_over` 和 `test_the_rooms_of_a_dissolved_community_go_with_the_members_in_them`；`tests/e2e/wp2/test_retention.py` 的后两个测试加上关着的手机、解散以后开始的私聊、错过解散的服务器。

第十五批（第四阶段）：大社群里少读成员事件的第二步，成员数和频道数都到上限的社群量过了（验收标准 14）。

- 做法：Synapse 1.167 只要有模块注册事件回调，就在每个事件前后各读一遍整个房间的状态，5000 人的频道里每条消息要读一万个事件。现在回调按需读自己要的几条，大多数事件一条也不读（`usir_synapse/common/room_state.py`，在 WP1 的公共部分，由 WP1 审）。
- 5000 人、30 个频道的社群，改之前和现在：本服务器的新成员进完 30 个频道从 21.5 秒降到 4.7 秒，移出和拉黑从 26 秒降到 3.5 到 5.2 秒，禁言、任命和全员禁言从 32 到 36 秒降到 8 到 9.2 秒，Synapse 的内存最高从 711 MiB 降到 370 MiB。
- 测试：`tests/common/test_room_state.py`（和 Synapse 自己的版本逐项对照）；`test_synapse_community.py::test_joins_and_messages_read_few_members`（真实 Synapse 上，加入频道和发消息时读了几条成员事件）。

第十四批（第四阶段）：当过管理员的群主再转让出去，不会变回管理员；入群问题可以取消；服务器名只认小写。

- 问题（WP6 发现）：管理员成为群主以后还留在管理员名单 `org.usir.community.roles` 里，他再把社群转让出去就又变回管理员，违反 R06-20。做法：新群主一上任，对账器就把他从生效的名单里去掉，服务账号重写空间里的名单（ADR 0002 第 6 条）。新群主之后可以重新任命他。
- 服务账号没有改成的（被拒绝的设置改回去、作废的禁言、上面的名单），原来只试一次，现在每一轮对账都核对空间里写的和生效的是否一致，不一致就再改。
- 入群问题 `org.usir.community.join_question` 写成 `{}` 就是没有问题，社群预览里也没有了；原来只能换成别的问题，删不掉（WP6 提出）。
- 社群事件里的账号、社群预览和服务器可达性的参数里，服务器名只认小写，跟上 #454 和 #485。
- 测试：`tests/community/test_reconciler.py` 新增 4 个（转让两次；转让时服务器正好重启；改回去失败、下一轮补上；已经改好的不再写），`test_preview.py` 新增 1 个；`tests/e2e/wp2/test_retention.py` 的转让测试里，新群主事先是管理员，两台服务器上的名单都没有他。

第十三批（第四阶段）：大社群里少读成员事件的第一步；另一台服务器上的申请人撤回申请，群主那边也撤掉（#421）。

- 大社群的耗时：5000 人、30 个频道的社群有 15.5 万条成员事件，事件缓存（配置成 `100K`，Synapse 还要乘上默认的系数 0.5，实际 5.1 万条）装不下，每个频道里每来一个事件，Synapse 就要从数据库读几千条，禁言、任命这类操作超过 30 秒。第一步只改社群包自己的文件：全量对账只读还没到位的成员，重启后这个社群的全量对账从 19.5 秒降到 1.1 秒；受限加入只在有权限的几个人里找能发邀请的人（`usir_synapse/community/restricted_joins.py`）；人数直接问 Synapse 记着的，不再数成员事件。其余操作要等第二步，两个回调按需读状态，改到公共部分，单独开 PR，全部数字也写在那里。
- 测量的工具：`tests/e2e/wp2/fill_rooms.py` 一次把许多账号放进许多房间，`scale.py ops --members 5000` 在这样的社群里量 30 个频道上的操作。
- 撤回申请（WP6 发现）：申请人的服务器上没有人在社群里时，Synapse 只在自己这边撤回，因为它不知道该告诉哪台服务器，群主那边一直看得到这个申请。社群的空间由社群所在服务器的服务账号创建，敲门的应答里有建房者，所以知道该告诉谁：模块先用 Synapse 拒绝邀请的那两个请求告诉它（`usir_synapse/community/withdrawals.py`），再照原样在本地撤回；10 秒内联系不上的就只在本地撤回。App 照常退出空间，不用改。
- 测试：`tests/community/test_restricted_joins.py` 和 `test_withdrawals.py`；`test_reconciler.py::test_a_full_pass_reads_no_member_who_is_in_place`；`tests/e2e/wp2/test_federation.py::test_an_applicant_whose_server_has_nobody_in_the_space_takes_the_application_back`。

第十二批（第三阶段）：建房事件写明频道属于哪个社群、建的时候加不加密（C4 的 `org.usir.origin`，WP6 提出）。

- 问题（WP6 发现）：App 照空间里的 `status` 认频道，而空间的状态由服务器说了算。服务器可以把别的社群的频道、甚至一段私聊列进来，App 就换掉收件人的规则、交出历史密钥。同一台服务器上所有社群的建房者都是同一个服务账号，只核对建房者分不出频道是谁的。
- 做法：服务账号建空间和频道时，在建房事件的内容里写明出处。房间版本 12 的房间 ID 是建房事件的哈希，写进去以后谁也改不了，App 用服务器给的内容、发送者和时间就能自己算一遍核对。理由见 [ADR 0002](../adr/0002-community-space-is-the-source-of-truth.md) 第 9 条。以前建的房间没有这个字段，App 不把它们当频道；现在没有生产数据，不补。核对不证明发送者签过名，“不加密”不能只凭这个字段得出（评审线程指出，写在 Schema 里）。
- 测试：真实 Synapse 上按 App 的办法重算四个房间的 ID，都对得上，改掉所属的空间就对不上（`test_synapse_community.py::test_the_room_ids_prove_which_channels_belong_to_a_community`）；对账器的单元测试核对自由加入时建的、改成审核以后建的频道各写了什么；两台服务器的测试核对 hs2 看到的建房事件和 hs1 的一样。
- 同时按 WP10 的建议改了 `org.usir.cause` 里 `error` 的说明：屏蔽服务器或社群以后撤销的加入也用它，用户看得到自己为什么不在社群里了。写这些事件的代码在 WP10。

第十一批（第三阶段）：解散时连不上的服务器，恢复以后也会发现社群已经解散（`usir_synapse/retention/existence.py`）。

- 问题（验证报告 07 的发现 4）：社群的服务器移出全体成员后马上删除房间，解散标记到不了当时停着的服务器，也到不了成员早已全部退出的服务器，那里的副本和文件一直留着；停着的那台恢复以后，它的成员看来社群还在。
- 做法：留着副本的服务器每天经公开接口 `join_info` 问一次社群的服务器，启动后也很快问一次，答已经解散（410）就在下一轮清除删掉副本，文件随后释放、额度归还。只认“已经解散”：连不上、答不认识这个社群的都不删，因为别的服务器上的成员可能还在里面聊天。不打交道的服务器不问。
- 接口约定：`getJoinInfo` 写明别的服务器每天来问一次，410 长期有效，也只有它会让别的服务器删副本。
- 测试：`tests/retention/test_retention.py` 新增 11 个；`tests/e2e/wp2/test_retention.py::test_a_server_that_missed_the_dissolution_drops_its_copies_after_asking` 在两台服务器上把两种情形走一遍（hs2 停着时 hs1 解散两个社群，其中一个里 hs2 的成员事先已经退出）。
- 另外修了一个偶尔漏发的问题（验证报告 04 的发现 11，写上面那个测试时碰到）：hs1 刚重启又正忙时，头一次把另一台服务器的成员同时移出几个频道，15 次里有 2 次没有送到，那名成员在自己的服务器上一直还在频道里。原因在 Synapse 启动后补发漏掉的事件的做法。对账器现在先唤醒发往那台服务器的队列，再改频道；改后同样的情形 30 次全部送到。测试：`test_another_server_is_woken_before_the_first_changes_reach_it`；测量脚本 `tests/e2e/wp2/first_burst.py`。
- issue #137 里还剩一点等 G1 确认：成员都退出了、社群还在的，副本和群文件留着（按 R06-31），和计划不同。

第十批（第三阶段）：消息被删掉时，存着文件的服务器删除文件、归还额度（`usir_synapse/media/deletions.py`），验收标准第 11 条做完。

- 做法：确认时记下的那条事件被删除（撤回）后，模块在 `on_new_event` 里看到删除事件，再经 Synapse 的管理接口把原来的消息读回来，Synapse 显示它确实已删除才动手：删文件、删声明、归还额度。一条消息带几份文件（图片和缩略图）的一起删。发的人自己、群主、管理员删都一样，不论他们在哪台服务器；没有权限的人从别的服务器发来的删除事件不算数。私聊的文件和社群头像也照此处理。
- 漏掉的删除：服务器停着时发生的删除，Synapse 事后补取历史事件时不通知模块；看到删除之后、删文件之前进程停掉也会漏。所以每次到期检查（10 分钟一次）另外核对一天没核对过的文件，每次最多 200 份，每份向管理接口读一次事件。新增的列 `checked_ts` 记下上次核对的时间（升级脚本 `002_deleted_messages.sql`）。私聊的声明不记房间，不核对，反正 3 天到期。
- `GET /media/list` 每项加 `channel_key`，App 据此找到要删的消息；释放的接口只剩没有消息的文件要用（取消的上传、换掉的头像）。
- 接口约定：`confirmMedia`、`releaseMedia`、`listCommunityMedia` 写明上面的规则，列表的 `channel_key`。
- 测试：`tests/media/test_media.py` 新增 7 个，其中 1 个是管理员和群主一样能列出、释放文件；真实 Synapse 上 1 个；`tests/e2e/wp2/test_files.py` 在两台服务器上 2 个（hs1 的群主删 hs2 成员的群文件，hs2 的管理员删 hs1 群主的群文件，普通成员删被拒绝）。
- 发现：别的服务器的文件在本服务器留下的副本，保留期和删除消息都碰不到，一直留着。要在 Synapse 的配置里设期限，已提 issue #395；WP1 在配置基线里设了三天没人看就删（#400）。
- 看过发给 WP2 的 12 条约定改动 issue，都不用改代码：#107 和 #116 用到的关闭社群、文件被治理后台删除的两个钩子早已接上，有测试；#96、#119 的屏蔽由 WP10 在加入前检查，社群预览和服务器可达性已经先问 `ctx.policy`；#314 的私聊规则认社群的房间，用的是 WP2 登记的房间类别；#141、#155、#164、#210、#216、#255、#330 是举报、目录和公告的接口，WP2 不调用。

第九批（第三阶段）：接入每个社群的成员数和每个账号加入的社群数两项上限（`usir_synapse/community/joins.py`）。R10-02 里归 WP2 的几项都接上了。

- 数值：`community.max_members` 默认 5000（项目方 2026-12-19 定的，频道数 30 早已是默认值）；`community.max_joined` 默认 200（[ADR 0005](../adr/0005-usage-limits.md)），别的服务器上的社群也算。按账号算的两项（拥有和加入的社群数）对密钥身份的新账号用低档；成员在一个社群里的文件占用按 ADR 0005 不分档，原来多乘了一次，改正了。
- 能事先拒绝的：本服务器的用户加入社群、邀请别人进已满的社群、建立社群，超限时答 403 `USIR_COMMUNITY_LIMIT_EXCEEDED`。申请和批准申请里只有批准（邀请）查社群满没满，等着审核的不占名额。
- 不能事先拒绝的：另一台服务器的成员加入已满的社群，本服务器的账号经对方服务器加入对方的社群（本服务器还没有人在里面，或者还没拿到完整的房间状态），Synapse 都不问模块。这两种加入之后马上撤销，两台开发服务器上不到一秒；同一时刻一起加入、合起来才超限的，撤销后到的。撤销的离开事件在 `org.usir.cause` 里带 `error`，写明是哪一项上限。做法见 [ADR 0002](../adr/0002-community-space-is-the-source-of-truth.md) 第 8 条。
- 群主建立社群时总能进自己的社群；上限调低时不移出任何人。
- 接口约定：`org.usir.cause` 加可有可无的 `error`；社群预览加可有可无的 `max_members`；`server_info.limits` 加 `joined_communities` 和 `members`。
- 测试：`tests/community/test_joins.py` 16 个；真实 Synapse 上 1 个（本服务器的加入、邀请、建立社群都带着错误码失败）；`tests/e2e/wp2/test_limits.py` 在两台服务器上 2 个。

第八批：WP1 的 dm 子包（#304）认出私聊之后，补了真实 Synapse 上私聊按默认 3 天清除的测试（`tests/retention/test_synapse_retention.py::test_dms_are_purged_by_the_dm_days`，其他房间设成 60 天作对照；追踪表 R05-04）。

第七批（第二阶段）：申请结束的通知（`usir_synapse/community/applications.py`），修 #296。

- 问题（WP6 在两台开发服务器上发现）：群主拒绝申请（移出敲门的人）之后，另一台服务器上的申请人收不到。Synapse 只把离开事件发给空间里有人的服务器，Matrix 的敲门提案也不管通知敲门者的服务器，申请人的 App 一直显示“已申请”。
- 做法：社群所在服务器的模块在 `on_new_event` 里看空间的成员事件，有人的身份被别人从敲门改成离开或拉黑（群主或任何一台服务器上的管理员拒绝、拉黑），就在事件通知之外查一下被替换的那条事件（`unsigned.replaces_state`，经 Synapse 的管理接口读）是不是敲门，是就用服务账号给申请人的全部设备发一条不加密的设备间消息 `org.usir.community.application_closed`（C4）。设备间消息经联邦送到对方服务器，不需要对方在房间里；对方暂时连不上时 Synapse 一直重试。解散时对账器先移出还在等的申请人、再删房间，所以由对账器在删房间之前发（`dissolved`）。本服务器的申请人也收到一条，App 只要认一种信号。批准、本人撤回、移出成员、收回邀请都不发；不打交道的服务器不发。发送经 Synapse 的设备间消息处理器（模块接口里没有），钉在 Synapse 1.167，由真实 Synapse 上的测试把关。
- 选这个做法而不是给申请人一个查申请状态的接口：查状态的接口要么让谁都能查谁申请了哪个社群，要么要在模块里自己核对联邦请求的签名，App 还得轮询。
- 接口约定：新增 `org.usir.community.application_closed`。App 一侧已接上：核心库放行这一种不加密的设备间消息（WP3 的 #336），社群引擎照它更新申请的状态（WP6），界面归 WP8。
- 测试：`tests/community/test_applications.py` 8 个（另一台服务器的申请人被拒绝并带理由、拉黑、另一台服务器的管理员拒绝、不该发的五种情形、理由截到 500 个字符、解散、不打交道的服务器、发送失败）；真实 Synapse 上 1 个（拒绝、拉黑、解散，批准和撤回不发）；`tests/e2e/wp2/test_federation.py::test_an_applicant_whose_server_has_nobody_in_the_space_hears_the_refusal`：hs2 上的申请人所在服务器在空间里没有人，hs2 收不到离开事件，但收到这条消息，之后照样能再申请。
- 另外修了两个偶尔失败的真实 Synapse 测试（WP4 在别的 PR 的 CI 上碰到）：保留期一轮的日志要等这一轮做完才写（#300）；文件到期时先删文件、再删认领并归还额度，测试改为也等额度归零。

第六批（第二阶段）：两种加入方式的跨服务器加入，服务器可达性接口（`usir_synapse/community/reachability.py`）。

- 跨服务器加入：服务端不用改。自由加入由 `test_federation.py::test_members_of_the_other_server_follow_the_space` 覆盖；新增 `test_an_admin_of_the_other_server_takes_an_application_from_there`：申请后审核的社群不能直接加入，hs2 的用户带着入群问题的回答敲门，两台服务器都看得到回答；hs1 的群主拒绝后可以再申请，hs2 的管理员批准；加入空间后对账器不代发频道邀请、记进等待名单，hs2 的管理员邀请进一个频道、本人自己加入另一个，名单跟着变；改为仅限邀请后不能再申请，hs1 的邀请照常能让 hs2 的用户进来。加入前的治理检查（不打交道的服务器、被屏蔽的社群）由治理部分的 `user_may_join_room` 做（WP10），社群包不另加。
- 服务器可达性：`GET /_usir/client/v1/servers/{server_name}/reachability`。经 Synapse 的联邦客户端探测对方的 `/_matrix/federation/v1/version`，每台服务器每分钟最多一次，其间答上一次的结果，探测中的请求等这次的结果；任何回答都算连得上，5xx、10 秒没有回答和连不上都算连不上；本服务器自己总是连得上，不打交道的服务器不探测（403 `USIR_GOVERNANCE_SERVER_BLOCKED`）；按账号限速；结果只在内存里，最多记 1 万台服务器。
- 接口约定：`getServerReachability` 写明规则，补上 400、403、429 的应答。
- 测试：`tests/community/test_reachability.py` 25 个；真实 Synapse 上 1 个（本服务器、`ip_range_blocklist` 挡住的地址、格式不对的名字）；`tests/e2e/wp2/test_preview.py` 新增 hs2 探测 hs1 和一台不存在的服务器。
- 上架资料（WP10 的建议）：`org.usir.community.listing` 的 `category` 改为按目录的分类键格式校验（`^[a-z][a-z0-9_]{0,31}$`），目录本来就拒收别的格式；写入时被拒绝。测试 `test_layer1.py::test_a_listing_takes_only_a_category_key_of_the_directory`，解析和 Schema 的一致由 `test_events.py` 核对。

第五批（第二阶段）：确认文件时核对事件（`usir_synapse/media/claims.py`）。

- 确认时经 Synapse 的管理接口读出所给的事件（WP1 在 PR 130 加的按编号读事件）：要在声明的房间里（声明的频道；社群头像是空间；私聊的文件不限房间）、由声明者发出、没有被删除；不加密的消息要在 `url`、`file.url` 或缩略图里指着这个文件，社群头像要是空间的头像事件、指着这个文件。个人头像没有事件，改看账号资料里的头像。以前只核对房间，编出来的事件也能确认，让群文件和群公告的文件一直不到期。
- 接口约定：`confirmMedia` 写明核对的规则，`room_id` 和 `event_id` 改为除个人头像外必填，补上 400、401、410 的应答。
- 测试：`tests/media/test_media.py` 新增 3 个（发文件的事件、社群头像、个人头像），真实 Synapse 上新增 2 个（不存在的事件、别的房间的事件、没带文件的、别人发的、删掉的都被拒绝；空间的头像事件和账号资料的头像能确认）。

第四批（第二阶段）：社群预览（`usir_synapse/community/preview.py`）。

- 接口：App 调用的 `GET /_usir/client/v1/communities/preview`（按账号限速），和别的服务器来取的公开接口 `GET /_usir/public/v1/join_info/{space_id}`（不用登录，按客户端地址限速）。返回名称、头像、成员数、加入方式，申请后审核的社群另有入群问题；仅限邀请的社群也返回资料，没有入群问题。加入方式和入群问题取对账器已经接受的，名称截到 64 个字符，成员数不算服务账号、最多一分钟前的。`/version` 的功能标识里因此有了 `join_info`。
- 别的服务器上的社群：先问 `ctx.policy`，不打交道的服务器和被屏蔽的社群直接拒绝，不去对方那里取；再经 Synapse 的联邦客户端取对方的 `join_info`（服务器发现、证书核对、`ip_range_blocklist` 都照 Synapse 的做法，服务器名指不到内网地址），只转交合乎约定的部分并截到上限。对方答不存在、已解散的照传；连不上、429、5xx 和不合约定的回答都算连不上（502，可重试）；对方没有 U社 模块时改用 Matrix 的房间摘要，只认空间。
- 接口约定：`previewCommunity` 加 `USIR_GOVERNANCE_COMMUNITY_BLOCKED` 和 400、401、403、410、429 的应答，写明转取和改用房间摘要的规则；`Preview` 写明每个字段从哪里来；`getJoinInfo` 加 410 的应答。
- 测试：`tests/community/test_preview.py` 40 个；真实 Synapse 上 1 个（本服务器的预览、公开接口、Synapse 的联邦客户端拒绝内网地址）；`tests/e2e/wp2/test_preview.py` 在两台服务器上 2 个。另补了改为仅限邀请后全部频道和之后新建的频道都加密的测试。
- 两台服务器的测试工具：服务器重启的那几秒里，另一台服务器发给它的请求失败，就对它退避 10 分钟，经联邦的加入立刻失败。`harness.py` 每次重启之后让两台服务器互查一次资料，清掉退避；之前整套测试偶尔失败就是这个原因。

第三批：保留期和文件（`usir_synapse/retention/`、`usir_synapse/media/`），以及转让和解散在两台服务器上的验证。

- 保留期：按房间类别算出本服务器的有效保留期（聊天频道按社群的设置、在本服务器的范围内收紧；群公告、群文件和空间不按时间清除；私聊 `retention.dm_days`；其他房间 `retention.other_days`），每小时一轮调用 `purge_history`，带上本服务器用户的消息，两路并行。经联邦回来的过期消息在 `check_event_for_spam` 里拒绝，挡住清除后的回填。每轮一行只有数字的日志。
- 别的服务器上的社群：在状态还在时记下每个副本属于哪个社群、哪个社群已经解散（升级脚本 `retention/migrations/001_copies.sql`），解散后删除全部副本。只是成员都退出了的副本不删，和计划不同，见 issue #137。
- 文件：预留之后声明（四项上限）、上传时核对大小、发出后确认，24 小时没有确认的删除；聊天频道和私聊的文件随消息到期，群文件和群公告的不到期；没有声明的上传归入系统类别（20 MB、每天 1 GB、30 天）；按社群、成员和账号统计的占用；释放、按声明列出，以及给 WP10 后台的 `GET /_usir/admin/v1/communities/{space_id}/media`。文件被治理后台删除时经 `media_deleted` 归还额度。
- 对账器：解散时对方的服务器已经删了副本、成员已经退出，踢人被拒算作完成。
- 接口约定：`server_info.retention` 加可选的 `dm_days`。
- 测试：`tests/retention/` 29 个、`tests/media/` 21 个、`tests/community/` 73 个，其中 13 个在真实的 Synapse 1.167.0 里运行；`tests/e2e/wp2/test_retention.py` 在两台服务器上压缩时间测清除、清除后翻页、文件到期、转让和解散，`purge_scale.py` 测一轮清除的耗时。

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

1. G1 之后：按冻结的接口约定核对本包的实现；贯通流程（WP6 的 App）接上之后，按它用到的地方补测试和修问题。
2. 第四阶段里不用等 G1 的都做完了。之后审各包改到本包文件的 PR，修它们和每晚的测试查出来的问题。

## 已经达到的验收标准

- 第 1 条（单台服务器）：空间和三个默认频道的权限等级、加入规则、标记事件和保留期事件。证据：`tests/community/test_reconciler.py::test_creating_a_community_sets_up_the_space_and_three_channels`；真实 Synapse 上的 `tests/community/test_synapse_community.py::test_a_new_community_has_its_space_and_three_channels`。
- 第 2 条：30 个频道上的移出、拉黑、禁言、任命管理员、全员禁言和更改加入方式，宽松限速和配置基线下都在 2.5 秒内全部一致；执行到一半用 SIGKILL 杀掉进程，重启后 1.4 秒补齐。证据：[验证报告 04](../verification/04-community-consistency.md)、`tests/e2e/wp2/test_restart.py`、`test_reconciler.py::test_a_pass_stopped_half_way_is_completed_after_a_restart`、`test_reconciler.py::test_after_a_restart_unfinished_communities_come_first`。
- 第 3 条：越权和格式不对的写入被拒绝；另一台服务器关掉检查后写入的对群主和管理员的禁言、格式不对的禁言，对账器不执行、写明原因并改回；群主不能直接改频道的权限和名称。证据：`tests/community/test_layer1.py`、`tests/e2e/wp2/test_federation.py::test_invalid_writes_of_a_server_without_checks_are_ignored_and_undone`、`test_synapse_community.py::test_layer_one_refuses_with_the_contract_codes`。
- 第 4 条：禁言在全部频道生效、到期恢复，对象在另一台服务器上时一样；对群主和管理员的禁言无效，另一台服务器的管理员写入的也一样；全员禁言时群主和管理员仍可发言。同时被禁言的人再多，禁言和撤销管理员也照样在每个频道生效（报告 04 的发现 20）。证据：`test_reconciler.py` 里的禁言测试、`tests/e2e/wp2/test_federation.py` 和 `test_limits.py` 的禁言测试。
- 第 5 条：转让后原群主在空间和全部频道都没有管理权限，7 种管理操作都被拒绝，新群主都能做，之后新建的频道也跟着新群主；两台服务器上看到的权限 1.2 秒内换好。证据：[验证报告 07](../verification/07-transfer-and-dissolve.md)、`tests/e2e/wp2/test_retention.py::test_after_a_transfer_the_old_owner_has_no_rights_left`、`test_reconciler.py::test_transferring_ownership_swaps_the_two_levels_everywhere`、`test_layer1.py::test_ownership_goes_only_to_members_of_this_server`。
- 第 6 条：解散后全体成员移出社群、频道 10 分钟后删除、目录下架的钩子被调用；另一台服务器照样删除副本（包括群公告和群文件）、删除文件、归还额度。没有聊天内容的空间两边都留 7 天，让没有在同步的手机以后也能知道（#526）。证据：验证报告 07、`tests/e2e/wp2/test_retention.py::test_dissolving_removes_everyone_and_the_other_server_drops_its_copies`、`test_reconciler.py::test_dissolving_removes_everyone_and_keeps_the_empty_space_for_days`、`tests/retention/test_retention.py::test_after_a_dissolution_the_copies_go_even_once_their_state_is_gone`、`tests/media/test_media.py::test_files_in_another_servers_community_count_and_go_with_its_copy`、`test_http_hooks.py::test_closing_a_community_dissolves_it`。解散时停着的服务器、成员早已退出的服务器也一样：`tests/e2e/wp2/test_retention.py::test_a_server_that_missed_the_dissolution_drops_its_copies_after_asking`。
- 第 8 条：聊天频道、群公告、群文件、私聊和其他房间按各自的规则清除，本服务器用户的消息一起清除；聊天频道的文件随消息到期，群文件留着。私聊由 WP1 的 dm 子包认出（#304）、按 `retention.dm_days` 清除。证据：[验证报告 06](../verification/06-retention-and-quota.md)、`tests/e2e/wp2/test_retention.py` 的前两个测试、`tests/retention/test_retention.py`、`tests/media/test_media.py::test_chat_and_dm_files_expire_with_their_messages`、真实 Synapse 上的 `tests/retention/test_synapse_retention.py::test_chat_channels_are_purged_by_the_communitys_days` 和 `test_dms_are_purged_by_the_dm_days`。
- 第 9 条：hs2 保留 3 天、hs1 保留 20 天，hs2 先清除；hs2 的成员向前翻页拿不到过期的消息，hs1 补回来的事件在 hs2 上存成没有内容的事件，下一轮删掉。证据：验证报告 06、`tests/e2e/wp2/test_retention.py::test_each_server_purges_by_its_range_and_paging_back_brings_nothing_back`、`tests/retention/test_retention.py::test_expired_events_from_other_servers_are_refused`。
- 第 10 条：四项上限、24 小时没有确认的删除并归还额度、系统类别的三条限制。证据：验证报告 06、`tests/media/test_media.py::test_the_four_limits`、`test_unconfirmed_claims_expire_and_give_the_quota_back`、`test_uploads_without_a_declaration_are_the_system_category`、`test_system_files_go_after_their_days`，真实 Synapse 上的 `tests/media/test_synapse_media.py`。确认只认发这个文件的事件：`test_the_confirming_event_must_be_the_one_the_file_was_sent_with`、真实 Synapse 上的 `test_a_file_is_confirmed_only_by_the_message_it_was_sent_with`。
- 第 12 条：新建频道后本服务器的成员直接加入，其他服务器的成员收到邀请。5000 人的社群新建频道，本服务器的近 5000 人 51 秒全部进入，另一台服务器的成员随后几秒内收到邀请。证据：`tests/community/test_synapse_together.py`、`test_reconciler.py::test_a_new_channel_takes_in_everyone_at_once`、`tests/e2e/wp2/test_federation.py::test_a_new_channel_invites_the_members_of_the_other_server`、验证报告 04 的“5000 人的社群新建频道”、“5000 人、30 个频道的社群”和发现 40。
- 第 7 条：改为申请后审核或仅限邀请后全部频道加密，之后新建的频道也加密；加密后改回自由加入被拒绝；对账器不代发已有频道的邀请，没发完的记在对账结果里；仅限邀请的社群，预览照常返回资料、没有入群问题，社群在另一台服务器上时一样。证据：`test_reconciler.py::test_switching_to_approval_encrypts_every_channel_and_keeps_new_members_waiting`、`test_reconciler.py::test_switching_to_invite_only_encrypts_every_channel_and_later_ones_too`、`test_layer1.py::test_an_encrypted_community_cannot_become_open_again`、`tests/community/test_preview.py::test_the_join_question_comes_only_while_the_community_takes_applications`、`tests/e2e/wp2/test_preview.py`。
- 第 13 条：另一台服务器上的成员加入、被移出、拉黑、解除拉黑和被禁言，各频道一致，耗时和本服务器的成员相同。刚加入就被移出时，移出也送得到（报告 04 的发现 13）；他的服务器那时停着，或者后来从备份恢复过，也补得上（发现 19）；社群所在的服务器从备份恢复过也一样（发现 22）。证据：`tests/e2e/wp2/test_federation.py::test_members_of_the_other_server_follow_the_space` 和 `test_a_removal_right_after_joining_everything_at_once_reaches_the_other_server`、`tests/e2e/wp2/test_missed_removals.py` 和 `test_recovery.py`、验证报告 04 的表。
- 第 14 条：成员数和频道数都到上限（5000 人、30 个频道）的社群里，移出、禁言、任命等操作 3 到 9 秒，新成员 5 秒进完全部频道，重启后的全量对账不到 2 秒；一轮清除平时不到 1 秒，每天一次问遍全部房间的那一轮 5 到 9 秒，启动后的第一轮约 26 秒。证据：验证报告 04 的“5000 人、30 个频道的社群”、验证报告 06 的“一轮清除的耗时”。
- 第 15 条：运营者关闭社群（WP10 的 #881），先冻结，到期才解散。冻结以后群主和管理员也不能发言和改设置，没有邀请的人进不来，成员看得到以前的内容、也能退出；别的服务器上的管理员这时写入的设置被改回；服务器重启以后仍然冻结。撤销以后权限、加入方式、成员和设置都和关闭以前一样；到期以后解散，对账器不再重建。证据：`tests/community/test_frozen.py`，真实 Synapse 上的 `tests/governance/test_synapse_closures.py::test_a_community_is_frozen_given_back_and_at_last_dissolved` 和 `tests/community/test_synapse_merges.py::test_a_frozen_community_stays_frozen_and_is_given_back_as_it_was`，两台服务器上的 `tests/e2e/wp10/closure.py`。
- 第 11 条：删除群文件后额度恢复，文件在另一台服务器上时一样；没有管理权限的成员释放不了、也删不掉别人的文件；群主和管理员都能按声明列出社群的文件和每名成员的占用，并删除任何群文件。列出的是本服务器的账号声明的文件，每台服务器只统计自己的（“技术方案”页“文件的额度和到期”）。证据：`tests/media/test_media.py::test_an_admin_lists_and_releases_files_like_the_owner`、`test_a_deleted_message_takes_its_files_with_it`、`test_files_are_released_by_their_uploader_or_the_communitys_admins`，真实 Synapse 上的 `tests/media/test_synapse_media.py::test_a_deleted_message_takes_its_file_with_it`，`tests/e2e/wp2/test_files.py`。

## 没有解决的问题

- 5000 人、30 个频道的社群里，另一台服务器的头一个成员要将近 4 分钟才进完全部频道，慢在他的服务器取回 31 个房间各 5000 人的名单；新建频道要 51 秒全体成员才全部进入。其余操作都在 16 秒以内（验证报告 04）。
- 加密的社群里新建频道，本服务器上的普通成员超过 250 人时要分几批进（一批约两秒），头一批人进去以后马上说的话，末一批读不出来（验证报告 04 的发现 40）。
- Synapse 1.167.0 只要有模块注册了 `on_new_event`，每条新事件都会在 `synapse.logging.context` 里打出几条“Re-starting finished log context”警告。用一个什么都不做的 `on_new_event` 模块就能复现，是上游的问题，不影响功能，但日志量大（批量加人时每分钟 4000 多行）。社群包的 `on_new_event` 只在别的服务器的人进社群时等一次数据库，别的时候不等待任何操作，几乎不额外增加。可以在部署的日志配置里把这个日志器调到 ERROR。
- 对账器的成员操作用到 Synapse 的内部对象（成员处理器），升级 Synapse 时要由 `test_synapse_community.py::test_the_reconcilers_joins_and_invites_are_not_rate_limited` 把关。
- 成员的服务器用以前的备份恢复过，备份之后他被移出了社群：要等他在社群里写了什么，他的服务器才会知道。在这之前他又受到邀请的话，接受不起作用，要先退出、再加入。自己退出的不能由别人重复，要他自己再退出一次（验证报告 04 的发现 19）。
- 两台服务器之间的网断了，它们和别处都还通的话，两边都不知道什么时候好的，要等下一次再试：断了不到 9 分钟的十几秒就好；更久的隔 1 分钟、2、4，最长 2 小时。有共同房间的服务器不多时好得更快，因为每 5 分钟轮着问一台（`usir_synapse/common/reconnect.py`）。
- 别的服务器落后了一截又接着说话时，从那条消息到补好之间（平常不到一秒，接连不断地来时最多一分钟），大家看到的是被撤回的样子；社群的服务器停着的话，要等它回来。升级以前就已经被撤回去的，查不出来（验证报告 04 的发现 21）。
- 从备份恢复的服务器，别处没有第二份的补不回来：只有本服务器用户的社群和频道，备份之后建立的社群；备份之后解散的社群要再解散一次（验证报告 04 的发现 22）。
- 另一台服务器的成员刚加入空间、还没收到频道邀请就自己加入频道时，可能被受限规则拒绝，App 要稍等重试，见 issue #76（WP6）。
- 成员都退出了的社群不删副本，群文件和额度留着，和计划不同（按需求文档 R06-31 做）；这台服务器之后看不到群主删除文件（社群解散问得到）。是不是照计划删除，见 issue #137，等 G1 确认。
- 确认文件时核对得了事件在不在声明的房间里、是不是声明者发的、有没有被删除，但加密的消息里是不是真带着这个文件核对不了，滥用的上限是四项额度。同一个账号的声明在一个进程里排队，Synapse 拆成多个进程时要改用数据库里的检查。
- Synapse 的任务调度偶尔让新排上的清除等到下一分钟才开始，两路并行之后没有再看到；每轮的日志记下耗时一秒以上的房间。
- 申请结束的通知是尽力送达：服务器恰好在拒绝的那一刻重启会漏发，申请人之后新登录的设备收不到。App 照旧显示申请的时间，允许撤回或再申请。发送用到 Synapse 的内部对象（设备间消息处理器），升级 Synapse 时由 `test_synapse_community.py::test_refused_banned_and_dissolved_applications_are_told_to_the_applicant` 把关；Synapse 拆成多个进程时，要在负责设备间消息的进程上发。

## 升级 Synapse 时要看的地方

下面这些用到了 Synapse 的内部对象，或者换掉了它的函数，都对着 1.167.1 写。升级时先看它们在新版本里变了没有；测试能查到多少，写在后面。WP1 的总表在 [wp1.md](wp1.md) 的“下一步”第 11 条。

- `community/restricted_joins.py` 换掉受限频道里找“谁能邀请”的两个方法，`community/crossings.py` 换掉改成员身份、请对方签邀请、给加入和离开的模板四步。真实 Synapse 上的 `tests/community/test_synapse_community.py` 跑得到前一个，后一个由每晚的 `tests/e2e/wp2/test_federation.py` 在两台服务器上跑。
- `community/together.py`：照着 Synapse 建房时一次存下几条事件的做法写的（`create_and_send_new_client_events`）：给定状态、一条接一条地写（`create_event` 的 `state_map` 和 `for_batch`），一次存下（`UnpersistedEventContext.batch_persist_unpersisted_contexts`、`handle_new_client_event`）。改成员身份时排的队（`member_linearizer`）和清除房间时用的锁要自己拿；Synapse 在加入以前看的几样（`is_room_blocked`、`users` 表的 `suspended`、`user_may_join_room`）在这里自己看，**升级时看它在 `update_membership_locked` 里有没有多看什么**；它数每个房间进来几个人的限速器（`_join_rate_per_room_limiter`），自己放进去的减掉。`tests/community/test_synapse_together.py` 在两台真的服务器上跑得到：有哪一步不成，就一个人也没有一起进，测试会失败。频道大了以后有没有又让别的请求停住，要照验证报告 04 的发现 40 再量。
- `community/matrix.py`：不限速的成员操作、设备间消息、唤醒发往别的服务器的队列、按 `unsigned.replaces_state` 往回找进空间的那一条。`test_synapse_community.py` 跑得到，唤醒队列只有每晚的测试碰得到。
- `community/knocks.py` 和 `community/matrix.py` 里给它用的：删除一个成员事件以后，让 Synapse 从数据库重新读接在它后面的那一条（`_invalidate_local_get_event_cache`，只管自己这个进程，拆成多个进程时要改），按 `unsigned.replaces_state` 往回找；申请人自己的服务器上，找他在那个房间里的成员事件（`get_membership_event_ids_for_user`），抹掉敲门的内容（`expire_event`）。真实 Synapse 上的 `test_synapse_community.py::test_the_answer_of_an_applicant_is_gone_once_the_application_is_over` 跑得到前一半，后一半只由每晚的 `tests/e2e/wp2/test_answers.py` 在两台服务器上跑。
- `community/merges.py` 和 `community/matrix.py` 里给它用的：写一个接在指定的事件后面、由指定的事件授权的事件（`create_event` 和 `handle_new_client_event`），房间状态的变化记录（`get_current_state_deltas_for_room_txn` 和它的缓存 `_curr_state_delta_stream_cache`），某个事件之后的状态，两边授权链的差（`get_auth_chain_difference`），按到达顺序翻页，`unsigned.replaces_state`。真实 Synapse 上的 `test_synapse_merges.py` 都跑得到，两台服务器上的 `tests/e2e/wp2/test_late_events.py` 每晚跑。怎样推算状态由房间版本定：换新的房间版本时，先看 `merges.py` 开头说的还成不成立。
- `community/catch_up.py` 和 `community/recovery.py`：用“请给我一个加入的模板”（`make_join`）问出别的服务器上最新的事件，用 `backfill` 成页地取，逐条交给 `on_receive_pdu`，前面缺了的交给 `common/beginnings.py`，清除房间时用的锁，房间里的服务器按加入的先后排（`get_current_hosts_in_room_ordered`，它第一次的答案一直用下去，谁进来了、谁走了要另外问 `get_current_hosts_in_room`），从一条成员事件存下时的位置看出它是不是备份以后才知道的（`internal_metadata.stream_ordering`，别的服务器随房间的状态给来的是负数），收到事件时最先问模块的 `check_event_for_spam`。没有问到时，凭 Synapse 的联邦客户端抛出哪一种错误分清对方是答不了还是不知道（`RequestSendFailed` 里包着什么，`NotRetryingDestination`）；后台任务出错时 Synapse 只记日志、交回空值，所以错误自己接住。在真实的 Synapse 上跑的是每个 PR 都跑的 `tests/community/test_synapse_two_servers.py` 和每晚的 `tests/e2e/wp2/test_recovery.py`。
- `common/reconnect.py`：用联邦客户端发一个空的事务（`put_json` 的 `ignore_backoff`、`timeout` 和 `parser`），靠的是成功以后 Synapse 两边都不再等对方；从 `current_state_events` 和 `local_current_membership` 两张表里读谁和本服务器的人在同一个房间里；改掉 `well_known_resolver` 里的 `WELL_KNOWN_INVALID_CACHE_PERIOD`。换掉要加入、申请的模板的两个函数（联邦客户端和它下面一层的 `make_membership_event`）；换掉“发到了哪里”（`get_destination_last_successful_stream_ordering`），为此读 `destination_rooms` 和 `events` 两张表，还看发送队列在内存里有什么（`_per_destination_queues`、`_pending_pdus`）；启动以后让 Synapse 看一遍有没有没发的（`notify_new_events`）。`tests/common/test_reconnect.py` 拿 Synapse 自己找服务器的代码查后一个，两台服务器怎样接上由每个 PR 都跑的 `tests/community/test_synapse_two_servers.py` 查。`production.yaml` 里 `federation` 最长的间隔要比 `CATCHUP_RETRY_INTERVAL`（1 小时）长，不然发给一台再也不回来的服务器的都一直留在内存里，`tests/deploy/test_deploy_files.py` 查。
- `common/withdrawals.py`：换掉谢绝邀请、撤回申请的两步（成员处理器的 `remote_reject_invite` 和 `remote_rescind_knock`）。告诉对方用 `do_remotely_reject_invite`，没有告诉成就用 `_generate_local_out_of_band_leave` 在这里记一条离开；过后补的时候用 `get_json`、`_make_and_verify_event` 和 `send_leave`，靠 `get_json` 抛出的错误分清对方不在还是不肯（`NotRetryingDestination`，`RequestSendFailed` 的 `can_retry`，`HttpResponseException`），靠 Synapse 自己记着隔多久再试。发之前看一个人在房间里的身份（`get_local_current_membership_for_user_in_room`）。另外包住 `_can_leave_with_room_event`：以前离开过的人，邀请还没有进房间时，不让 Synapse 自己写离开（它会当成重复的，不写）；包住 `_get_out_of_band_invite`：还没有进房间的申请，和还没有进房间的邀请一样处理（房间不收申请了以后，Synapse 不让撤回）。告诉对方以后，本服务器还有别人在房间里的（`is_host_joined`），把那条离开交给 `on_receive_pdu` 收进房间，因为对方不会发回来；又变回“已邀请”的，看他自己最后写的是不是那条离开（`get_membership_event_ids_for_user`），后来又申请了的就不补。每个 PR 都跑的 `tests/community/test_synapse_two_servers.py` 跑得到过后补的，当场告诉的由每晚的 `tests/e2e/wp2/test_federation.py` 跑。上游哪天知道撤回申请该告诉谁、没有告诉成的自己会再试，这个文件可以去掉。
- `common/lost_rooms.py`：在联邦服务器处理一批事件的函数（`_handle_pdus_in_txn`）外面加一层；用联邦客户端问房间的状态、加入的模板和单个事件；核对本服务器自己的签名（`prune_event`、`check_event_content_hash`），查一个人在房间里的身份（`get_local_current_membership_for_user_in_room`），经指定的服务器加入（`update_membership` 的 `remote_room_hosts`）；查谁在房间里（`is_host_joined`、`get_local_users_in_room`）、空间最新的事件在不在（`have_events_in_timeline`），缺的照刚收到的那样交给上面那个函数；从 `current_state_events` 和 `events` 两张表里读谁还在受邀请；问出来有人进来了，让 Synapse 写一条接在两边最后一条后面的事件（`get_latest_event_ids_in_room`、`EventCreationHandler._send_dummy_event_after_room_join`，手机上不显示）；Synapse 没有收的，单独再要一次（`get_pdu`），交给 `beginnings.py`。`tests/common/test_lost_rooms.py` 查这些还在不在，真的走一遍的是每个 PR 都跑的 `tests/community/test_synapse_two_servers.py` 和每晚的 `tests/e2e/wp2/test_recovery.py`。有两处不只要在，意思也不能变，不然没有加入过的房间也会让人进去：服务器的 `signing_key` 只是现在的这一把，换掉的不在里面（`test_a_server_has_none_of_the_keys_that_were_replaced`）；`prune_event` 留着房间 ID，签名才管得到它（`test_nobody_is_put_into_a_room_that_they_did_not_lose` 里的 `said_to_be_of_this_room`）。
- `common/beginnings.py`：在“前面的事件缺了几条时，算出一条事件之前的状态”（`_compute_event_context_with_maybe_missing_prevs`）外面加一层。凭它抛出的错误认出“没有人知道”：`FederationError` 是因为对方答了 404（`__context__` 里的 `HttpResponseException`），或者前面的刚刚没有要到（`FederationPullAttemptBackoffError`）。用联邦客户端问一条事件之前的状态（`get_room_state_ids`、`get_room_state`），缺的由 Synapse 自己的两个函数取来存下（`_auth_and_persist_outliers`、`_get_events_and_persist`），再算出状态（`compute_event_context` 的 `state_ids_before_event`）；自己要来的一条交给 `_process_pulled_events`。`tests/common/test_beginnings.py` 查这些还在不在；错误是不是还这样抛，由每个 PR 都跑的 `tests/community/test_synapse_two_servers.py` 查，去掉这个文件它就失败。上游哪天自己这样问了，这里可以去掉。
- `community/removals.py` 换掉“别的服务器问房间的事时，它的人在不在里面”这一道检查，和答它的五个函数（补消息、单个事件、房间状态的两种问法、授权链），还换掉补发时挑事件的函数（`per_destination_queue.py` 里的 `filter_events_for_server`）。单元测试拿 Synapse 自己的补发循环查后一个。刚进来就被移出的，还要看谁接在一条事件后面（`get_successor_events`）、一个人在房间里的全部成员事件（`get_membership_event_ids_for_user`）和这里收到一条事件的时间（`internal_metadata.received_ts`），每个 PR 都跑的 `tests/community/test_synapse_two_servers.py` 跑得到。自己的最后一个人退出的，看一条事件之后房间里有哪些服务器（`get_hosts_in_room_at_events`），也在那里跑到。其余只由每晚的 `tests/e2e/wp2/test_missed_removals.py` 跑到；里面的 `test_a_server_gets_what_came_before_the_removal_and_nothing_else` 和前面那个文件里的 `test_their_server_may_ask_what_the_room_was_like_before_the_join_and_no_more` 把能问的都问一遍，升级以后多出来的问法要加进去。
- `community/introductions.py`：把一条事件单独再发给一台服务器（`community/matrix.py` 里的 `send_again`，`FederationSender._send_pdu`）。`tests/community/test_synapse_two_servers.py` 跑得到。
- `community/reminders.py`：绕过发往一台服务器的队列、直接发一批事件（`TransactionManager.send_new_transaction`），按 `unsigned.replaces_state` 往回找移出。也只有上面那个文件跑得到。
- 建了一半的房间：Synapse 先存头两个事件，再一批存下其余的初始状态，而且是先问完模块（`check_event_allowed`）才存。`community/callbacks.py` 在这时记下社群，`community/reconciler.py` 据此认出没有建成的空间。每晚的 `tests/e2e/wp2/test_restart.py` 在建社群的中途杀掉服务器，查得到。
- `community/new_names.py` 换掉把新名字写进各个房间的后台任务（`ProfileHandler._update_join_states_task`，按 `UPDATE_JOIN_STATES_ACTION_NAME` 登记）和改成员身份的前后两步（`update_membership`、`update_membership_locked`），靠前一步把 `content` 原样交给后一步。`tests/community/test_new_names.py` 拿 Synapse 自己的任务来查，真的走一遍的是 `test_synapse_community.py::test_a_new_name_does_not_bring_back_who_leaves_meanwhile`。上游改好以后，去掉这个文件它也该通过。
- `community/held_back.py`：等在队列里的事件（通知器的 `pending_new_room_events`）和位置空出来时的回调。`test_a_message_waits_for_its_turn_and_no_longer` 查得到；上游改好以后，去掉这个文件它也该通过。
- 读别的服务器的回答时的大小上限：联邦客户端的 `parser` 参数和 `JsonParser.MAX_RESPONSE_SIZE`（`community/answers.py`、`retention/existence.py`）。单元测试直接用 Synapse 的读取函数查。
- `retention/history.py`：按深度和按到达顺序翻页、找清除的截止点、`expire_event`。真实 Synapse 上的 `tests/retention/test_synapse_retention.py` 查得到。上游哪天开始核对深度，这里可以简化。
- `retention/gaps.py`：在清除一个房间的旧消息的函数（`PurgeEventsStore._purge_history_txn`）外面加一层，清除前读、清除后写 `event_backward_extremities`。`tests/retention/test_gaps.py` 跑的就是 Synapse 自己的那个函数；里面的 `test_without_the_repair_it_does_not` 哪天不过了，就是上游改好了，去掉这个文件。
- `retention/purger.py`：房间版本 12 的房间 ID 就是建房事件的编号；建房者从那里读。
- `retention/left.py`：本服务器的人在一个房间里的身份和那条成员事件（`get_local_users_related_to_room`、`get_local_current_membership_for_user_in_room`），邀请和申请里附带的房间状态（`unsigned` 的 `invite_room_state`、`knock_room_state`）。`common/deletion.py`：清除房间时 Synapse 漏掉的表 `current_state_delta_stream`。真实 Synapse 上的 `tests/retention/test_synapse_left_rooms.py` 都跑得到：删掉以后把数据库的每一张表搜一遍，新版本多出一张写着两个人的表，它就失败。只在 PostgreSQL 上才写的表由每晚的 `tests/e2e/wp2/test_retention.py` 搜。

## 正在等什么

在等 G1。第一阶段做完了；第二阶段里不依赖未定接口的部分（建立社群、两种加入方式的跨服务器加入、频道消息的收发、加密社群里没发完的邀请的记录、文件的声明、上传时的核对和确认、社群预览、服务器可达性、申请结束的通知）也都做完了；第三阶段里不用等 G1 的也做完了，第四阶段里不用等的也做完了，见“下一步”第 2 条。issue #137 等审核线程在 G1 汇总时确认。

## 需要的真实凭据

无。

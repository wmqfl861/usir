# WP2 的端到端测试和测量

社群服务在两台开发服务器上的测试：社群建在 hs1，hs2 上的成员和管理员经联邦参与。测试直接对 Synapse 的客户端接口发 Matrix 请求，用开发登录接口登录，做法和 App 一样：社群的每项改动都是对空间的一次写入。只用标准库和 pytest。

## 运行

```sh
tools/dev/env.sh up                        # 宽松的限速（默认）
USIR_DEV_LIMITS=baseline tools/dev/env.sh up   # 或者配置基线的限速
cd tests/e2e/wp2
python3 -m pytest -q -p no:cacheprovider .
```

服务器从源码加载模块。改了 `server/synapse-modules/` 之后要重启两台服务器才生效：

```sh
docker compose -f server/deploy/dev/compose.yaml restart hs1 hs2
```

开发环境没有起来时，全部测试跳过；设了 `USIR_E2E_REQUIRE_ENV=1`（每晚的流水线）时改为立即以退出码 1 结束，不会因为全部跳过而算通过。

| 文件 | 内容 |
| --- | --- |
| `harness.py` | 两台服务器的小客户端（登录、读写状态、加入、敲门、踢出和封禁、发消息），发文件和删消息，以及容器的控制：重启、用 SIGKILL 杀掉、在数据库里执行 SQL、改可调数值后重启。重启之后两台服务器互查一次资料（见下文） |
| `test_federation.py` | 验收标准 3、4、7、12、13 里需要第二台服务器的部分：hs2 的成员跟着空间进出频道、被禁言到期恢复、全员禁言时群主和管理员照常发言、hs2 的管理员禁言 hs1 的成员、新建频道时邀请 hs2 的成员、hs2 的成员收到头一个邀请就同时加入全部频道，随后马上被移出，移出照样送到（验证报告 04 的发现 13）、hs2 收下邀请不答时 hs1 照样能移出别人（发现 14）、改为申请后审核、hs2 的用户带着回答申请（hs1 拒绝后再申请，hs2 的管理员批准，之后进频道要等邀请或自己加入；仅限邀请时不能申请，邀请照常）、hs2 在空间里没有人时 hs2 的申请人收到拒绝的通知（#296）、撤回申请时 hs1 那边也撤掉（#421）、hs2 关掉检查后写入不合法的设置、hs1 的成员换过手机而 hs2 不知道时，他进 hs2 的人所在的社群以后，hs2 重新查他的设备名单（ADR 0002 第 10 条）、hs2 恢复到备份以后，也查得到 hs1 的人在备份之后换的手机 |
| `test_files.py` | 验收标准 11 里需要第二台服务器的部分：hs1 的群主删掉 hs2 成员的群文件的消息，hs2 随后删除文件、归还额度；hs2 的管理员删 hs1 群主的群文件，hs1 照样归还；普通成员删被拒绝，别的文件不受影响 |
| `test_preview.py` | 验收标准 7 里的社群预览：hs2 的用户预览 hs1 上申请后审核的社群，hs2 经联邦取 hs1 的 `join_info`，入群问题、改为仅限邀请（资料照给，没有入群问题）、不存在的社群和解散都传到 hs2；不存在的服务器答连不上。服务器可达性：hs2 经联邦探测得到 hs1，探测不到不存在的服务器 |
| `test_limits.py` | 两项加入上限（R10-02）里需要第二台服务器的部分：hs1 的社群满了以后，hs1 的用户加入、邀请都被拒绝，hs2 的成员加入后马上被移出，有人退出就又能进；hs2 的账号到了加入社群数的上限，头一个加入 hs1 的社群时先加进去再自己退出，hs2 已经在那个社群里时直接被拒绝，建立社群也被拒绝。撤销的离开事件写明是哪一项上限。同时被禁言的人数（验证报告 04 的发现 20）：hs1 的社群已经有够多的人被禁言时，hs1 的群主再禁言一个被拒绝；hs2 的管理员写得进去，由 hs1 撤回，这个人照样能发言，先前被禁言的不受影响。撤销这位管理员以后，他在各个频道里都没有权限了 |
| `test_missed_removals.py` | 验证报告 04 的发现 19，验收标准 13：hs2 的成员被移出时 hs2 停着，恢复以后知道他不在任何房间里了；停得比频道的保留期还长时，hs2 让他退出接不上的频道，他再进来以后两边都收得到对方的消息；hs2 用移出之前的备份恢复，他写一条消息，hs1 就把移出再发一次；用 hs2 的签名问 hs1，只问得到移出之前的最后 20 条和那时的房间状态 |
| `test_late_events.py` | 验证报告 04 的发现 21，验收标准 4、5、13：hs2 用以前的备份恢复，还不知道这期间的拉黑、移出、禁言、转让和改为申请后审核，它的人就接着加入、移出别人、改名字；hs1 随后把空间和频道补回原样，hs2 上也一样，那时进来的人留不下，什么都没有被撤回的社群里什么也不多写。接连来几条、群主同时在做决定时也一样；hs2 不是恢复、只是停了一阵时也一样 |
| `test_recovery.py` | 验证报告 04 的发现 22，验收标准 13：hs1 从备份恢复，备份之后进来的人、拉黑、禁言、任命、转让、改为申请后审核和新建的频道，都从 hs2 补回来，逐个事件一样，谁也没有被移出过；恢复的时候 hs2 停着，hs1 的人照备份里的样子接着改名字、加入，hs2 回来以后两边的都算数。发现 23：hs1 停着的时候 hs2 上的管理员解除一个人的禁言、禁言另一个、拉黑第三个，hs1 回来以后都算数 |
| `signed_requests.py` | 在一台服务器的容器里运行（`harness.ask_as`），用这台服务器的签名向另一台问指定的几件事 |
| `test_restart.py` | 验收标准 2 的后半句：30 个频道的拉黑或全员禁言执行到一半时用 SIGKILL 杀掉 hs1，重启后自动补齐。杀早了或杀晚了就撤销重来，直到数据库显示正好做到一半。最后一个测试在 hs1 建立社群的五个时刻杀掉它：没有收到回答的 App 用同一个编号再发，不管那时建到哪里，最后只有一个社群，而且是完整的 |
| `test_retention.py` | 验证报告 06 和 07，验收标准 5、6、8、9、10 里需要第二台服务器的部分。时间压缩（保留期的一天是一秒，清除每 5 秒一轮），hs2 的聊天频道最多保留 3 天，比社群定的 20 天短：hs2 先清除同一个频道，hs2 的成员往前翻页时 hs1 补回来的旧消息被存成没有内容的事件、看不到，群公告不清除，hs1 到 20 天再清除；hs2 的成员在聊天频道里发的文件随消息到期，群文件留着，额度按社群统计；三个私聊里 hs2 乱写消息的深度（最大、最浅、浅一点），hs1 上没有一条提前删，到期的两边都清掉；hs2 停机的时间比保留期长，补来的那条已经过期，它前面的照样清掉；转让群主后原群主改设置、任命管理员、改频道、解散、移出、发群公告和删消息都被拒绝，新群主都能做，新建的频道也跟着新群主；解散后两台服务器很快删掉各自的频道，hs2 删除文件、归还额度，空间再留 30 天（压缩的），当时没有同步的手机在里面看到解散标记和自己被移出；空间也删掉以后，两台服务器上的人再开始私聊，查到的是对方最新的设备；hs2 停着的时候 hs1 解散两个社群、又重启一次（其中一个只能受邀加入，里面 hs2 的成员事先已经退出），hs2 启动以后问到解散、同样清掉，自己把成员移出空间。每一步的耗时打印出来 |
| `scale.py` | 验证报告 04 的测量，见下文 |
| `fill_rooms.py` | 一次把许多账号加进许多房间，供测量用：由 `harness.fill` 在停掉的服务器的镜像里运行，见下文 |
| `purge_scale.py` | 验证报告 06 的测量：时间压缩后读三轮清除的日志，见下文 |
| `first_burst.py` | 验证报告 04 发现 11 的测量：hs1 重启后头一批移出有没有送到 hs2，见下文 |

服务器停着的那几秒里，另一台服务器发给它的请求失败（入口代理答 502），Synapse 就对它退避 10 分钟（`destination_min_retry_interval`），这段时间里经联邦的加入立刻失败。所以 `harness.py` 每次重启之后，两台服务器互查一次对方用户的资料：资料查询不管退避，成功就清掉退避。`restart` 还要等另一台服务器发来的一条消息到了才返回：Synapse 一次只发一批，失败的一批约 4 秒、再 16 秒后重发，后面的都排在它后面；那时写的消息要 20 秒才到，保留期压缩成几秒的测试里已经过期。

`test_restart.py` 会杀掉并重启 hs1，`test_federation.py` 的最后一个测试会改 hs2 的可调数值并重启 hs2，`test_limits.py` 的三个测试各改一台服务器的可调数值、重启两次，`test_missed_removals.py` 停掉 hs2 两次、恢复 hs2 的备份一次，还重启 hs1（约三分钟），`test_late_events.py` 的三个测试两次用备份恢复 hs2、一次停掉它（约两分钟；开发环境里存着很大的社群时更久），`test_recovery.py` 的前两个测试各用备份恢复 hs1 一次，其中一次先停掉 hs2，第三个停掉 hs1、重启 hs2（约四分钟），`test_retention.py` 开始时改两台服务器的可调数值、各重启一次，结束后复原（约两分钟），`purge_scale.py` 也一样，`first_burst.py` 每一轮重启一次 hs1。它们都不适合和别人的测试同时跑。

## 测量

```sh
python3 scale.py ops --out ops.jsonl            # 30 个频道上的各项操作，本服务器和另一台服务器的成员各一遍
python3 scale.py ops --members 5000 --out ops-5000.jsonl   # 同样的操作，在 5000 人的社群里（规模上限）
python3 scale.py remote --space <空间 ID> --stamp <编号> --out remote-5000.jsonl   # hs2 的四名成员先后加入那个社群，hs2 还没有人进过它时量
python3 scale.py approve --out approve.jsonl    # 有 30 个频道的加密社群里连续批准 10 人
python3 scale.py newchannel --members 5000 --remote 50 --out big.jsonl   # 5000 人的社群新建频道，其中 50 人在 hs2
python3 scale.py latency --room <房间> --owner <群主> --member <成员>      # 大房间和小房间里发消息的耗时
python3 first_burst.py --rounds 10              # 每轮约 1 分钟：hs1 重启后头一批移出有几个没有送到 hs2
```

`ops --members` 先把成员一次放进空间和 30 个频道，约 20 分钟：逐个加入的话，房间越大越慢，要半天。`fill_rooms.py` 在 hs1 停着的时候用 Synapse 自己的代码打开它的数据库，不加载模块，成批建立并存下加入事件，留下的房间和逐个加入的一样；hs1 再启动时，对账器看到所有人都在。放好以后停在半路，用 `--space <空间 ID> --stamp <上次的编号>` 接着跑。最后一项操作把 30 个频道都改成加密，不能撤回；加 `--keep` 就不做这一项，同一个社群可以再测一遍。

`newchannel` 是逐个加入的，5000 人的社群要一个小时左右；只量新建频道时加 `--fill`，hs1 的成员同样一次放好，几分钟。它停在半路时，用 `--space <空间 ID> --stamp <上次的编号>` 接着跑：已经加入的成员不再登录（每次登录都多一个设备，另一台服务器会来补取设备列表），只补还没加入的；再加 `--key new2` 可以在同一个社群里再新建一个频道。

每项测量输出一行 JSON，同时追加到 `--out`。App 的那部分（另一台服务器的成员自己加入频道、审核人发频道邀请）由普通的 Matrix 请求代替，遇到 429 按 `retry_after_ms` 等待后重试，等待的次数和总时长记在结果里。结果和结论见 [验证报告 04](../../../docs/verification/04-community-consistency.md)，报告用到的原始数据在 `results/<日期>/`：

| 文件 | 内容 |
| --- | --- |
| `ops-loose.jsonl`、`ops-baseline.jsonl` | `scale.py ops`，宽松限速和配置基线 |
| `approve-baseline.jsonl`、`approve-baseline-before-pr84.jsonl` | `scale.py approve`，WP1 调整 `rc_message`（PR 84）之后和之前 |
| `e2e-baseline.txt` | 配置基线下跑本目录的测试，含杀进程测试的测量行 |
| `newchannel-5000-default-cache.jsonl`、`newchannel-5000-cache-100k.jsonl` | 5000 人的社群新建频道，默认事件缓存和 `event_cache_size: 100K`。后者接着前面停下的运行跑过三次，每次以一行 `environment` 开头 |
| `latency-5000.jsonl` | 发消息的耗时：注册和不注册两个回调，两种事件缓存 |
| `setup-join-rate.jsonl` | 搭建 5000 人的社群时空间成员数的变化 |
| `pyspy-joins-2600-members.txt` | 搭建到约 2600 人时 hs1 主线程的采样 |

成员数和频道数都到上限的社群（5000 人、30 个频道）在 `results/2026-12-22/`。`version` 是模块的版本：`before` 改之前，`first step (#495)`、`both steps (#511)` 少读成员事件的两步，`invitations` 另外邀请另一台服务器的成员进各频道。`random_page_cost` 是 PostgreSQL 的设置，没有写的是默认的 4：

| 文件 | 内容 |
| --- | --- |
| `ops-5000.jsonl` | `scale.py ops --members 5000 --keep`，同一个社群每个版本量一次；“改为申请后审核”不能撤回，`--keep` 跳过它，另外量了一次 |
| `startup-5000.jsonl` | hs1 启动时日志里的全量对账：社群数、全部社群的耗时、最慢的一个（就是这个社群） |
| `remote-5000.jsonl` | 另一台服务器的成员加入这个社群和退出，`each` 是每个频道的加入请求。做法和 `scale.py remote` 一样。`results/2026-12-23/` 里的同名文件是后来的成员再量几次：`invitations, not crossing joins` 是邀请和加入互相等以后（发现 13），`invitations, waiting until they are in the room` 是接受邀请的人等邀请成了房间的一部分再加入以后（发现 18） |
| `remove-channel-5000.jsonl`（在 `results/2026-12-23/`） | 从这个社群里去掉一个频道，紧接着拉黑一个人（发现 16）。`everyone taken out first` 是原来的做法，`silent at once, deleted with everyone in it` 是现在的。`message_elsewhere_ms` 是等删除的时候在别的频道里发一条消息的中位数和最大值 |
| `newchannel-31st.jsonl` | 在这个社群里再新建频道，从 hs1 自己记的时间整理：`each_500_s` 是每满 500 人的秒数 |
| `latency-5000.jsonl` | 这个社群的频道里和 3 人的频道里发消息的耗时 |

清除的测量：

```sh
python3 purge_scale.py --out purge.jsonl                 # 两台服务器各读三轮，结束后复原
python3 purge_scale.py --server hs1 --keep --out purge.jsonl   # 只测 hs1，留着压缩的时间
```

时间压缩后，第一轮把聊天频道里 90 秒以前、其他房间里 3 秒以前的消息都清掉，报告 04 那个 5000 人的社群里全部成员的加入事件都在这条线以前，所以第一轮就是这些大房间的第一次清除。每轮的数字取自模块自己的日志行，清除前后另记大房间的事件数。结果和结论见 [验证报告 06](../../../docs/verification/06-retention-and-quota.md) 和 [验证报告 07](../../../docs/verification/07-transfer-and-dissolve.md)：

| 文件 | 内容 |
| --- | --- |
| `purge-loose.jsonl` | `purge_scale.py`，两路并行的清除，hs1 和 hs2 各三轮，以及清除前后的大房间 |
| `purge-rounds-sequential-hs1.txt` | 改成两路并行之前，一次一个房间时 hs1 的第一轮 |
| `purge-first-hs1-tasks.jsonl` | 同一次的第一轮里 Synapse 自己记下的每个清除任务的耗时，以及第二轮任务调度的停顿，从 hs1 的日志整理 |
| `e2e-retention-loose.txt` | 宽松限速下跑 `test_retention.py`，带每一步的耗时 |

`results/2026-12-22/purge-5000.jsonl` 是 5000 人、30 个频道的社群所在的两台服务器上的清除。`version` 是 `before`（每轮问遍全部房间）或 `only what came due`（只问有消息到期的，第一轮和每天一轮除外）；`usual days` 是平常的天数，把间隔改成 10 秒读三轮；带 `days` 的几行是 `purge_scale.py --server hs1`。

`results/2026-12-23/purge-5000.jsonl` 是同一个社群上清到第一条没到期的消息为止的做法。`days` 写 `every round asks about every room` 的几行是把 `FULL_ROUND_MS` 改成 1 量的：第二、三轮就相当于每天问遍全部的那一轮，第一轮是启动后的。

解散的做法改过以后（报告 07），在 `results/2026-12-22/`：

| 文件 | 内容 |
| --- | --- |
| `e2e-dissolve.txt` | 宽松限速下跑 `test_retention.py` 里转让和解散的三个测试，带每一步的耗时 |
| `dissolve-5000.jsonl` | 解散一个 5000 人、30 个频道的社群。第一行是解散之前，之后大约每 30 秒一行，`t` 是解散以后的秒数：`closed_*` 是谁也不能再发言的频道数（hs2 上只看得到有它的用户在里面的那一个），`in_space_*` 是还在空间里的人数（hs1 上最后剩服务账号），`held_*` 是还没删的频道数，`rss*` 是 Synapse 的内存（MiB），`reached` 是哪一项到头了。最后三行从日志整理：每个频道删除多久，删除期间在别的房间里发一条消息多久 |

## 代码检查

```sh
ruff check . && ruff format --check .   # 在本目录执行；配置沿用 server/synapse-modules 的
```

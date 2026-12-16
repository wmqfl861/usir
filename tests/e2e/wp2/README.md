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

开发环境没有起来时，全部测试跳过。

| 文件 | 内容 |
| --- | --- |
| `harness.py` | 两台服务器的小客户端（登录、读写状态、加入、敲门、踢出和封禁、发消息），以及容器的控制：重启、用 SIGKILL 杀掉、在数据库里执行 SQL、改可调数值后重启 |
| `test_federation.py` | 验收标准 3、4、7、12、13 里需要第二台服务器的部分：hs2 的成员跟着空间进出频道、被禁言到期恢复、全员禁言时群主和管理员照常发言、hs2 的管理员禁言 hs1 的成员、新建频道时邀请 hs2 的成员、改为申请后审核、hs2 关掉检查后写入不合法的设置 |
| `test_restart.py` | 验收标准 2 的后半句：30 个频道的拉黑或全员禁言执行到一半时用 SIGKILL 杀掉 hs1，重启后自动补齐。杀早了或杀晚了就撤销重来，直到数据库显示正好做到一半 |
| `scale.py` | 验证报告 04 的测量，见下文 |

`test_restart.py` 会杀掉并重启 hs1，`test_federation.py` 的最后一个测试会改 hs2 的可调数值并重启 hs2，结束后复原。两者都不适合和别人的测试同时跑。

## 测量

```sh
python3 scale.py ops --out ops.jsonl            # 30 个频道上的各项操作，本服务器和另一台服务器的成员各一遍
python3 scale.py approve --out approve.jsonl    # 有 30 个频道的加密社群里连续批准 10 人
python3 scale.py newchannel --members 5000 --remote 50 --out big.jsonl   # 5000 人的社群新建频道，其中 50 人在 hs2
python3 scale.py latency --room <房间> --owner <群主> --member <成员>      # 大房间和小房间里发消息的耗时
```

搭建 5000 人的社群要一个小时左右。`newchannel` 停在半路时，用 `--space <空间 ID> --stamp <上次的编号>` 接着跑：已经加入的成员不再登录（每次登录都多一个设备，另一台服务器会来补取设备列表），只补还没加入的；再加 `--key new2` 可以在同一个社群里再新建一个频道。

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

## 代码检查

```sh
ruff check . && ruff format --check .   # 在本目录执行；配置沿用 server/synapse-modules 的
```

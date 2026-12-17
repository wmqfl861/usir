# 验证 05 的原型：加密历史共享

验证报告见 [docs/verification/05-encrypted-history-sharing.md](../../../../docs/verification/05-encrypted-history-sharing.md)。

这个原型直接用 matrix-sdk 0.20.0，打开“邀请时交出历史”（MSC4268，`with_enable_share_history_on_invite(true)`），密钥只发给本人交叉签名过的设备（`IdentityBasedStrategy`），和 App 将来的设置一样。每个人是一个独立的客户端：自己的存储目录、建立交叉签名、后台持续同步。社群由 WP2 的对账器在 hs1 上建立和维护，原型只做 App 一侧的事。

## 运行

```sh
tools/dev/env.sh up                     # 两台开发服务器
cd core/spikes/wp6/history-sharing
CARGO_TARGET_DIR=$(git rev-parse --show-toplevel)/core/target cargo build --release
../../../target/release/spike-wp6-history-sharing main --channels 30 --sessions 400 --other-sessions 100 --out main.json
../../../target/release/spike-wp6-history-sharing scale --levels 100,1000,5000,10000 --out scale.json
tools/dev/env.sh reset && tools/dev/env.sh up
../../../target/release/spike-wp6-history-sharing keyrule --out keyrule.json
../../../target/release/spike-wp6-history-sharing cutoff --old 8250 --new 2700 --out cutoff.json
```

`main` 的对抗测试和 `keyrule` 都会让服务账号的设备上传密钥，这一步改不回来；再跑其中任何一个之前先 `tools/dev/env.sh reset` 再 `up`，否则 `main` 的对抗测试会跳过，`keyrule` 会直接停下。`main` 结尾的额度测试会两次修改 hs1 的可调数值并重启 hs1，结束时改回默认值。

时间用 release 编译测量；debug 编译的加密运算慢得多。

## 场景

`main`：hs1 上一个社群，群主和管理员 A、成员 1 在 hs1，管理员 B、成员 2 在 hs2。

1. 自由加入的社群，扩到 `--channels` 个频道（群公告、群文件和聊天频道），四人加入：hs1 的由对账器拉进每个频道，hs2 的由“App”逐个加入频道（#76 的稍等重试）。设两位管理员，每个频道发一条不加密的消息，然后改为审批加入，对账器给全部频道开启加密。
2. 生成历史：每个聊天频道 `--sessions` 个 Megolm 会话，群公告和群文件各 `--other-sessions` 个。每条消息之前丢掉当前的房间密钥，所以一条消息一个会话，等于会话轮换了这么多次。等两位管理员都持有全部密钥。
3. 审批：hs2 上的申请人敲门，管理员 A 先邀请进空间，再按群公告、群文件、聊天频道的顺序逐个邀请；SDK 每次邀请前打包这个频道的历史密钥、作为加密文件上传、经设备间消息发给对方。记录每个邀请的耗时、密钥包的字节数（服务器的 `local_media_repository`）、是否记为系统类别（`usir_media_system`），以及每个包里的密钥数（SDK 的日志）。申请人先接受空间的邀请，再只接受空间列为频道的房间邀请，然后逐个频道读完全部历史。
4. 之后新建的频道：群主加一个频道，对账器把 hs2 的成员邀请进去，成员的 App 核对空间确实列出了它再接受，能读到其中全部消息。
5. 关闭“新成员可以看到加入前的历史”：聊天频道改为 `joined` 后，再批准一个人：聊天频道不上传密钥包，群公告和群文件照常；新成员读不到聊天频道里加入前的加密消息，加入后的能读到。然后改回来。
6. 补齐：管理员 A 发了空间、群公告、群文件和几个聊天频道的邀请后离线；新成员接受这些邀请；对账器的 `pending_invites` 列出其余频道；管理员 B 的 App 按这个清单接着邀请；新成员在全部频道读到历史。
7. 兜底：只邀请进空间，新成员在等待清单上等全部频道；（App 的时钟过了 24 小时）新成员自行加入聊天频道，只能读到加入之后的消息；群公告和群文件留在等待清单上，管理员 B 补齐后能读到历史。
8. 对抗：服务器运营者用服务账号的令牌让服务设备上传密钥并建立交叉签名，看成员的新消息是否发给它；它能下载密钥包文件，但解不开。
9. 与验证 06 合测：密钥包计入系统类别和当天的用量；密钥包上传超过 `media.system_days` 被删除后再接受邀请，读不到历史；当天的系统类别额度用完时，SDK 的邀请整个失败，对方没有收到邀请。

`keyrule`：服务账号的对抗测试换成核心库的 Matrix 客户端（`usir-matrix`，WP3 的 #177 加上了密钥接收者的规则）。hs1 上一个社群，两个成员用 `usir-matrix`，给频道设 `KeyRule::Community`；hs2 上一个成员用现成的 matrix-sdk 读消息。运营者让服务账号的设备上传密钥并建立交叉签名之后，两个成员发的消息服务账号一条也读不到，别的成员照常读到；作为对照，群主用现成的 matrix-sdk 发一条，服务账号读得到，说明这个测试看得出泄露。另查没设规则时加密消息发不出去，以及成员的 App 收到“建房者有设备”的告警。

`cutoff`：#214 和 #295 的重测，用核心库的客户端（`usir-matrix`，WP3 的 #266 带历史的邀请和 #329 的往回翻页，配了真实的时钟），全部在 hs1。运营者建一个频道（`rotation_period_msgs: 1`，一条消息一个会话），`--senders` 个成员先发 `--old` 条，记下截止时间，再发 `--new` 条。管理员 A 的手机一直同步，同步漏掉的消息不另外去取，和 App 一样靠邀请时往回翻；管理员 B 的手机在这期间离线，之后再同步。A 按截止时间邀请新成员 1、不设截止邀请新成员 2，B 按截止时间邀请新成员 3；记录每个包的字节数、邀请和加入的耗时、新成员读得到哪些消息、A 的同步漏掉了几条、B 看到了几条。

`scale`：一个社群只用 `general` 一个频道，`--senders` 个人轮流发消息，会话数逐级增加到 `--levels` 的每一级；每一级批准一个新成员，记录密钥包的字节数、每个密钥的字节数、邀请耗时、新成员加入并导入的耗时。

结果是一个 JSON 文件：`checks` 是逐项检查，`data` 是测量值。

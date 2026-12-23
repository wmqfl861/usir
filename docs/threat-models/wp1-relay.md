# WP1 威胁模型：中继的凭据和每天的流量上限

- 负责方：wp1
- 范围：服务器模块的 `usir_synapse.relay`（凭据和标签、流量的计数和上限、切断会话），一键安装里的中继（coturn）、中继的统计（Valkey）和 coturn 的命令行，中继和入口代理共用的 TCP 443（HAProxy，容器 `port443`），数据库在本机上的登录规则（中继和它们共用宿主网络），以及部署自检里相应的几项。经中继的数据通道本身（DTLS、Noise 握手、隐藏 IP）见 WP5 的 [wp5-dm](wp5-dm.md)；登录和注册见 [wp1-login](wp1-login.md)。
- 依据：需求 R07-38、R07-44；技术方案“中继”和“不保留 IP”；C3 `contracts/http/client-auth.yaml` 的 `getRelayCredentials`；`contracts/errors/relay.yaml`；[ADR 0011](../adr/0011-relay-traffic-cap.md)、[ADR 0021](../adr/0021-relay-on-port-443.md)；`server/synapse-modules/README.md` 的“通话中继”、`server/deploy/README.md`
- 日期：2026-12-23

## 要保护的资产

| 编号 | 资产 | 为什么要紧 |
| --- | --- | --- |
| V1 | 中继的带宽和运营者的流量费用 | 中继转发全部数据，大文件占带宽（R07-44） |
| V2 | 用户的网络地址 | coturn 看得到每个会话的手机地址，它的状态键和状态消息、命令行的会话列表里都有；技术方案要求服务器不保留 IP |
| V3 | 标签和账号的对应 | 标签不是账号 ID，只有模块对得上；对上了就知道谁在什么时候经中继传了多少 |
| V4 | 中继的共享密钥，统计和命令行的密码 | 共享密钥能签任何凭据；命令行能列出会话（带地址）、取消任何会话；统计的密码能读或伪造流量报告 |
| V5 | 正在进行的中继会话 | 被别人切断就是拒绝服务 |

## 参与方和信任边界

- 手机：用本服务器签发的凭据连本服务器的 coturn（UDP 和 TCP 3478、TCP 443，转发用 UDP 49152 到 49999）。
- 443 端口的分流（HAProxy）：看每个连接的第一个字节，发给中继的经 127.0.0.1:3478 交给 coturn，其余的经一个 Unix 套接字交给入口代理，前面加上客户端的地址（PROXY 协议）。它看得到每个连接的地址和加密后的数据，没有 TLS 的私钥，也没有别的密钥，不写日志。
- coturn：自己核对凭据，到期时间只在分配时核对；把流量报告发布到 127.0.0.1:6390；命令行只在 127.0.0.1:5766 上。不写日志。
- 中继的统计（Valkey，容器 `turn-stats`）：只在 127.0.0.1 上，只在内存里。
- 模块（Synapse 进程里）：签凭据，订阅流量报告，计数，达到上限、暂停和注销时经命令行切断会话。
- 本机上的其他程序：推送网关以外的容器都用宿主网络，127.0.0.1 上的服务它们也连得到，但要密码；密码在 `secrets/` 下，只有用它的容器读得到。
- 运营者：有 root，能看到一切。

## 攻击者和他们的能力

| 编号 | 攻击者 | 能力 |
| --- | --- | --- |
| U | 本服务器上的普通账号，可能用改造过的客户端 | 要凭据、开很多分配、凭据过期后一直刷新、发任意数据 |
| X | 互联网上的任何人 | 连得到 443、3478 和转发的端口，没有凭据 |
| L | 本机上的其他程序（比如同机的别的服务被攻破了） | 连得到 127.0.0.1 上的端口，读不到 `secrets/` 下的文件 |
| E | 读得到日志或数据库导出的人 | 读，不能改 |

## 威胁、应对和测试

| 编号 | 威胁 | 攻击者 | 应对 | 测试 |
| --- | --- | --- | --- | --- |
| T1 | 超过每天的流量上限：开很多分配，凭据过期后一直刷新，一天里要很多凭据 | U | 按账号计数，不按凭据：一个账号一天一个标签，所有分配的报告加在一起；达到上限后不再签发凭据，并切断这个账号所有标签下的会话，报告还在来时每 60 秒再切一次；每个凭据最多 12 个同时的分配，凭据每个账号 20 次之后每 30 秒一次 | `tests/relay/test_traffic.py::test_over_the_cap_no_credentials_until_the_next_day`、`test_sessions_over_the_cap_are_cancelled`；本机安装的服务器上的实测（进度页“中继的流量上限”） |
| T2 | 用中继不会转发的数据刷入站带宽（没有许可的数据） | U | coturn 不转发；这些字节照样计入，只是到分配结束时才报告 | 实测，见 ADR 0011 背景第 2 条；剩余风险 R3 |
| T3 | 被暂停或注销的账号接着用已有的会话 | U | 暂停（`account_suspended`）和注销（`account_deactivated`）时切断它的会话，注销还删掉标签和计数 | `test_suspension_and_deactivation_end_the_sessions`、`tests/auth/test_deactivate.py::test_the_other_sub_packages_hear_of_it` |
| T4 | 冒用别人的标签：让自己的流量算到别人头上，或者切断别人的会话 | U | 标签是随机的 16 字节，只在凭据里出现；没有共享密钥算不出口令，coturn 不认；报告的用户名要正好是 `<数字>:<22 个字符>`，切断时只取用户名正好是这个标签的会话 | `test_only_the_accounts_own_sessions_are_cancelled`、`test_reports` |
| T5 | 从统计里读到手机的地址 | L、E | 统计只在 127.0.0.1 上、要密码、不存盘；访问控制让 coturn 只能发布流量报告，带地址的状态键和状态消息写不进去，模块的用户只能订阅流量报告；不带密码只能 `PING` | 自检的两项（`stats_acl_check`），`tests/deploy/test_deploy_files.py::test_the_relays_statistics_get_two_users_by_the_hashes_of_their_passwords`、`test_the_relays_statistics_listen_on_127_0_0_1_and_keep_nothing` |
| T6 | 用 coturn 的命令行列出会话和地址、切断别人的会话 | L | 只在 127.0.0.1 上，要密码（随机 32 字节），密码只有模块和 coturn 读得到；模块读到的会话列表只取会话编号和用户名，不记、不存 | 自检“只在本机的服务”，`tests/deploy/test_deploy_files.py::test_the_relay_gets_the_passwords_of_its_command_line_and_its_statistics` |
| T7 | 从外面连统计或命令行 | X | 两个都只听 127.0.0.1；自检从本机的每个别的地址去连，连得上就不通过 | `tests/deploy/test_selfcheck.py::test_services_meant_for_this_host_alone`，CI 的 `server / install` 每次全新安装都跑自检 |
| T8 | 往统计里发假的报告，把别人的账号推过上限 | L | 只有 coturn 的用户能发布，要它的密码，密码文件只有 root 读得到 | 自检的“模块的用户只能订阅流量报告”（发布答 `NOPERM`） |
| T9 | 日志里留下标签、会话编号、地址或密码 | E | 模块只记数目和出错的类型；密码不进日志，也不进对象的 `repr`；coturn 不写日志，Valkey 只记警告 | `test_logs_say_nothing_of_accounts_sessions_or_addresses`，自检的日志检查 |
| T10 | 统计或命令行出问题时上限失效 | — | 连不上统计时按 1、2、4 秒直到 60 秒重连，只记一次警告；切断失败时下一次报告再试；凭据照样按已有的计数拒签 | `test_a_listener_that_is_refused_tries_again`、`test_a_quiet_subscription_is_pinged`、`test_a_command_line_that_fails`；重启统计库的实测 |
| T11 | 经 127.0.0.1 不用密码登录数据库，读写所有表（标签和账号的对应、令牌、身份散列） | L | initdb 写在数据目录里的 `pg_hba.conf` 信任 127.0.0.1，而所有容器都用宿主网络，被攻破的 coturn 或本机的任何用户都连得上。compose.yaml 让 PostgreSQL 改用 `server/deploy/postgres/pg_hba.conf`：TCP 上要密码（SCRAM），密码只在 Synapse 的 pgpass 里；不要密码的只有容器里的 Unix 套接字，要 `docker compose exec`，也就是宿主上的 root。以前装的服务器重新运行 install.sh 就换上 | `tests/deploy/test_deploy_files.py::test_the_database_wants_the_password_over_tcp`，自检的“数据库在 127.0.0.1 上也要密码”（`password_check`），CI 的 `server / install`；本机安装的服务器上用宿主的 `nobody` 免密和用错的密码各连一次，都被拒 |
| T12 | 在 443 端口上冒充别的地址，躲过按地址的限速，或者让别人被限速 | X、L | 地址由 HAProxy 从连接上取，放在它自己发的 PROXY 头里；从外面发来的 PROXY 头当成数据，TLS 握手失败。入口代理只在一个 Unix 套接字上认这个头，套接字在只有两个容器挂载的卷里，本机的其他用户打不开 | `tests/deploy/test_port443.py`；`tests/e2e/wp1/two_servers.sh` 从两个地址各试一次：一个用完次数，另一个不受影响；本机安装的服务器上从外面发两种 PROXY 头，都被断开 |
| T13 | 占满 443 端口的连接，网页、接口、联邦和中继都连不上 | X | 不说话的连接，中继那边 60 秒、入口代理那边约 70 秒断开；没了应答的手机约两分半钟断开。一个不动的连接约占 50 KB 内存，大半在入口代理里。最多的连接数按机器的内存算，每 256 KB 一个，占满时约占内存的五分之一，再多的排队；以前没有上限，能把内存用完。一个地址（IPv6 按 /64）最多占其中的四分之一，所以一台电脑占不满，别人照常用。剩余风险 R5 | `tests/deploy/test_port443.py`；2 GB 内存的机器上的实测：一个地址要 3000 个，得到 1953 个，别人的请求照样很快；五个地址合起来占满 7801 个，内存多用约 390 MB，放开以后马上恢复 |
| T14 | 拿下分流程序，再往里走 | X | 它只搬运字节，不解析 HTTP 和 TLS。开好端口以后换成自己的用户，没有任何特权，根目录里只有那个套接字，文件系统只读，不能再提权。被拿下的话，能冒充任何客户端地址，能切断连接，读不到 TLS 里面的内容；127.0.0.1 上的服务还要密码 | `tests/deploy/test_port443.py`；本机安装的服务器上看过进程的用户和权限 |
| T15 | 分流程序把客户端的地址写进日志 | E | 配置里没有 `log`，只有启动、停止和自己出错时的几行，里面是数目 | `tests/deploy/test_port443.py`；自检的日志检查包括它 |

## 接受的剩余风险

- R1 超过上限到切断之间，每个同时在转发的分配最多多转发一次报告的量（2048 个包，约 2 MB），加上落库和切断的十几秒。
- R2 Synapse 重启期间发布的报告没人收，那部分流量不计，只会少算。
- R3 没有许可、中继不转发的数据只在分配结束时报告，分配结束之前不会因为它们切断。这些数据占的是中继的入站带宽，不会转发出去。
- R4 运营者能看到一切：coturn 的会话和地址、统计、数据库里的标签和计数（技术方案“不保留 IP”说的是默认配置不保留，不是运营者看不到）。
- R5 有几个地址的人就能占满 443 端口的连接，流量够大的能占满带宽，要由机房或者云服务商来挡。给一个地址的份额不能再小：公司、学校和手机运营商后面，很多人共用一个地址。占满的时候别人连不上，服务器的内存够用，放开就恢复。

## 后续工作

- 经 TLS 连中继：从中国大陆连接的实测（验证 03）说明需要时再做，理由见 ADR 0021。
- 开发环境加上统计库和 coturn 的命令行，在两台服务器之间测流量上限的端到端（和 WP0 商量）。

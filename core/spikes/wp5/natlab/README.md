# 验证 02 的容器网络部分：几种 NAT 组合下的直连

报告见 [docs/verification/02-p2p-success-rate.md](../../../../docs/verification/02-p2p-success-rate.md)。这里是测量程序和搭网络的脚本，G1 时清理。

真实的 `WebRtcConnector`（`usir-p2p`）跑在两个网络命名空间里，各自在一种 NAT 后面；两台 coturn 和一个牵线中转站在“公网”上。每一次测量是同一个连接器发出的一个新邀请，和私聊引擎发起连接的方式一样，记下牵线往返、收集候选和连通的时间，以及 ICE 最后选中的路是直连还是经中继。

## 网络

```text
           lab-phone-a                                   lab-phone-b
            10.0.1.2                                      10.0.2.2
               |                                             |
           lab-nat-a  198.51.100.101          198.51.100.102  lab-nat-b
               |                                             |
   ============================ lab-wan（br0）============================
       198.51.100.10 甲方服务器的 coturn     198.51.100.11 乙方服务器的 coturn
       198.51.100.20 牵线中转站（代替两台 Matrix 服务器）
```

“公网”是 198.51.100.0/24（TEST-NET-2）。每一侧是下面的一种：

| 名字 | 做法 | 相当于 |
| --- | --- | --- |
| `public` | 手机直接接在公网上 | 有公网地址 |
| `cone` | `MASQUERADE` | 端口受限的锥形 NAT：同一个内网端口去哪里都映射到同一个外网端口，只放进回应 |
| `fullcone` | `MASQUERADE`，外面来的 UDP 一律转给手机 | 全锥形 NAT |
| `symmetric` | `MASQUERADE --random-fully` | 对称 NAT：每个目的地址一个随机端口 |
| `udpblocked` | `cone`，再丢掉一切发出去的 UDP | 只能用 TCP 连中继的网络 |
| `cgnat` | 两层 `cone`，外层是运营商的 100.64.0.0/10 | 运营商级 NAT 后面的家用路由器 |

另有 `samelan`：两台手机在同一个局域网、同一个 `cone` 后面。情形写成“甲方-乙方”，例如 `cone-symmetric`。

每台 NAT 都丢掉外面主动发来的包，和家用路由器的防火墙一样。每条接入线路（NAT 或公网手机到公网）单向延迟 `DELAY_MS`（默认 25 毫秒），所以两台手机之间直连的往返是 4 × 25 = 100 毫秒，经牵线中转站的往返也是 100 毫秒。

coturn 的配置照装好的服务器（`server/deploy/coturn/turnserver.conf`）：TURN REST 凭据、`no-tcp-relay`、每个凭据最多 12 个分配、拒绝内网和特殊用途的地址；只有一处不同，实验室的“公网”198.51.100.0/24 是可以转发的地址。两台 coturn 的共享密钥每次随机生成，不落盘之外的地方。

## 运行

要 root（网络命名空间和 iptables）、iproute2、iptables、coturn 和 Python 3.12 以上（`os.setns`），以及 `/dev/net/tun`。

```sh
cd core/spikes/wp5/natlab
CARGO_TARGET_DIR=$(git rev-parse --show-toplevel)/core/target cargo build --release
sudo ./lab.sh cone-cone 20                               # 一种情形，20 次
sudo RESULTS=results/lab1 RUN_ID=lab1 ./lab.sh all 20    # 全部情形
python3 summarize.py results/lab1/*.jsonl                # 报告里的表
```

结果默认写进 `results/<情形>.jsonl`。报告用的数据：`results/lab1/`（往返 100 毫秒，十种情形各 20 次），`results/rtt200/` 和 `results/rtt300/`（`DELAY_MS=50` 和 `75`，四种情形各 10 次），`results/relay-wait-0/`（把 `usir-p2p` 里经中继的路等直连的 1 秒改成 0 编出的对照，用 `NATLAB_BIN` 指定那个程序）。一次测量一行：

| 字段 | 含义 |
| --- | --- |
| `case` | 情形，带 `RUN_ID` 时前面加上它 |
| `trial` | 第几次 |
| `kind` | ICE 选中的路：`Direct` 或 `Relayed`；没连上时是 `null` |
| `answered_ms` | 从发出邀请到收到应答：牵线往返 |
| `gathered_ms` | 从发出邀请到本机的候选收集完：收集候选 |
| `connected_ms` | 从发出邀请到通道建好、握手完成：连通 |
| `echo` | 通道上发一帧，对方原样发回来 |
| `error` | 没连上时连接器给的错误码和说明 |

候选是边收集边发的（trickle），连通不等收集完，所以 `gathered_ms` 可以比 `connected_ms` 大，也可以是 `null`（连上的时候还没收集完，例如 `udpblocked` 等 STUN 超时）。

可以调的环境变量：

| 变量 | 默认 | 作用 |
| --- | --- | --- |
| `DELAY_MS` | 25 | 每条接入线路的单向延迟；0 表示不加延迟，直接用 veth |
| `NAT_FIREWALL` | 1 | 0 表示 NAT 不丢外面主动发来的包（见下面的第二条） |
| `TURN_USER_QUOTA` | 12 | coturn 每个凭据的分配上限 |
| `RESULTS` | `results` | 结果目录 |
| `RUN_ID` | 无 | 写进 `case` 的标记 |
| `KEEP_LOGS` | 无 | 设了就保留临时目录里的日志（两台手机、coturn） |
| `NATLAB_LOG` | 无 | `debug` 或 `trace`：webrtc-rs 的日志写进两台手机的日志 |
| `TURN_VERBOSE` | 无 | 设了就让 coturn 写详细日志 |

## 搭的时候碰到的三件事

1. 开发容器的内核没有 netem，`tc qdisc ... netem` 报“Specified qdisc kind is unknown”。所以有延迟的线路是两个 TAP 设备，中间由 `delaylink.py` 转发，每一帧晚 `DELAY_MS` 再交出去。
2. 只用 `MASQUERADE`、不加防火墙时，外面先到的连通性检查（对方的候选先发过来）在 NAT 上留下一条连接跟踪记录，NAT 回一个 ICMP 端口不可达，而且这条记录占着端口：本机随后发往同一个地址的包被映射到另一个端口，端口受限的锥形 NAT 就像对称 NAT 一样打不通。家用路由器的防火墙在连接跟踪确认之前就丢掉这类包，所以每台 NAT 都加了 `INPUT -m conntrack --ctstate NEW,INVALID -j DROP`。
3. coturn 不拒绝内网地址时，会按对方的内网候选（例如 10.0.2.2）建许可、往那里转发；实验室的“公网”没有默认路由，发送失败，coturn 随即结束这个分配（日志里是 `closed ... reason: general`），经中继的路全部断掉。装好的服务器拒绝内网地址，所以照它配置。公网上的服务器有默认路由，发往内网地址的包只会在路上被丢掉，不会走到这一步。

## 不代表什么

- 牵线中转站只是转发一行 JSON，没有 Matrix 的同步和联邦，所以 `answered_ms` 只是网络往返。真实的牵线往返由命令行客户端在开发环境里测，手机网络上的由 WP9 的测量 App 测。
- 网络没有丢包、抖动和带宽限制；NAT 只有这几种 Linux 的做法。真实手机网络的数据由测量 App 收回。

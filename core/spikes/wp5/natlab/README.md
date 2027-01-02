# 验证 02 的容器网络部分：几种 NAT 组合下的直连，很差的和会变的网络里的私聊

报告见 [docs/verification/02-p2p-success-rate.md](../../../../docs/verification/02-p2p-success-rate.md)。这里是测量程序和搭网络的脚本，不进 App。能量两样：

- 一条连接：`lab.sh cone-cone 20`。
- 一段私聊：`lab.sh chats roam`，两套完整的私聊引擎边聊边换网络、断网、丢包，见下面的“一段私聊”。

一条连接是这样量的：真实的 `WebRtcConnector`（`usir-p2p`）跑在两个网络命名空间里，各自在一种 NAT 后面；两台 coturn 和一个牵线中转站在“公网”上。每一次测量是同一个连接器发出的一个新邀请，和私聊引擎发起连接的方式一样，记下牵线往返、收集候选和连通的时间，以及 ICE 最后选中的路是直连还是经中继。通道建好以后发一帧，对方在后面添上它看到的是哪条路，再发回来。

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

线路还可以是坏的。`delaylink.py` 每秒十次读一个文件，里面写着线路现在怎样，两个方向一样；`LINK_STATE` 是每条接入线路一开始的样子，例如 `LINK_STATE="loss=5"`：

| 字 | 作用 |
| --- | --- |
| `loss=N` | 丢 N% 的包。两台手机之间要过两条线路，所以直连的路上一共丢约 2 × N% |
| `jitter=N` | 每个包再晚 0 到 N 毫秒，先后不变 |
| `reorder=1` | 和 `jitter` 一起用：后面的包可以先到 |
| `rate=N` | 每秒 N 千比特；要排队等半秒以上的包丢掉，和塞满了的路由器一样 |
| `down=1` | 什么都过不去 |

coturn 的配置照装好的服务器（`server/deploy/coturn/turnserver.conf`）：TURN REST 凭据、`no-tcp-relay`、每个凭据最多 12 个分配、拒绝内网和特殊用途的地址；只有一处不同，实验室的“公网”198.51.100.0/24 是可以转发的地址。两台 coturn 的共享密钥每次随机生成，不落盘之外的地方。

## 运行

要 root（网络命名空间和 iptables）、iproute2、iptables、coturn 和 Python 3.12 以上（`os.setns`），以及 `/dev/net/tun`。

```sh
cd core/spikes/wp5/natlab
CARGO_TARGET_DIR=$(git rev-parse --show-toplevel)/core/target cargo build --release
sudo ./lab.sh cone-cone 20                               # 一种情形，20 次
sudo RESULTS=results/lab1 RUN_ID=lab1 ./lab.sh all 20    # 全部情形
python3 summarize.py results/lab1/*.jsonl                # 报告里的表
sudo LINK_STATE="loss=5" ./lab.sh cone-cone 30           # 每条接入线路丢 5% 的包
sudo DELAY_MS=10 LINK_STATE="rate=20000 jitter=5 reorder=1" FILE_KB=10240 ./lab.sh cone-cone 2    # 连上以后再传 10 MB
sudo ./lab.sh chats roam                                 # 一段私聊
sudo DELAY_MS=75 LINK_STATE="loss=1" ./lab.sh chats files    # 一段私聊，一开始就发一个 4 MB 的文件
```

两套一起跑会互相拆掉对方的网络。要同时跑几套，每套用自己的网络和挂载命名空间：

```sh
sudo unshare --mount --net bash -c 'mount --make-rprivate / && mount -t tmpfs tmpfs /run/netns && ip link set lo up && ./lab.sh cone-cone 20'
```

结果默认写进 `results/<情形>.jsonl`。报告用的数据：`results/lab1/`（往返 100 毫秒，十种情形各 20 次），`results/rtt200/` 和 `results/rtt300/`（`DELAY_MS=50` 和 `75`，四种情形各 10 次），`results/relay-wait-0/`（把 `usir-p2p` 里经中继的路等直连的 1 秒改成 0 编出的对照，用 `NATLAB_BIN` 指定那个程序），`results/joined-handshakes/`（几次握手一起做以前和以后，不丢包的、丢包的、传文件的），`results/chats/`（一段私聊：`before/` 是几次握手一起做以前，`after/` 是以后，`server-too/` 又加上了“通道上 2 秒没有回执，就也从服务器走一份”）。一次测量一行：

| 字段 | 含义 |
| --- | --- |
| `case` | 情形，带 `RUN_ID` 时前面加上它 |
| `trial` | 第几次 |
| `kind` | ICE 选中的路：`Direct` 或 `Relayed`；没连上时是 `null` |
| `their_kind` | 对方看到的是哪条路，应该和 `kind` 一样（2027 年以前的数据没有这一项和下面两个 `_ms`） |
| `answered_ms` | 从发出邀请到收到应答：牵线往返 |
| `gathered_ms` | 从发出邀请到本机的候选收集完：收集候选 |
| `connected_ms` | 从发出邀请到通道建好、握手完成：连通 |
| `echo`、`echo_ms` | 通道上发一帧，对方发回来；从发出到收到用了多久 |
| `file_ms` | 设了 `FILE_KB` 时：在传文件的那条数据通道上发这么多，到对方说收齐了用了多久 |
| `error` | 没连上时连接器给的错误码和说明 |

候选是边收集边发的（trickle），连通不等收集完，所以 `gathered_ms` 可以比 `connected_ms` 大，也可以是 `null`（连上的时候还没收集完，例如 `udpblocked` 等 STUN 超时）。

可以调的环境变量：

| 变量 | 默认 | 作用 |
| --- | --- | --- |
| `DELAY_MS` | 25 | 每条接入线路的单向延迟；0 表示不加延迟，直接用 veth |
| `LINK_STATE` | 无 | 接入线路一开始有多坏（见上面的表） |
| `FILE_KB` | 0 | 一条连接：连上以后再传这么多 |
| `FILES_KB` | `files` 是 4096，别的没有 | 一段私聊：甲一开始发的文件，各多少 KB，用空格隔开；`24x150` 是 24 个 150 KB 的 |
| `SECONDS_LONG` | 60 | 一段私聊写多久 |
| `SERVER_MS` | 200 | 一段私聊里，手机隔多久去服务器取一次；牵线消息也等它 |
| `NAT_FIREWALL` | 1 | 0 表示 NAT 不丢外面主动发来的包（见下面的第二条） |
| `TURN_USER_QUOTA` | 12 | coturn 每个凭据的分配上限 |
| `RESULTS` | `results` | 结果目录 |
| `RUN_ID` | 无 | 写进 `case` 的标记 |
| `KEEP_LOGS` | 无 | 设了就保留临时目录里的日志（两台手机、coturn） |
| `NATLAB_LOG` | 无 | `debug` 或 `trace`：webrtc-rs 的日志写进两台手机的日志 |
| `TURN_VERBOSE` | 无 | 设了就让 coturn 写详细日志 |

## 一段私聊

`natlab chats`（`src/chats.rs`）在一个进程里跑两套完整的私聊引擎（`usir-dm`），送达、建通道、回执都是 App 用的那些；每套的线程在自己手机的网络命名空间里，所以通道走实验室的网络。两台手机各在一个 `cone` NAT 后面，私聊都在屏幕上，各自每半秒写一条，一共 `SECONDS_LONG` 秒。服务器是 `usir-testkit` 的假服务器，在同一个进程里，不走实验室的网络；手机每 `SERVER_MS` 去取一次，所以经服务器最多 0.2 秒多一点；牵线消息也这样走。第 15 秒发生一件事，都发生在甲的手机上：

| 情形 | 发生什么 |
| --- | --- |
| `steady` | 什么也不发生 |
| `loss-N` | 从头到尾，两条接入线路各丢 N% 的包 |
| `slow` | 从头到尾，每秒 300 千比特，每个包再晚 0 到 100 毫秒 |
| `roam` | 从 Wi-Fi 换到手机流量（另一条线路，运营商的对称 NAT）：0.5 秒没有网络，系统告诉 App；再过半秒，服务器才连得上 |
| `address` | 路由器换了公网地址，没有人告诉 App，服务器一直连得上 |
| `tunnel-N` | 断网 N 秒，系统告诉 App |
| `dead-N` | 断网 N 秒，系统没有察觉 |
| `files` | 线路照 `DELAY_MS` 和 `LINK_STATE`，甲一开始就发 `FILES_KB` 里的文件 |

文件经服务器走的时候，同样多的字节先在甲或者乙和“公网”上的 198.51.100.20 之间走一遍真的 TCP（`src/files.rs`），所以也受坏线路的影响：手机发用 CUBIC，和真的手机一样；服务器发用 BBR，和装好的服务器一样。要内核里两样都有，`sysctl net.ipv4.tcp_available_congestion_control` 看得到。

结果在 `chats.jsonl`，一条消息一行：`from` 谁写的，`at_ms` 开始以后多久写的，`took_ms` 过了多久显示在对方手机上（没有到是 `null`），`paths` 是写的一方把它交给了哪些路（`direct`、`relayed`、`server`）。一个文件也是一行：`file_kb` 多大，`file_ms` 过了多久整个到了对方手机上，`came_from` 先到齐的是哪一路（`channel` 是通道，`server` 是服务器），`up_kb` 和 `down_kb` 是往服务器传了、从服务器取了多少，没有走完就停下的也算。发生的事和每台手机的小结也各一行。`summarize.py` 把它们列成表。

## 搭的时候碰到的三件事

1. 开发容器的内核没有 netem，`tc qdisc ... netem` 报“Specified qdisc kind is unknown”。所以有延迟的线路是两个 TAP 设备，中间由 `delaylink.py` 转发，每一帧晚 `DELAY_MS` 再交出去。
2. 只用 `MASQUERADE`、不加防火墙时，外面先到的连通性检查（对方的候选先发过来）在 NAT 上留下一条连接跟踪记录，NAT 回一个 ICMP 端口不可达，而且这条记录占着端口：本机随后发往同一个地址的包被映射到另一个端口，端口受限的锥形 NAT 就像对称 NAT 一样打不通。家用路由器的防火墙在连接跟踪确认之前就丢掉这类包，所以每台 NAT 都加了 `INPUT -m conntrack --ctstate NEW,INVALID -j DROP`。
3. coturn 不拒绝内网地址时，会按对方的内网候选（例如 10.0.2.2）建许可、往那里转发；实验室的“公网”没有默认路由，发送失败，coturn 随即结束这个分配（日志里是 `closed ... reason: general`），经中继的路全部断掉。装好的服务器拒绝内网地址，所以照它配置。公网上的服务器有默认路由，发往内网地址的包只会在路上被丢掉，不会走到这一步。

## 不代表什么

- 牵线中转站只是转发一行 JSON，没有 Matrix 的同步和联邦，所以 `answered_ms` 只是网络往返。真实的牵线往返由命令行客户端在开发环境里测，手机网络上的由 WP9 的测量 App 测。
- 丢包是一个一个独立地丢，真的网络常常一丢一串；NAT 只有这几种 Linux 的做法。真实手机网络的数据由测量 App 收回。
- 一段私聊里，除了文件的内容，服务器不受坏线路的影响，所以经服务器的时间是最好的情形。服务器也在坏线路后面的，WP0 用整个 App 另外量过。

# 自建服务器的一键安装

这个目录是 U社 服务器的正式部署：`install.sh` 在一台全新的 Linux 服务器上装好一台 U社 服务器，包括 Synapse 和 U社 的模块、PostgreSQL、入口代理、中继和中继的统计，装完自检，并打印第一批邀请码。同一个脚本再运行一次就是升级。本地开发环境在 `dev/`，归集成值守；Synapse 的配置基线 `dev/synapse/baseline.yaml` 由开发环境和正式部署共用。

这是第一版。官方服务器的部署、升级和备份的专用脚本在后面的阶段补上，见文末“还没有的部分”。

## 需要准备的

- 一台服务器：Debian 12、13 或 Ubuntu 22.04、24.04，x86_64。用到的镜像也有 arm64 版，但还没有在 arm64 上测过。按“自建服务器的资源占用”这项验证的初步数值（[报告 14](../../docs/verification/14-selfhost-resources.md)），1 核、2 GB 内存、20 GB 磁盘就够加入 5000 人的社群，文件另按自己设的额度留磁盘。在这台服务器上自己建几千人的社群也能跑，但大批成员加入时 CPU 一直满载，大频道里消息多时还要按每天的消息数加磁盘。正式的最低配置在第四阶段公布。要有固定的公网 IPv4 地址。
- 一个域名，作为服务器名，比如 `hs1.example.org`。它是这台服务器上所有账号 ID 的一部分，装好以后不能再改。
- DNS 记录：一条 A 记录，把这个域名指向服务器的公网 IPv4 地址。服务器有 IPv6 的话再加一条 AAAA 记录，没有就不要加，否则用 IPv6 的手机会连不上。
- 防火墙或云服务商的安全组放行这些端口：

  | 端口 | 用途 |
  | --- | --- |
  | TCP 80、443 | 申请证书、手机和其他服务器访问接口 |
  | UDP 和 TCP 3478 | 中继和地址探测 |
  | UDP 49152 到 49999 | 中继转发数据 |

  其余的端口只在 127.0.0.1 上，不用放行，但不能被别的程序占用：TCP 2080（入口代理的健康检查）、5432（PostgreSQL）、8008（Synapse）、6390（中继的统计）、5766（中继的命令行）。

- 在中国大陆的服务器上，先给 Docker 配好镜像加速，否则拉不到 Docker Hub 上的镜像。

## 安装

用 root 登录服务器，运行：

```sh
curl -fsSLO https://raw.githubusercontent.com/wmqfl861/usir/main/server/deploy/install.sh
sudo bash install.sh --domain hs1.example.org
```

脚本会依次：

1. 检查系统、内存、磁盘、时间同步、域名解析和端口。端口被别的程序占用时停下来。
2. 没有 Docker 时，从 Docker 官方的软件源安装 Docker 和 compose 插件。
3. 不在仓库里运行时，从 GitHub 下载 `--ref` 指定的版本，默认 `main`。
4. 生成密钥，写进 `/opt/usir/secrets/`。已经有的不再重新生成。
5. 构建本机的 Synapse 镜像：官方的 Synapse 镜像加上 `usir_synapse` 和网页后台。网页后台先在一个 Node 容器里按 `web/admin/Dockerfile` 构建，要从 npm 下载依赖，镜像里只放构建好的文件。开发登录的包 `usir_synapse_dev` 不会进镜像。
6. 写好配置，启动五个容器，等它们都正常运行。
7. 自检，见下面“自检”一节。
8. 第一次安装时发放第一批邀请码，默认 5 个，每个能用 1 次，30 天内有效，只打印这一次。

证书由入口代理自动向 Let's Encrypt 申请和续期。服务器第一次启动时，申请证书通常要不到一分钟。

### 选项

| 选项 | 说明 |
| --- | --- |
| `--domain NAME` | 服务器名，第一次安装时必须给 |
| `--tls acme\|internal` | `acme` 是默认，向 Let's Encrypt 申请证书。`internal` 用入口代理自签的证书，其他服务器和 App 都不认它，只用于测试 |
| `--public-ip ADDR` | 中继对外的 IPv4 地址，默认取域名的 A 记录 |
| `--home DIR` | 安装目录，默认 `/opt/usir`。以后运行时也要给同样的值 |
| `--invites N` | 第一次安装时发放的邀请码个数，默认 5 |
| `--smtp-host HOST` 等 | 发邮箱验证码用的邮件服务器：`--smtp-port`、`--smtp-security`（`starttls` 或 `tls`，不支持不加密的发信）、`--smtp-user`、`--smtp-password-file`、`--mail-from`。不给就不开放邮箱注册，只能用密钥身份注册。密码放在文件里，不要写在命令行上 |
| `--no-smtp` | 去掉以前设置的邮件服务器 |
| `--ref REF` | 不在仓库里运行时下载的版本：分支、标签或提交 |
| `--check` | 不安装，只自检 |

以后再运行时不用重复这些选项，脚本沿用上次的设置，只改这次给出的。

服务器在云服务商的 1:1 NAT 后面时（公网地址不在本机网卡上，很多云服务器都是这样），脚本会自动告诉中继它的公网地址。

服务器经一个会重新签发 TLS 的代理上网时（比如公司的代理），构建网页后台时 npm 不认代理的证书。这时用环境变量 `USIR_BUILD_CA` 指出代理的 CA 证书，构建就在宿主网络上进行，并带上这个 shell 的代理设置。证书只在构建时用，不进镜像：

```sh
sudo USIR_BUILD_CA=/root/proxy-ca.pem HTTPS_PROXY=http://proxy.example:3128 bash install.sh --domain hs1.example.org
```

## 装好之后

### 注册和邀请码

自建服务器默认不开放注册，新用户要凭部署者发的邀请码注册。邀请码和可调数值在网页后台（见下）和命令行 `usir-admin` 里都能管理：

```sh
usir-admin invite create --count 10 --max-uses 1 --days 30   # 发放
usir-admin invite list                                         # 查看
usir-admin invite revoke K7QM-2XRA-9WEH                         # 撤销
usir-admin config get                                          # 全部可调数值
usir-admin config set auth.invite_code_required=false          # 开放注册，立即生效
usir-admin --help
```

### 中继的流量

每个账号每天经中继的流量默认最多 2 GiB（可调数值 `relay.daily_mib`，单位 MiB），按 UTC 日计，手机和中继之间两个方向合计，低档账号按比例减少。达到上限后，这个账号当天拿不到中继的凭据，正在经中继的会话也被切断，到下一个 UTC 日之前都用不了中继。改了立即生效：

```sh
usir-admin config set relay.daily_mib=4096    # 每天 4 GiB；0 不让任何人用中继
usir-admin config set relay.max_file_mib=200  # 经中继的单个文件的上限
```

做法：中继（coturn）把每个会话转发的字节报告给同一台机器上的中继的统计（Valkey，容器 `turn-stats`），模块从那里按账号计数；超过上限时，模块经中继只在本机的命令行切断这个账号的会话。凭据过期挡不住已经在转发的会话，所以要切断。详见 [ADR 0011](../../docs/adr/0011-relay-traffic-cap.md)。

### 网页后台

网页后台在 `https://<服务器名>/admin/`。用 `usir-admin link --name <你的名字>` 签发一次性的登录链接，15 分钟内有效，在浏览器里打开它就登录了。名字记进治理日志。

### 自检

```sh
/opt/usir/bin/selfcheck
```

每次安装结束时也会自动运行。它在 Synapse 的容器里，经本机的入口代理和中继检查：

- 证书有效，客户端接口、联邦接口和服务器的签名公钥可以访问，联邦走 443 端口。
- 服务器信息接口可以访问，列出开放的注册方式、是否要邀请码、有没有中继。
- 网页后台可以打开。
- 开发登录的路径返回 404，镜像里没有开发登录的包。
- Synapse 自己的管理接口和只给入口代理问的接口（`/_usir/internal/`）不对外，Synapse 自己的注册接口关闭，没有密码登录。
- 中继：地址探测有应答；用模块签发的凭据能在 UDP 和 TCP 上分配到中继，转发地址是公网地址；拒绝转发到内网和本机的地址；可以转发到本服务器自己的公网地址。
- 中继的流量上限：不带密码对中继的统计什么都做不了，模块的用户只能订阅流量报告；用一个不属于任何账号的标签分配一次，模块能经中继的命令行切断它，之后刷新答 437，中继报告了这次的流量。
- 只在本机的服务：入口代理的健康检查、PostgreSQL、Synapse、中继的统计和命令行，在本机的其他地址上都连不上。数据库在 127.0.0.1 上也要密码，密码不对就登录不了。
- 不保留 IP：先经入口代理发一批请求，每个转发用的头里都写着编造的客户端地址（`203.0.113.7`、`2001:db8::7`，文档专用的地址段）；然后看数据库和各容器的日志：Synapse 记下的客户端地址（`user_ips`、`devices`、`ui_auth_sessions_ips`）只有本机的，Synapse 自己的邮箱和手机号表是空的，登录、中继和私聊的表里没有地址、明文邮箱和手机号，日志里没有本机以外的地址、邮箱和手机号，编造的地址哪里都没有。找到的只报数目和位置，不打印内容。

自检只连本机的地址，不能代替从外网的检查。装好后用手机连一次，或者在另一台机器上访问 `https://<服务器名>/_matrix/client/versions`，可以确认防火墙和 DNS 都对。

### 目录

| 位置 | 内容 |
| --- | --- |
| `/opt/usir/.env` | 安装的设置，下次运行时沿用。没有密钥 |
| `/opt/usir/compose.yaml` | 五个容器的编排（`db`、`synapse`、`ingress`、`turn`、`turn-stats`），在 `/opt/usir` 里可以直接用 `docker compose ps`、`logs`、`restart` |
| `/opt/usir/config/` | 配置：配置基线、正式部署的共用配置、这台服务器自己的 `server.yaml`、日志、入口代理和数据库登录规则（`pg_hba.conf`）的配置。每次运行都会重写，要改请改安装选项 |
| `/opt/usir/secrets/` | 密钥：数据库口令、模块的身份密钥、后台链接密钥和举报内容的密钥、中继的共享密钥、中继的统计和命令行的密码、Synapse 的两个密钥，还有带密钥的中继和统计的配置（`turnserver.conf`、`turn-stats.conf`）。每个文件只有用它的容器读得到 |
| `/opt/usir/data/` | 数据：数据库、Synapse 的文件和签名密钥、证书 |
| `/opt/usir/bin/` | `usir-admin`、`selfcheck`。`/usr/local/bin/usir-admin` 指向这里 |

### 升级

用新版本的 `install.sh` 再运行一次，不用带选项。脚本重新构建镜像、重写配置、重启容器，数据和密钥不变。要装指定的版本，加 `--ref <标签或提交>`。

### 备份

`/opt/usir/secrets/` 和 `/opt/usir/data/` 要一起备份。其中 `secrets/synapse/identity_key` 最重要：邮箱和手机号只以用它算出的散列保存，丢了它，用邮箱和手机号注册的账号就再也登录不了。`secrets/synapse/evidence_key` 加密保存核对过的举报内容（WP10 的治理部分，模块配置 `governance.evidence_key_path`），丢了它，以前的举报内容就打不开：脚本发现它不见了会停下，确实找不回来时从 `.env` 删掉 `USIR_EVIDENCE_KEY` 一行再运行，生成一个新的。这个密钥是后来加的，之前装的服务器升级时自动生成。中继的统计和命令行的三个密码（`secrets/turn_stats_coturn_password`、`secrets/synapse/turn_stats_password`、`secrets/synapse/turn_cli_password`）丢了没关系，下次运行时重新生成。数据库最好在停机时备份，或者用 `docker compose exec db pg_dump -U synapse synapse` 导出。专用的备份脚本在第三阶段提供。

### 卸载

```sh
cd /opt/usir && docker compose down
```

再删除 `/opt/usir` 和 `/usr/local/bin/usir-admin`。删除前先备份，删除后账号和社群都无法恢复。

## 不保留 IP

默认配置按技术方案“不保留 IP”一节的做法：

- 入口代理不记访问日志。它的日志只保留证书管理的错误，否则一次失败的请求会连同客户端地址一起记下。
- Synapse 的警告里可能有别的服务器的地址（例如联邦连不上时）。日志设置里的过滤器（`usir_synapse.common.logs`）把本机以外的地址都换成 `<address>` 再写出。
- 入口代理只在 `/_usir/client/v1/auth/` 和 `/_usir/public/` 两组路径上，把客户端地址放在 `X-Usir-Client-Address` 里交给模块，模块只在内存里用它限速。其他请求不带客户端地址，Synapse 记下的地址只有本机的 127.0.0.1。
- 联邦只走 443 端口，不开 8448。`/.well-known/matrix/server` 由入口代理自己回答 `{"m.server": "<服务器名>:443"}`，不转给 Synapse：Synapse 重启的那几秒里转过去会答 502，而对方刚启动的 Synapse 会把这次失败记 1 小时，其间改连 8448，就一小时连不上这台服务器。
- 中继不写日志，凭据里的用户名每天更换，不是账号 ID。
- 中继的统计只在内存里，不存盘，只在 127.0.0.1 上。它的访问控制只让中继发布流量报告（凭据的用户名和字节数），中继带着手机地址的状态键和状态消息写不进去；模块只能订阅流量报告。模块切断会话时读到的会话列表里有手机的地址，只取会话编号和用户名，不记、不存。
- Synapse 的日志从 WARNING 起记，访问记录不记。容器的输出由 Docker 保留在几个轮换的文件里。

服务器的所有者仍然可以在自己的机器上看到连接者的 IP。自检会检查数据库和各容器的日志里有没有本机以外的地址（见上面“自检”）。

## 和开发环境的区别

| | 开发环境（`dev/`） | 正式部署（这里） |
| --- | --- | --- |
| 开发登录 | 有 | 没有，镜像里不带 |
| 证书 | 入口代理的本地 CA | Let's Encrypt |
| 网络 | Docker 的私有网络，端口只开在 127.0.0.1 | 宿主网络：入口代理直接看到 IPv4 和 IPv6 客户端的真实地址；Synapse、PostgreSQL、中继的统计和命令行只听 127.0.0.1，本机的任何程序都连得到，所以 PostgreSQL、统计和命令行都要密码 |
| 密钥 | `.local/` 下，开发用 | 只放在文件里，配置文件里没有密钥 |
| 注册 | 开放 | 要邀请码 |
| 日志 | INFO | WARNING 起，访问记录不记 |
| 限速 | 宽松或配置基线 | 配置基线 |
| 中继的流量上限 | 不限（没有中继的统计） | 每个账号每天 2 GiB |

## 还没有的部分

- 推送网关。自建服务器的推送发到项目方运营的网关，不用自己装。官方服务器和公网测试环境的推送网关等 Firebase 项目和苹果开发者账号到位后加上。
- 中继同时监听 443 端口。TCP 443 已经被入口代理占用，要和中继共用就得在前面加一层按协议分流的转发。第一版只用 3478，做法由“中继”和“从中国大陆连接”两项验证的结果决定。经 TLS 的中继同样等这两项验证。
- 升级和备份的专用脚本（第三阶段）。现在升级就是再运行一次 `install.sh`。

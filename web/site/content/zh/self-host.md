# 自建 U社 服务器

任何人都可以在自己的服务器上运行 U社。账号建在哪台服务器上，就由那台服务器保存这个账号；社群建在群主账号所在的服务器上。自建服务器由部署它的人管理：注册、邀请码、保留期、存储额度，以及举报和封号。

一键安装的脚本在一台全新的 Linux 服务器上装好 U社 服务器：Synapse 和 U社 的模块、PostgreSQL、入口代理、中继和中继的流量统计，装完自检。这是第一版，还缺的部分见[还没有的部分](#not-yet)。

## 需要准备的 {#requirements}

- 一台服务器：Debian 12、13 或 Ubuntu 22.04、24.04，x86_64，有固定的公网 IPv4 地址。按初步的测量，1 核、2 GB 内存、20 GB 磁盘就够加入 5000 人的社群，文件另按自己设的额度留磁盘。正式的最低配置以后公布。
- 一个域名，作为服务器名，比如 `chat.example.org`。它是这台服务器上所有账号 ID 的一部分，装好以后不能再改。
- DNS：一条 A 记录，把这个域名指向服务器的公网 IPv4 地址。服务器有 IPv6 时再加一条 AAAA 记录；没有就不要加，否则用 IPv6 的手机会连不上。
- 防火墙或云服务商的安全组放行这些端口：

  | 端口 | 用途 |
  | --- | --- |
  | TCP 80、443 | 申请证书，手机和其他服务器访问接口 |
  | UDP 和 TCP 3478 | 中继和地址探测 |
  | UDP 49152 到 49999 | 中继转发数据 |

  其余的端口只在本机（127.0.0.1）上，不用放行，但不能被别的程序占用：TCP 2080（入口代理的健康检查）、5432（PostgreSQL）、8008（Synapse）、6390（中继的流量统计）和 5766（中继的命令行）。

- 服务器在中国大陆时，先给 Docker 配好镜像加速，否则拉不到 Docker Hub 上的镜像。

## 安装 {#install}

用 root 登录服务器，运行：

```sh
curl -fsSLO https://raw.githubusercontent.com/wmqfl861/usir/main/server/deploy/install.sh
sudo bash install.sh --domain chat.example.org
```

脚本会检查系统、内存、磁盘、时间同步、域名解析和端口；没有 Docker 时从 Docker 官方的软件源安装；生成密钥；构建本机的镜像；写好配置，启动服务，最后自检。证书由入口代理自动向 Let's Encrypt 申请和续期，第一次通常不到一分钟。

第一次安装时会发放 5 个邀请码，每个能用 1 次，30 天内有效。邀请码只打印这一次，请记下来。

### 选项 {#options}

| 选项 | 说明 |
| --- | --- |
| `--domain NAME` | 服务器名，第一次安装时必须给 |
| `--tls acme\|internal` | `acme` 是默认，向 Let's Encrypt 申请证书；`internal` 用自签的证书，App 和其他服务器都不认它，只用于测试 |
| `--public-ip ADDR` | 中继对外的 IPv4 地址，默认取域名的 A 记录 |
| `--home DIR` | 安装目录，默认 `/opt/usir`；以后运行时也要给同样的值 |
| `--invites N` | 第一次安装时发放几个邀请码，默认 5 |
| `--smtp-host HOST` | 发邮箱验证码的邮件服务器，另有 `--smtp-port`、`--smtp-security`（`starttls` 或 `tls`）、`--smtp-user`、`--smtp-password-file` 和 `--mail-from`。不设就不开放邮箱注册，只能用密钥身份注册。密码放在文件里，不要写在命令行上 |
| `--no-smtp` | 去掉以前设置的邮件服务器 |
| `--ref REF` | 安装哪个版本：分支、标签或提交，默认 `main` |
| `--check` | 不安装，只自检 |

以后再运行时不用重复这些选项，脚本沿用上次的设置，只改这次给出的。

## 装好以后 {#after}

### 网页后台 {#console}

网页后台在 `https://<服务器名>/admin/`。在服务器上运行 `usir-admin link --name <你的名字>`，签发一个 15 分钟内有效的一次性登录链接，在浏览器里打开就登录了。名字记进治理日志。

在后台可以处理举报，暂停和停用账号，关闭社群，隔离文件，屏蔽别的服务器，发布公告，发放邀请码，设置保留期、存储额度和其他可调数值。后台现在只有中文。

### 注册和邀请码 {#invites}

自建服务器默认不开放注册，新用户凭邀请码注册。邀请码在后台的“邀请码”页发放和撤销，也可以用命令行：

```sh
usir-admin invite create --count 10 --max-uses 1 --days 30
usir-admin invite list
usir-admin invite revoke K7QM-2XRA-9WEH
usir-admin config set auth.invite_code_required=false
```

最后一行开放注册，不再要邀请码，立即生效。`usir-admin --help` 列出全部命令。

### 中继的流量 {#relay}

手机之间直连不成，或者有一方开了“隐藏 IP”时，两台手机之间的数据经服务器上的中继转发。每个账号每天经中继的流量默认最多 2 GiB，按 UTC 的日子算，手机和中继之间两个方向合计；密钥身份的新账号在注册后的头 7 天里按低档算，默认是五分之一。达到上限以后，这个账号到下一个 UTC 日之前都用不了中继，正在经中继的会话也会断开。经中继传送的单个文件默认最多 200 MiB。两项都是可调数值，在后台的“可调数值”页或者用命令行改，立即生效：

```sh
usir-admin config set relay.daily_mib=4096
usir-admin config set relay.max_file_mib=500
```

单位都是 MiB。`relay.daily_mib` 设成 0 就不让任何人用中继。

### 自检 {#selfcheck}

```sh
/opt/usir/bin/selfcheck
```

每次安装结束时也会自动运行。它检查证书、客户端和联邦的接口、网页后台、中继和中继的流量上限，确认只给本机用的几个服务从别的地址连不上，并确认数据库和日志里没有留下连接者的 IP 地址。自检只连本机，所以装好以后请用手机连一次，或者在另一台机器上打开 `https://<服务器名>/_matrix/client/versions`，确认防火墙和 DNS 都对。

## 升级 {#upgrade}

用新版本的安装脚本再运行一次，不用带选项。脚本重新构建镜像、重写配置、重启服务，数据和密钥不变。要装指定的版本，加 `--ref <标签或提交>`。

## 备份 {#backup}

`/opt/usir/secrets/` 和 `/opt/usir/data/` 要一起备份。其中 `secrets/synapse/identity_key` 最重要：邮箱和手机号只以用它算出的散列保存，丢了它，用邮箱和手机号注册的账号就再也登录不了。数据库最好在停机时备份，或者在 `/opt/usir` 里用 `docker compose exec db pg_dump -U synapse synapse` 导出。

## 卸载 {#uninstall}

```sh
cd /opt/usir && docker compose down
```

再删除 `/opt/usir` 和 `/usr/local/bin/usir-admin`。删除前先备份：删除以后，这台服务器上的账号和社群都无法恢复。

## 不保留 IP {#ip}

服务器软件默认不把连接者的 IP 地址写进长期保存的记录：入口代理不记访问日志，Synapse 只记下本机的地址，中继不写日志，防滥用的限速只在内存里短时间使用 IP。中继的流量统计只放在内存里、只在本机，只收凭据的用户名和字节数；切断超量的会话时，模块读到的会话列表里有手机的地址，只取会话编号和用户名，不记也不存。服务器的所有者仍然可以在自己的机器上看到连接者的 IP。

## 还没有的部分 {#not-yet}

- 消息提醒：自建服务器的推送发到项目方运营的推送网关，不用自己装；这个网关还在准备。
- 中继只用 3478 端口，还不能经 443 端口和 TLS 连接。
- 升级和备份的专用脚本以后提供，现在升级就是再运行一次安装脚本。

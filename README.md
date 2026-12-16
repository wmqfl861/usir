# U社

U社是一个基于 Matrix 的社群管理系统：手机 App（iOS 和 Android）加上运行自研模块的 Synapse 服务器。社群、私聊、密钥身份和直连私聊都在首版里。

本仓库包含全部代码：Rust 核心库、Flutter App、Synapse 模块、目录服务、管理后台和官网，以及它们之间的接口约定。开发按工作包分工进行，规范见 [CONTRIBUTING.md](CONTRIBUTING.md)，每个文件归哪个工作包见 [OWNERS.yaml](OWNERS.yaml)。

许可证是 [AGPL-3.0](LICENSE)。贡献协议见 [CLA.md](CLA.md)，正式文本确定之前暂不接受外部贡献。

## 目录

| 目录 | 内容 |
| --- | --- |
| `contracts/` | 工作包之间的接口约定：事件的 JSON Schema、HTTP 接口的 OpenAPI、直连协议的 Protobuf、数据格式、错误码、测试向量，以及全局常量 `constants.yaml` |
| `core/` | Rust 核心库（工作区），协议、加密和存储都在这里 |
| `app/` | Flutter App |
| `server/synapse-modules/` | Synapse 模块：`usir_synapse` 和只用于开发的 `usir_synapse_dev` |
| `server/directory/` | 目录服务 |
| `server/deploy/` | 部署：`dev` 是本地开发环境，另有 test、selfhost、official 三套 |
| `web/` | 治理后台和自建服务器的管理界面（`admin/`），官网（`site/`） |
| `tests/e2e/` | 端到端测试，每个工作包一个子目录，`g2/` 是贯通测试 |
| `tools/` | 脚本：CI 的检查、代码生成、本地开发环境 |
| `docs/` | 架构决定、协议文档、技术验证报告、威胁模型、需求追踪表和各工作包的进度页 |

## 快速开始

需要 Docker（带 Compose 插件）和 Python 3.13。

```sh
tools/dev/env.sh up      # 拉起本地开发环境：两台互相联邦的 Synapse，各带 PostgreSQL、入口代理和 coturn，外加邮件、短信、第三方登录和推送的替身
tools/dev/env.sh smoke   # 冒烟测试：登录、配置基线、私聊房间、推送、联邦、入口代理、coturn 和各个替身
tools/dev/env.sh down    # 停止，保留数据；reset 会连数据一起删掉
```

两台服务器是 `hs1.usir.test` 和 `hs2.usir.test`，客户端 API 直连在 `http://127.0.0.1:8008` 和 `http://127.0.0.1:8009`，经入口代理是 `https://127.0.0.1:8443` 和 `8444`。全部端口和替身的用法见 [server/deploy/dev/README.md](server/deploy/dev/README.md)。开发登录接口直接签发 Matrix 的登录令牌，不做任何验证：

```sh
curl -s -X POST http://127.0.0.1:8008/_usir/client/v1/auth/dev/login \
  -H 'Content-Type: application/json' -d '{"localpart": "alice"}'
# {"v": 1, "login_token": "...", "user_id": "@alice:hs1.usir.test", "new_account": true, ...}
# 再用标准的 Matrix 接口登录：POST /_matrix/client/v3/login
#   {"type": "m.login.token", "token": "<login_token>"}
```

不给 `localpart` 时，每次新建一个形如常规账号的随机账号（`@u` 加 16 个 base32 字符）。这个接口在 `usir_synapse_dev` 包里，只进开发环境：服务器名不在 `usir.test` 之下时，Synapse 会拒绝加载它并停止启动。

本地检查：

```sh
pip install -r tools/requirements.txt
pip install -r server/synapse-modules/requirements-dev.txt   # 改服务器模块时需要，包含 Synapse 1.167.0

tools/check.sh                   # 按改动挑出 CI 会跑的流水线，在本机跑它们的检查
tools/check.sh server tools      # 只跑这几条；--all 跑全部
tools/gen.sh                     # 重新生成全部生成的代码；--check 只检查是否过期
python3 tools/ci/owners.py who <路径>            # 某个文件归哪个工作包
```

`tools/check.sh` 总是先查 `OWNERS.yaml`、改动文件的 SPDX 标识和需求追踪表。没装的工具对应的检查会跳过并在最后列出；要下载工具或耗时几分钟的检查（Redocly、TypeScript 和 Dart 的编译、开发环境的冒烟测试）只在 CI 里跑。

## 开发容器的实测结论

开发线程在云端的 Linux 容器里工作。下面是 2026-12-16 在开发容器里实测的结果，复现命令是 `tools/dev/probe.sh`（以 root 运行）。CI 在 GitHub 的 Linux 运行器上跑，那里 Docker 默认已经启动，也没有下面这些网络限制。

| 事情 | 结论 | 做法 |
| --- | --- | --- |
| Docker 守护进程 | 能运行。容器里装了 Docker 29.9 和 Compose 插件，默认没有启动；root 可以直接启动，存储驱动是 overlayfs | `tools/dev/env.sh up` 发现没有启动时会自动启动，日志在 `/tmp/usir-dockerd.log`。所以不需要以进程方式运行 Synapse 和 PostgreSQL |
| 拉取镜像 | Docker Hub 能拉，守护进程从启动它的终端继承代理设置。会遇到 Docker Hub 对匿名拉取的限流（返回 429），因为开发容器和别人共用出口地址 | 镜像统一从 Docker Hub 拉。`env.sh up` 只在本地缺镜像时才拉，失败时按 15、30、60 秒重试；仍然失败就过一会儿再试。尽量复用已有的镜像，不要随手拉新镜像 |
| 容器里的进程上网 | 普通的桥接网络里完全不通，连不上开发容器的代理 | 构建镜像和需要上网的容器用 `--network host`，设 `HTTPS_PROXY=http://127.0.0.1:37681`，并挂载或装入代理的证书 `/root/.ccr/ca-bundle.crt`。即使这样也只能访问代理放行的地址：PyPI 可以，Debian 的软件源被拦截，所以容器里不能用 apt 装系统软件包 |
| 容器之间的网络 | 自定义网络上，容器之间可以按网络别名互访，端口可以发布到宿主的 127.0.0.1 | 开发环境用 compose 网络，服务器的别名就是它的服务器名，例如 `hs1.usir.test` |
| 用容器网络模拟 NAT | 能。一个带 `NET_ADMIN` 的路由容器连接两个网络，开启转发并做 `MASQUERADE`。实测默认的 `MASQUERADE` 是端点无关的映射加按地址和端口过滤（端口受限锥形），加 `--random-fully` 是对称型 NAT。完全锥形和地址受限锥形需要额外的转发规则，没有实测 | 网络必须用 `-o com.docker.network.bridge.gateway_mode_ipv4=nat-unprotected` 创建。否则 Docker 28 以后加在 raw 表里的规则会丢弃在两个桥接网络之间转发的包。做法和脚本见 `tools/dev/probe.sh` |
| 宿主上装系统软件包 | 能，Ubuntu 的软件源放行，`apt-get install` 实测可用 | 需要时可以在宿主上装。容器里仍然不能装 |
| 访问公网 | 只支持 443 端口上的 HTTPS，经代理。WebSocket、gRPC、其他端口和裸 TCP 不通 | 开发容器里的测试只连本机的服务。连公网测试环境的测量放在 CI 和真机上 |
| 自带的工具 | Rust 1.97、Python 3.13、Node 22、Go 1.24、uv。有 PostgreSQL 16 的客户端，没有服务端。没有 Flutter 和 Dart | Flutter 和 Dart 的 SDK 要自己下载，`storage.googleapis.com` 可以访问。注意用 Python 解压 zip 不保留可执行权限，解压后要对 `bin/` 下的文件 `chmod +x` |
| 机器资源 | 4 核、15 GB 内存 | |
| 编译手机安装包、运行模拟器 | 不能。Android SDK 的下载地址被网络策略拦截，容器没有硬件虚拟化，iOS 需要 macOS | 在 CI 里做，用 `gh api` 读取 CI 的结果 |
| GitHub 的操作 | 只能用 `gh api` 调 REST 接口，只限本仓库。建分支、推送（包括工作流文件）、开 PR、建标签和 issue、合并都可以；修改分支保护的接口被代理拒绝 | 分支保护由项目方在 GitHub 的设置里开启 |

## 文档

- 架构决定记录：[docs/adr/](docs/adr/)
- 自研协议的公开文档：[docs/protocol/](docs/protocol/)
- 技术验证报告：[docs/verification/](docs/verification/)
- 威胁模型：[docs/threat-models/](docs/threat-models/)
- 需求追踪表：[docs/trace/](docs/trace/)
- 各工作包的进度页：[docs/status/](docs/status/)

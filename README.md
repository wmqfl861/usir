# U社

U社是一个基于 Matrix 的社群管理系统：手机 App（iOS 和 Android）加上运行自研模块的 Synapse 服务器。社群、私聊、密钥身份和直连私聊都在首版里。

本仓库包含全部代码：Rust 核心库、Flutter App、Synapse 模块、目录服务、管理后台和官网，以及它们之间的接口约定。开发按工作包分工进行，规范见 [CONTRIBUTING.md](CONTRIBUTING.md)，每个文件归哪个工作包见 [OWNERS.yaml](OWNERS.yaml)。

许可证是 [AGPL-3.0](LICENSE)。贡献协议见 [CLA.md](CLA.md)，正式文本确定之前暂不接受外部贡献。发现了安全漏洞，照 [SECURITY.md](SECURITY.md) 私下告诉我们，不要写进 issue（how to report a vulnerability in private）。

## 目录

| 目录 | 内容 |
| --- | --- |
| `contracts/` | 工作包之间的接口约定：事件的 JSON Schema、HTTP 接口的 OpenAPI、直连协议的 Protobuf、数据格式、错误码、测试向量，以及全局常量 `constants.yaml` |
| `core/` | Rust 核心库（工作区），协议、加密和存储都在这里 |
| `app/` | Flutter App |
| `server/synapse-modules/` | Synapse 模块：`usir_synapse` 和只用于开发的 `usir_synapse_dev` |
| `server/directory/` | 目录服务 |
| `server/deploy/` | 部署：`install.sh` 用一条命令装好一台服务器，官方服务器和自建的用同一个，只是选项不同；`dev/` 是本地开发环境 |
| `web/` | 治理后台和自建服务器的管理界面（`admin/`），官网（`site/`） |
| `tests/e2e/` | 端到端测试，每个工作包一个子目录 |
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
pip install -r server/synapse-modules/requirements-dev.txt   # 改服务器模块时需要，包含 Synapse 1.167.1

tools/check.sh                   # 按改动挑出 CI 会跑的流水线，在本机跑它们的检查
tools/check.sh server tools      # 只跑这几条；--all 跑全部
tools/gen.sh                     # 重新生成全部生成的代码；--check 只检查是否过期
python3 tools/ci/owners.py who <路径>            # 某个文件归哪个工作包
```

`tools/check.sh` 总是先查 `OWNERS.yaml`、改动文件的 SPDX 标识和需求追踪表。没装的工具对应的检查会跳过并在最后列出；要下载工具或耗时几分钟的检查（Redocly、TypeScript 和 Dart 的编译、开发环境的冒烟测试）只在 CI 里跑。

## 核心库（Rust）

`core/` 是一个 Rust 工作区，crate 的职责和归属写在各自 `lib.rs` 的文档注释里，接口在 `usir-types`，假实现和一致性测试在 `usir-testkit`。

要装的工具：

- Rust：装好 [rustup](https://rustup.rs) 即可。`core/rust-toolchain.toml` 固定了 1.100.1、rustfmt、clippy 和手机的编译目标，第一次在 `core/` 里运行 `cargo` 时 rustup 会自动下载并校验。
- 系统软件包：C 编译器、`make`、`perl`、`pkg-config` 和 `libssl-dev`。SQLCipher 在 Linux 上链接系统的 libcrypto，aws-lc 和 SQLCipher 用 C 编译器编译，Android 上从源码编译 OpenSSL 要用 perl 和 make。Ubuntu 上是 `sudo apt-get install build-essential perl pkg-config libssl-dev`。
- cargo-deny 0.22.3，检查依赖的许可证和安全公告：`cargo install cargo-deny --version 0.22.3 --locked`。

本地检查，与 CI 的 core 流水线相同：

```sh
cd core
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo deny check                   # 安全公告下载不了时，只跑 cargo deny check bans licenses sources
python3 ../tools/ci/core_deps.py   # 只有 usir-matrix 用 Matrix SDK、只有一份 SQLite、没有 ring 等规则
python3 ../app/licenses/notices.py --check   # App 的许可页上核心库的那一份和依赖一致
```

连开发服务器的测试单独编译，平常的 `cargo test` 不需要开发环境。它们跑 Matrix 一致性测试的真实一侧，并检查服务器上存的只有密文；每个测试都用新建的随机账号，因为开发环境的数据会留存：

```sh
tools/dev/env.sh up
cd core
cargo test --workspace --features usir-matrix/devserver --test devserver
```

全部跑一遍时，用 `../tools/ci/cargo_test.py 2` 代替 `cargo test`，两个包的测试同时跑，快四分之一以上；CI 也这样跑。

`USIR_DEV_HOMESERVER` 可以把测试指向另一台开发服务器，默认是 `http://127.0.0.1:8008`。

第一次编译要下载并编译约 500 个 crate。开发容器（4 核）里实测，从零开始的 `cargo test --workspace --no-run` 要 8 分多钟，`core/target` 占 5.7 GB：测试用的第三方库经过优化（`core/Cargo.toml` 里的 `[profile.test.package."*"]`），编得慢，跑得快，每个版本只编一次。clippy 和 `cargo build` 另外再编一遍，总共留出 10 GB 磁盘比较稳妥。

交叉编译到 Android 要有 Android NDK，`tools/ci/android-env.sh` 按 NDK 的位置设好编译器和链接器：

```sh
set -a; eval "$(tools/ci/android-env.sh aarch64-linux-android)"; set +a
cargo build --manifest-path core/Cargo.toml -p usir-ffi --target aarch64-linux-android
```

iOS 只能在 macOS 上编译，CI 里由 mobile-build 流水线的 ios 任务在打包 App 时一起编，可以在 GitHub 上手动触发。验证原型不在工作区里，写法见 [core/spikes/README.md](core/spikes/README.md)。

## App（Flutter）

`app/` 是 Flutter App，目录和常用命令见 [app/README.md](app/README.md)，测试的写法见 `CONTRIBUTING.md` 的“App 的界面测试”。想从源码编一个装到自己的手机上，从一台什么都没装的电脑开始的步骤见 [docs/building.md](docs/building.md)。

要装的工具：

- Flutter 3.50.3（Dart 3.14.3），版本写在 `app/.flutter-version`。`tools/ci/install-flutter.sh` 从 Google 的发布桶下载并核对写死的 SHA-256，装进 `$FLUTTER_HOME`（默认 `~/flutter`；那里已经有别的版本时不动它，停下来说明），支持 Linux x86_64 和 Apple 芯片的 macOS。装好后把 `$FLUTTER_HOME/bin` 加进 `PATH`。开发容器里实测可用，SDK 连同第一次运行时下载的引擎文件约 2.3 GB，`flutter pub get` 之后 `~/.pub-cache` 约 0.8 GB。
- 上一节的 Rust 和系统软件包：对着本机版核心库的测试要先 `cargo build -p usir-ffi`，打包时 cargokit 从源码编译核心库。
- 改 C1 接口时才需要：flutter_rust_bridge 的代码生成器和它调用的 cargo-expand，版本固定，`cargo install flutter_rust_bridge_codegen --version 2.13.0 --locked` 和 `cargo install cargo-expand --version 1.0.130 --locked`。
- 截图测试的字体已经提交在 `app/test/fonts/`，平常不用做；要加字时的做法见那里的 README。

本地检查，与 CI 的 app 和 bindings 流水线相同：App 自己的，和它同核心库合在一起的：

```sh
export PATH="${FLUTTER_HOME:-$HOME/flutter}/bin:$PATH"
tools/check.sh app bindings   # 格式、静态检查、绑定和文案是否过期、对着两种核心的测试、截图比对
```

Android 的打包要 Android SDK 和 NDK 27.3.13750724，iOS 要 macOS 和 Xcode，模拟器要硬件虚拟化，开发容器里都做不了。它们在 CI 的 mobile-build 流水线里跑：两个平台的模拟器上的核心库自检、冒烟测试和手机功能的测试，以及 Android 和 iOS 的安装包。改了 `core/`、`app/` 或这条流水线的 PR 合并到主干后它自动跑测试，两个平台都是二十多分钟；安装包慢得多，每晚编一次。也可以在自己的分支上手动触发，默认连安装包一起编，平台和要不要安装包都可以选；改了打包的，合并前先这样编一次。做法和理由见架构决定记录 [0006](docs/adr/0006-three-target-build.md)。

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
| 自带的工具 | Rust 1.97、Python 3.13、Node 22、Go 1.24、uv。有 PostgreSQL 16 的客户端，没有服务端。没有 Flutter 和 Dart | `storage.googleapis.com` 可以访问，用 `tools/ci/install-flutter.sh` 下载并核对，见“App（Flutter）”一节 |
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
- 正式上线的步骤：[docs/launch.md](docs/launch.md)

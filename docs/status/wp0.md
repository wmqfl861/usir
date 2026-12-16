# WP0 公共基础

- 阶段：骨架完成；0A 和 0B 第一步并行进行
- 更新时间：2026-12-16

WP0 分三段：骨架（本线程）、0A 接口约定和服务器底座（本线程接着做，之后担任集成值守）、0B 客户端底座（另一条线程，分两步）。0A 和 0B 都属于 WP0，PR 标题的范围都写 `wp0`。

## 做到哪一步

骨架已完成：

- 开发容器实测：Docker 能运行，能从 Docker Hub 拉镜像（会遇到限流），容器网络能模拟锥形和对称型 NAT。结论和做法写在 [README.md](../../README.md)，复现命令是 `tools/dev/probe.sh`。
- 仓库的基础文件：README、AGPL-3.0 的 LICENSE、CONTRIBUTING、CLA 占位、OWNERS.yaml、PR 模板，`wp0` 到 `wp10`、`contracts`、`cross-wp`、`security-review` 标签。
- CI 外壳：`ci.yml` 的 plan、policy、各流水线和唯一的必过检查 `summary`；PR 标题和文件归属的检查、SPDX 检查；contracts、server、tools 三条流水线有内容，core、app、web、mobile-build 是空壳，e2e-nightly 先跑冒烟测试。`main` 的分支保护要由项目方在 GitHub 的设置里开启，见“正在等什么”。
- 常量文件 `contracts/constants.yaml`，生成到 Rust、Python、Dart 和 TypeScript，CI 检查一致并编译四种生成结果。
- 最小的开发服务器：`tools/dev/env.sh up` 拉起一台 Synapse 1.167.0（`hs1.usir.test`）加 PostgreSQL 18 和开发登录模块 `usir_synapse_dev`，`tools/dev/env.sh smoke` 走通开发登录、令牌登录、加密房间的邀请和加入、房间消息和设备间消息。
- 进度页模板和 `docs/` 各目录的说明，架构决定记录 0001。

## 下一步

0A（本线程）：

1. C3 到 C7 的初版：事件的 JSON Schema，三组 `/_usir` 接口和目录接口的 OpenAPI，直连协议的 Protobuf，数据格式的说明，按领域分文件的错误码表。按定义方拆分文件并登记进 `OWNERS.yaml`。开发登录的两个错误码 `USIR_DEV_BAD_REQUEST`、`USIR_DEV_INVALID_LOCALPART` 也登记进去。写完在线程里报告，由协调者开启审核线程评审。
2. 第一批测试向量：账号 ID 的推导、签名的通用做法、第三方登录的随机数。
3. `usir_synapse` 的骨架和公共部分 `common`，九个子包的空壳和各自的升级脚本目录。
4. 本地开发环境扩成两台互相联邦的 Synapse，各带 PostgreSQL、coturn 和入口代理，外加邮件、短信、第三方登录和推送的替身。Synapse 配置按技术方案的配置基线写初版。
5. 接口约定和服务器两条流水线：约定文件的格式校验、生成代码的一致性检查、改动约定时给使用方建 issue。
6. 需求追踪表的初版。

0B（另一条线程）第一步：Rust 工作区和各模块的骨架，C2 的接口和四个基础假实现，最小的 Matrix 封装，核心库的流水线。第二步：C1 的入口对象、Dart 绑定和 Mock 机制，Flutter 空壳 App，三端编译，App 和安装包的流水线。

## 给 0B 的交接说明

- 开发服务器：`tools/dev/env.sh up`，地址 `http://127.0.0.1:8008`。登录先 `POST /_usir/client/v1/auth/dev/login`（body 可以是 `{"localpart": "alice"}`，也可以为空），拿到 `login_token` 后用 matrix-sdk 的令牌登录（`m.login.token`）。服务器名是 `hs1.usir.test`，客户端直接用上面的地址，不需要服务器发现。冒烟测试 `tools/dev/smoke.py` 演示了完整的流程。
- 开发环境的限速已经放得很宽，测试可以连续登录和发消息。
- 生成的 Rust 常量在 `core/usir-types/src/constants.rs`，建 `usir-types` 时在 `lib.rs` 里声明 `pub mod constants;`。生成的 Dart 常量在 `app/lib/generated/usir_constants.g.dart`。这两个文件归 wp0，不要手改。
- `OWNERS.yaml`：建出 `usir-ffi` 的接口对象文件、`usir-testkit` 的各接口目录、`app/lib/features/` 下的功能目录时，把它们登记给各自的负责方（功能目录分属 WP7 和 WP8）。`core/` 的其余部分默认归 WP3，`app/` 默认归 WP7。
- 流水线：`.github/workflows/core.yml`、`app.yml`、`mobile-build.yml` 是留给 0B 的空壳。它们由 `ci.yml` 按 `tools/ci/pipelines.yaml` 的路径触发，作为可复用工作流被调用，所以文件里保留 `on: workflow_call`。
- `CONTRIBUTING.md` 末尾留了一处，写在测试里加载主机版核心库的做法。三端编译的问题和解决办法写成一份架构决定记录。

## 给 WP1 的交接说明（WP1 开启时）

- `usir_synapse_dev` 归 WP1。WP1 的 `auth` 用登录检查回调拒绝一切不是由它放行的登录，两者同时加载时，开发登录要在 `auth` 的放行记录里登记，否则会被拒绝。
- Synapse 模块的网页资源会挂到每一个 HTTP 监听端口上，包括联邦端口；哪些路径对外暴露由入口代理决定。

## 已经达到的验收标准

G0 的六条要等 0A 和 0B 都完成。骨架这一段的交付物都有测试或检查为证：

- 常量：`tools/tests/test_gen_constants.py`，CI 的 contracts 流水线编译四种生成结果。
- 归属、分流、SPDX：`tools/tests/` 下的测试，CI 的 tools 流水线。
- 开发登录：`server/synapse-modules/tests/dev/` 的 34 个单元测试；CI 的 server 流水线拉起开发环境跑 `tools/dev/smoke.py`；手工确认过在非开发域名的服务器上 Synapse 拒绝加载这个模块。

## 没有解决的问题

- Docker Hub 对匿名拉取限流，开发容器和别人共用出口地址，拉新镜像时可能要等。`env.sh up` 会重试，镜像拉过一次就不用再拉。

## 正在等什么

- 项目方在 GitHub 上给 `main` 开启分支保护：必过检查只选 `summary`（来源是 GitHub Actions），要求经过 PR 合并，不要求审批，不允许强推和删除。开发环境的代理不允许线程修改这项设置。开启之前，各线程照样只在 `summary` 通过后合并。这一项不阻塞任何工作。

## 需要的真实凭据

无。

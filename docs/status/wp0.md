# WP0 公共基础

- 阶段：骨架和 0A 已完成，本线程转为集成值守；0B（客户端底座）两步都已完成，交给 WP3、WP7 和 WP9
- 更新时间：2026-12-28

WP0 分三段：骨架（本线程）、0A 接口约定和服务器底座（本线程接着做，之后担任集成值守）、0B 客户端底座（另一条线程，分两步）。0A 和 0B 都属于 WP0，PR 标题的范围都写 `wp0`。

## 做到哪一步

骨架已完成：

- 开发容器实测：Docker 能运行，能从 Docker Hub 拉镜像（会遇到限流），容器网络能模拟锥形和对称型 NAT。结论和做法写在 [README.md](../../README.md)，复现命令是 `tools/dev/probe.sh`。
- 仓库的基础文件：README、AGPL-3.0 的 LICENSE、CONTRIBUTING、CLA 占位、OWNERS.yaml、PR 模板，`wp0` 到 `wp10`、`contracts`、`cross-wp`、`security-review` 标签。
- CI 外壳：`ci.yml` 的 plan、policy、各流水线和唯一的必过检查 `summary`；PR 标题和文件归属的检查、SPDX 检查；contracts、server、tools 三条流水线有内容，core、app、web、mobile-build 是空壳，e2e-nightly 跑冒烟测试和 `tests/e2e/` 下各工作包的套件（WP1 的登录架构，以及配置基线限速下的批量批准）。`main` 的分支保护要由项目方在 GitHub 的设置里开启，见“正在等什么”。
- 常量文件 `contracts/constants.yaml`，生成到 Rust、Python、Dart 和 TypeScript，CI 检查一致并编译四种生成结果。
- 最小的开发服务器：`tools/dev/env.sh up` 拉起一台 Synapse 1.167.0（`hs1.usir.test`）加 PostgreSQL 18 和开发登录模块 `usir_synapse_dev`，`tools/dev/env.sh smoke` 走通开发登录、令牌登录、加密房间的邀请和加入、房间消息和设备间消息。
- 进度页模板和 `docs/` 各目录的说明，架构决定记录 0001。

0A 已合并的部分：

- 接口约定 C3 到 C7 的初版（#2）：事件的 JSON Schema，三组 `/_usir` 接口和目录接口的 OpenAPI，直连协议的 Protobuf，数据格式的说明，按领域分文件的 55 个错误码，按定义方登记进 `OWNERS.yaml`。经审核线程评审一次，按评审改了四处后合并，改动记在 `contracts/CHANGELOG.md`。
- 第一批测试向量（#2）：账号 ID 的推导、签名的通用做法（含 Ed25519 严格核对的反例）、第三方登录的随机数，以及 Synapse 回调返回的错误应答。
- 接口约定的流水线（#2）：Schema 和 OpenAPI 的格式校验、引用检查、Redocly 和 json-schema-ref-parser 的复核、错误码和常量的生成结果一致、测试向量可重新生成；合并后按 `OWNERS.yaml` 给使用方建 issue。
- 服务器底座（#3）：`usir_synapse` 的唯一入口 `UsirModule`、公共部分 `common`、九个子包的空壳和各自的升级脚本目录；服务器流水线跑单元测试和在真实 Synapse 1.167.0 上的集成测试。
- WP1、WP2、WP10 开启后，去掉了它们在 `OWNERS.yaml` 里由 wp0 代管的行（#5）。WP3 到 WP6 在 2026-12-16 同时开启，四行一起去掉（#150），指向它们的 issue 交给了各包。WP7、WP9 和 WP8 在 2026-12-23 先后开启，同样去掉了（#577、#602），代管到此结束。
- 本地开发环境（#7）：两台互相联邦的 Synapse（`hs1.usir.test`、`hs2.usir.test`），各带 PostgreSQL、入口代理（Caddy）和 coturn，外加社群目录服务（WP10 的镜像，从源码构建），以及邮件（Mailpit）、短信、第三方登录和推送的替身。Synapse 的配置基线初版在 `server/deploy/dev/synapse/baseline.yaml`。用法见 [server/deploy/dev/README.md](../../server/deploy/dev/README.md)。
- 入口代理自己回答 `/.well-known/matrix/server`（#221，本地验证 #220 时发现的）：原先转给 Synapse，对方的 Synapse 正在启动时答 502；刚启动的 Synapse 把这个失败记 1 小时，其间改连没有人监听的 8448 端口，所以两台服务器先后重启时，一台可能一小时连不上另一台。冒烟测试经回显的代理核对这个应答不经上游。正式部署的入口代理（WP1 的 `server/deploy/ingress/Caddyfile`）同样转给 Synapse，已告诉 WP1。
- 约定的改动记录按工作包分表（#408）：`contracts/CHANGELOG.md` 原来只有一张表，新的一行都加在最上面，几个工作包的 PR 同时开着时，合并一个，别的就都冲突，要再并一次主干、重跑一轮 CI。现在每个工作包一张表，只往自己那张里加；`tools/tests/test_contracts.py` 检查各加一行能合并到一起。CI 照旧只看有没有新增一行。
- 主干上的运行从上一次通过的提交算起（#419）：主干上一次跑一个、等一个，PR 接连合并时 GitHub 会丢掉中间那几次运行，而每次运行原来只看自己那次合并的改动，所以丢掉的那些改动在主干上就没有查过。到 2026-12-22 为止的 229 次里丢了 51 次，包括当天 #371 和 #401 改 `core/` 的两次。现在 plan 先问 GitHub 上一次通过的是哪个提交，从那里算到现在；问不到就全部跑。`contracts-notify` 每次只通知自己那次合并，去掉了并发分组，免得同样被丢掉（目前 68 次都没有丢）。
- 被取消的运行不再报失败（#484）：PR 有新的提交或改了标签时，还在跑的旧运行自动取消，而 `summary` 原来写的是 `always()`，取消以后照样要等一台机器来跑、报一次“失败”，新的运行也要等它报完才开始。2026-12-22 最近 100 次 PR 的运行里有 65 次是这样取消的，看着 PR 的线程会收到失败的通知，白查一遍。现在用 `!cancelled()`，取消的运行就记为“已取消”；有流水线失败或者超时的时候，`summary` 照样运行、报失败。取消和超时两种情形都在试验分支上看过结果。
- 改 Synapse 模块也跑核心库连开发环境的测试（#513）：这些测试认的是模块的行为，原来放在 core 流水线里，只改 `server/` 的 PR 不跑。2026-12-22 WP2 的 #495 改了撤回申请以后的结果，自己的 CI 全部通过，合并后主干的 core / devserver 才失败，改到 `core/` 的 PR 也都跟着失败，直到 WP6 在 #506 里改好测试。现在它单独是一条流水线 integration，改动 `core/`、模块的代码或开发环境都跑，约 7 分钟，只改模块的 PR 比原来多等 3 分钟左右；core 流水线不再因开发环境的改动触发。拉镜像也改成和别的任务一样匿名、经镜像站；一个包的测试失败时，别的包的测试照样跑完。
- 开发环境不再跑着旧代码（#524，WP3 提的）：Synapse、入口代理和替身只在启动时读挂进去的源码和配置，`env.sh up` 原来不管它们启动以后变没变，要自己记着重启。WP3 并入主干以后没有重启，拿新的测试对着旧的模块，误判了一次。现在 `env.sh up` 和 `smoke` 找出启动以后文件又变过的服务并重启（`tools/dev/stale.py`），所以改了代码、拉了主干以后再跑一次 `env.sh up` 就行。模块起不来的时候 `env.sh up` 也会报错并写出原因，原来照样说环境已经起来。
- C1 接口对象的测试跟 Mock 归同一个工作包（#517）：Mock 早就归定义方，它的测试却随 `app/` 归 WP7，所以 #377、#396、#432 和 #516 只因为改了自己 Mock 的测试就成了跨包的 PR，要等人来看。现在两边一致，`tools/tests/test_owners.py` 对 `core/usir-ffi/src/api/` 的每个文件核对；WP7 开启以后也不用替别人审这些测试。
- 目录服务的流水线（#11，WP10 提的）：`directory.yml` 跑 rustfmt、clippy 和连 PostgreSQL 的测试，工具链和 `core/` 一样。服务器流水线不再因目录服务的改动触发。`tools/tests/test_ci_workflow.py` 检查 `pipelines.yaml` 的每条流水线都接进了 `ci.yml`，组件目录下的每个文件都会触发某条流水线。
- 官网的流水线（#223，WP10 的 #222 配合）：web 流水线加 `site` 任务，和 `admin` 一样查许可、`npm ci`、tsc 和 Biome、Vitest、构建，再在 Chromium 里跑 WP10 的 `tests/e2e/wp10/browser/site.mjs`；`contracts/testvectors/links/` 和 `tests/e2e/wp10/browser/` 的改动也触发 web 流水线。#222 合并之前检出之后的步骤用 `hashFiles` 跳过，在 #222 的 CI 上第一次完整地跑通（约 45 秒）后去掉了这个条件（#246）；同一个 PR 里，原来什么都不做的 `tools/check.sh web` 照 web 流水线在本机检查管理后台和官网（Node 要是 `.nvmrc` 的主版本且不更旧，否则跳过并注明），浏览器里的检查要下载 Chromium，留给 CI。
- 入口代理拒绝被屏蔽的服务器（WP10 的 #381 和 #388，[ADR 0004](../adr/0004-server-blocking.md)）：开发环境和正式部署的两份 Caddyfile 用同样的规则，`/_matrix/federation/` 下的请求先问模块的 `/_usir/internal/v1/federation_check`，答 200 才转给 Synapse，`/_usir/internal/` 从外面一律 404。冒烟测试核对路径的各种写法都先问、模块答 403 和 503 都原样还给对方、名单外的服务器照常。改了开发环境的 Caddyfile，再跑一次 `env.sh up` 就会重启入口代理（#524）。
- 需求追踪表的初版（#21）：`docs/trace/` 按需求文档“需求”页第 268 版逐条列出 374 行，每行填了范围（首版 233、后续 35、说明 88、待确认 18）和负责的工作包，第一个是牵头方，测试一栏留给各工作包。格式和检查脚本 `tools/ci/trace_table.py` 的用法见 [docs/trace/README.md](../trace/README.md)。2026-12-22 同步到第 273 版（#520）：逐行和原文对过，改了两条，举报证据（R10-05：只交被举报的那几条消息各自的密钥）和治理后台（R10-06：被屏蔽的服务器的用户同时被移出本服务器上的社群），没有新增和删除。版本以后只写在 `docs/trace/README.md` 里，各节的文件不再各写一份。同一天再同步到第 282 版（#568）：改了 11 行，其中 R06-13 和 R07-33 等 WP6 的 #565 和 WP5 的 #541 合并以后才改（#577），免得和它们冲突。每个社群最多 5000 人、30 个频道，和自建服务器的最低配置，三个指标定下了，从待确认改成首版（R15-35、R15-36、R15-40）；其余八行是已经照做、需求文档补写进去的规则。WP0 自己牵头的四行（开源许可、统计与日志、可审计、iOS 版的许可）原来空着，这次填上了证据。2026-12-23 同步到第 284 版（#642）：两行，被举报的消息里的文件留一份（R10-05，WP10 的 #631），所以到期清除时它们是例外（R05-14）。
- 本地检查和生成代码的脚本（#34）：`tools/check.sh` 按改动挑出 CI 会跑的流水线，在本机跑它们的检查；`tools/gen.sh` 重新生成或检查全部生成的代码。
- 直连帧的生成器接进 `tools/gen.sh`（#243，WP5 的 #238 之后）：`core/usir-dm/protogen` 在自己的目录里运行，rustup 因此选用 `core/rust-toolchain.toml` 的工具链。contracts 流水线的 generated code 任务先装这个工具链、读缓存（和 core 一样只在主干上写），再跑 `tools/gen.sh --check`；手改 `core/usir-dm/src/frame/v1.rs` 或改了生成器都会触发这个检查。本机没有 cargo 时，`tools/check.sh` 跳过生成文件的检查并注明。
- 接口约定的改动也跑 server 流水线（#268）：模块的测试读 `contracts/http/` 的 OpenAPI、`contracts/events/` 的事件 Schema 和 `contracts/testvectors/` 的测试向量，原来只有 `testvectors/errors/` 触发 server，WP4 的 #250 改了密钥登录的测试向量，server 的测试却没有跑。本机在 #250 之后的主干上跑过模块的测试，全部通过。
- 官网的自建服务器文档跟着服务器的文件走（WP10 的 #337，#338）：`server/deploy/install.sh`、`server/deploy/README.md` 和 `usir_synapse/auth/` 也触发 web 流水线。`web/site/test/content.test.ts` 核对文档里写的安装选项、`usir-admin` 的命令和选项、文档提到的可调数值和下载安装脚本的那一行，WP1 改这几处的 PR 就会提醒更新官网的文档，不用等到下一个 web 的 PR 才报错。文档提到别的子包的可调数值时，那个子包也要加进 web 一组：WP10 的 #362 写进中继的 `relay.daily_mib` 和 `relay.max_file_mib` 之后，`usir_synapse/relay/` 也加了进去（#353）。官网的测试还读 `contracts/http/client-auth.yaml` 的工作量证明样例和 `contracts/testvectors/oidc-nonce/` 的向量，这两处也触发 web（#353）。
- 签名的测试向量补上严格核对的三条反例（#276，WP4 托办，#165 的评审）：混合阶的公钥（只有乘余因子的核对能过）、y 写成 p + 1 的单位元当公钥（OpenSSL 会收）和当 R，结果都是 `bad_signature`；`tools/tests/test_testvectors.py` 用自己的曲线运算核对这三条是怎样构造的。参考实现读 JSON 原文时查 128 层，超长的整数和嵌套过深的原文答原因码，不再抛别的异常。向量文件归 WP4，这个 PR 由 WP4 合并。
- 规范 JSON 的测试向量加上层数和超长整数（#277，WP4 托办，WP10 建议；server 由 WP1 的 #275、#283 跟上）：对象和数组交替嵌套 128 层合法、129 层 `invalid_json`，5000 位的整数 `integer_out_of_range`。参考实现读的时候就数层数、超长的整数留到规范化时报，几处错误同时出现时和核心的解析器报的一样（WP4 审核 #276、#277 时的差分测试），`tools/tests/test_usir_ref.py` 记下这些组合。向量文件归 WP4，这个 PR 由 WP4 用 4 个随机种子共 8 万个输入复跑差分测试、全部一致后合并。
- 服务器名只认小写（#454，WP4 的 #422 之后，审核线程复核的建议 4）：`contracts/events/defs.schema.json` 的三个格式、参考实现 `tools/testvectors/usir_ref.py` 和账号 ID、第三方登录随机数的测试向量改成只收小写，参考实现的正则也不再放过末尾的换行。`tools/tests/test_testvectors.py` 按 `account-id.md` 另写一遍解析规则，逐条核对样例的结果和原因码。向量文件归 WP4，这个 PR 由 WP4 合并。
- CI 拉镜像（#91）：2026-12-16 起 Docker Hub 拒绝 GitHub 运行器自带的登录，起开发环境的任务全部失败。现在这些任务先跑 `tools/dev/ci-docker-mirror.sh`，退出那个登录、匿名经 Google 的镜像站 `mirror.gcr.io` 拉取；以后新加这样的任务也照做（见 `CONTRIBUTING.md`）。
- 一键安装的检查（WP1 的 #92 之后）：server 流水线的 install 在新的 Ubuntu 运行器上跑 `server/deploy/install.sh`（`--tls internal`、一个邀请码），退出码 0 表示装好且自检全部通过，最后 `docker compose down -v` 清理。装好以后接着在这台服务器上跑 WP1 的两个检查，各 1 分钟左右。`tests/e2e/wp1/backup_restore.sh`（WP1 的 #385 之后，#387）：备份、从备份恢复到同一个目录、两台设备跨过恢复照常收消息，再模拟一次升级，先备份旧版本；#478 之后还有备份和密钥落到别人手里时的两条命令，让所有设备重新登录、换掉服务器的密钥。`tests/e2e/wp1/push_gateway.sh`（WP1 的 #420 之后，#431）：打开推送网关、经它发 UnifiedPush 的推送、查日志，再把它去掉。这两个脚本和它们用的 `restore_clients.py`、`push_gateway.py` 改动时也触发 server 流水线。
- 运行器的 TCP 443 被占着也能装（#120，#707）：GitHub 平台自己的程序 `outbound-proxy` 在一部分运行器上从开机起就占着 443。它只听 127.0.0.2，但是入口代理要听所有的地址，照样装不上。到 2026-12-22 为止 210 次 install 里碰上 5 次；12-23 从 12:50 到 14:12 UTC 看过的 64 台里有 10 台，原来“换一台装”的做法（#431）两次连第二台也碰上，主干因此红了一次。这个程序不是我们的，那里的域名解析也先问平台自己的 `dns-resolver`，所以不去停它。现在装服务器的任务先跑 `tools/ci/own-network.sh`：在运行器上隔出一个网络命名空间，把 Docker 搬进去，安装脚本和检查也在里面运行，运行器自己的连接和域名解析都不变。第二台运行器上的 `install-again` 和每晚“443 被占就跳过”的判断都去掉了。合并前在一个临时分支上试过（运行 51352459684）：一台被占着的、一台没被占的，从装好、备份恢复、推送网关到浏览器里打开后台都通过。
- 在重新终结 TLS 的代理后面构建目录服务（#90，WP10 的 #99 配合）：`USIR_DEV_BUILD_CA=<代理的 CA 证书包> tools/dev/env.sh up`，证书包作为构建密钥交给 cargo，不进镜像。0B 的开发容器就在这样的代理后面。
- CI 的服务容器（#101）：运行器在任何步骤之前就带着自己的凭据拉服务容器，`directory.yml` 的 PostgreSQL 改从 `mirror.gcr.io` 拉，摘要不变。
- 管理后台的网页（WP10 的 #109 之后，[ADR 0007](../adr/0007-admin-console.md)）：web 流水线查许可、`npm ci`、tsc 和 Biome、Vitest、构建；开发环境的 `admin-ui` 从源码构建网页，拷进卷后由 hs1、hs2 只读挂上、在 `/admin/` 提供，网页更新时两台 Synapse 自动重启；冒烟测试经入口代理核对 `/admin/` 的安全头和缓存。WP10 在浏览器里的检查（#122）每晚跑，排在批量批准之后，用配置基线的限速。
- 目录管理接口的身份断言（#220，WP10 的 #211 之后）：两台服务器各一把断言密钥（`governance.directory_assertion_key_path`），目录服务只信 hs2 的，开发环境里由 hs2 扮演官方服务器，hs1 签的被拒绝。`env.sh up` 在 Synapse 的镜像里（不联网、不挂数据卷）用模块自己的代码算出 hs2 的那一行 `[admin.keys]`，和 WP10 的 `dev-compose.toml` 一起写成 `.local/directory.toml` 给目录服务，内容变了就重启目录服务。`tools/tests/test_dev_config.py` 检查每把模块密钥都挂进两台服务器、装到 `/data/usir/`、在 `common.yaml` 里用上。后台的浏览器经 `governance.directory_console_url` 访问目录（`http://127.0.0.1:8092`，主机上映射出的端口，WP10 的 #249 之后，#257），冒烟测试检查两台服务器 `/admin/` 的 `connect-src` 只多放行这一个来源。
- 短信验证码（WP1 的 #123 之后）：开发环境两台服务器的 `auth.sms` 把验证码短信发到替身，冒烟测试经 hs1 的模块走一遍手机号登录；每晚的端到端测试跑验证 13 的到达率脚本，号码每次随机生成，要求 6 个请求全部收下、60 秒内到达。
- Google 和 Apple 登录（#237，WP1 的 #217 之后）：开发环境两台服务器的 `auth.google`、`auth.apple` 指向替身，客户端 ID 是编的，系统组件和网页流程各一个；冒烟测试检查 `server_info` 列出这两种方式。替身的网页流程另收 Apple 用的 `response_type=code id_token`，身份令牌带 `c_hash`。完整的登录由 WP1 的端到端测试走：`tests/e2e/wp1/oidc_login.py --database`（WP1 的 #256 之后，#251）每晚在短信验证码之后跑，约 30 秒。
- 私聊的服务器端规则（WP1 的 #304 之后，#320）：`tests/e2e/wp1/dm_rules.py` 每晚在 Google 和 Apple 登录之后、宽松限速下跑，约 1 分钟：只建私聊模板的房间、私聊里没有第三个账号、两类都不是的房间被拒或者被请出、提醒和私聊请求的上限。它经开发包的开关在两台服务器上打开两条规则，结束时放回原值。开发环境的 `common.yaml` 仍是 `config: {}`（`rooms` 关、`two_person` 开），等各包的测试都只建私聊模板的房间，WP1 再通知改成 `dm_rules: {rooms: true}`。约定检查的一条用例原来假定 `dev.yaml` 不声明 `matrixAccessToken`，先改用 `adminSession`（#308）。`tests/e2e/README.md` 的表同时补上已经接进每晚的 Google 和 Apple 登录、目录的管理和后台的三组浏览器检查。
- 每晚的端到端测试加上 WP2 的社群服务（`tests/e2e/wp2/`，环境没起来时报错而不是跳过）和 WP10 的举报（`reports.py`，WP10 的 #136 之后）；开发环境给两台服务器各配一把举报内容的证据密钥（`governance.evidence_key_path`）。举报之后接着跑 WP10 举报的转交（`handover.py`，WP10 的 #152 之后，#156），再跑目录的管理（`directory_admin.py`，WP10 的 #244 之后，#251）：hs2 扮演官方服务器，用 #220 配的断言走一遍下架和恢复、审核、拒收、分类和举报队列。再接着跑服务器的屏蔽（`server_blocking.py`，WP10 的 #388，46 项，约 30 秒）。换成配置基线的限速以后，浏览器里的管理后台检查之后再跑后台的目录页（`directory.mjs`，WP10 的 #265 之后，#271）、治理的四页（`governance.mjs`，WP10 的 #288 之后，#290）、设置的五页（`settings.mjs`，WP10 的 #299 之后，#302）和官网的注销页（`delete-account.mjs`，WP10 的 #345 之后，#353，先在 `web/site/` 里装好构建官网要的包），共用装好的 Chromium。注销页从本机地址发 4 封验证码邮件和 2 条短信，排在换成基线限速的重启之后，计数从零开始。
- 不带 U社 模块的第三台服务器（WP10 的 #428，[ADR 0004](../adr/0004-server-blocking.md)）：`hs3` 是一台普通的 Matrix 服务器，平时不启动，`tools/dev/env.sh up hs3` 才起来，用来测互通的默认设置。同一个 PR 把 hs1 和 hs2 的 Synapse 改成固定地址：两台一起重启时可能互换分配来的地址，目录服务记着旧的，就会向另一台取上架资料。`tools/tests/test_dev_config.py` 检查这两处。
- 每晚的流水线加上 WP10 其余的检查（WP10 的 #428）：`devserver` 多了互通的默认设置（`interop.py`，自己启动和停掉 hs3）和原来手动运行的六组；新的任务 `installed` 用一键安装脚本装一台服务器，在浏览器里打开它的后台，约两分钟。`devserver` 多跑约三分钟，时限从 30 分钟放宽到 45 分钟；`installed` 原来遇到 443 被平台占着的运行器（#120）就跳过这一晚（#435），#707 起照常跑。WP1 的 #553 起又多了任务 `two-servers`：一键部署的验收，在两台全新的机器上各装一台，两组系统各用一台运行器，约 7 分钟。2026-12-22 夜里第一次带着这些检查定时运行，全部通过；5000 人加入社群的空间从前几晚的 37 到 59 分钟降到 23 分钟，是 WP2 的 #495 和 #511 起了作用，内存没有变。全部套件的说明在 [tests/e2e/README.md](../../tests/e2e/README.md)。
- 开发环境的日志（#95，WP1 发现的）：入口代理只留证书管理的日志，失败请求的 `http.log.error` 带客户端地址和请求头，不再记；coturn 加了 `simple-log`，否则它会改写容器里 `/var/tmp` 下的日志文件，会话行带客户端地址；不写日志的三行挪到配置最前面（#98）。
- PostgreSQL 按固态硬盘和短的递归估计（#566，WP2 发现的）：按默认值，Synapse 每存一个成员或权限的变化就把授权链的整张表读一遍，表有几万到几十万行时要几十毫秒。开发环境先把 `random_page_cost` 改成 1.1（#577），WP1 的 #587 在正式部署和开发环境都再加上 `recursive_worktable_factor=1`：300 人、30 个频道的社群里，找授权链的那条查询从每次 17 毫秒降到 1.7 毫秒（[报告 14](../verification/14-selfhost-resources.md)）。
- 手机编译在 Android 模拟器上连真的 HTTPS 服务器（WP9 的 #619）：核心库连七台证书有好有坏的服务器，再核对两个发布包里有联网的权限、核心库按名字找的类和函数，一共约 50 秒；`core / android` 加了 `usir-platform` 的 clippy，这部分代码只在 Android 上编译。模拟器起不来时，脚本里等启动的循环原来会超过它写的 10 分钟，因为 `adb shell` 自己会卡住，要等到这一步 20 分钟的上限，日志也没有打印；现在每次 `adb shell` 都有时限，10 分钟按时钟算（#642，WP9 试 Android 7 的镜像时发现的）。WP9 的 #664 又加一步：让系统各做一次云备份和换机迁移，两边都带不走 App 的文件，约半分钟。#692 再加两步，一共约一分钟：在模拟器上打开测量 App 量一遍，最后另编一个给测试者用的安装包（附件 `measuring-app`，只有 arm64）。它的签名每次都不一样，装新的一版要先卸载旧的；换成固定的测试签名要项目方给一把密钥，WP9 发给测试者之前再提。
- 架构决定记录的编号只用一次（#602）：2026-12-23 WP7 的 #593 和 WP3 的 #560 都用了 0015，各自的 CI 看不到对方，先后合并进了主干。0015 归 #560，因为 C2 的说明、ADR 0010 和 WP4 的分支已经引用它；0016 留给 WP9，WP7 的改成 0017（#600）。现在 `policy` 跑 `tools/ci/adr_numbers.py`，编号重复或者标题行没有跟着改名，后合并的 PR 就通不过；加上 `--index` 还核对索引里的标题、链接和状态，由集成值守更新索引时用。
- 联邦的退避（#161，WP2 发现的）：Synapse 连不上对方时暂停向它发请求，默认 10 分钟起，记在数据库里。各套件重启服务器的那几秒里，另一台的请求得到入口代理的 502，之后的加入房间就失败。开发环境改成 2 秒起、最多 30 秒；`tools/tests/test_dev_config.py` 检查开发环境的配置文件不替换基线的顶层键。
- 每晚的 5000 人社群模拟（#189，WP1 的 #183 之后）：按开发计划的验证门槛表，验证 14 的 `resources.py` 和 `federation_burst.py` 每晚在 e2e-nightly 的另一个任务里跑，和端到端套件并行，约一个半小时，结果的 JSON 行留作运行的附件。GitHub 的定时任务可能晚几个小时才开始，第一次定时运行就比 18:17 UTC 晚了约 6 小时。
- 手机编译没排到机器也建 issue（#431 和它的后续）：2026-12-22 主干上有 5 次编译，iOS 的任务等了 15 分钟没有等到 macOS 的运行器，被 GitHub 放弃，`report` 却没有建 issue：它的条件只认失败和取消，而这样的任务在 `needs` 里的结果是 `abandoned`（GitHub 的文档没有写，试验的运行 51056809203 打印出来的）。现在 iOS 没等到机器时，`ios-again` 在同一次运行里再排一次，步骤用 YAML 的锚点共用；还是没等到，就为这个平台建一条 issue，开着的时候不再建第二条，以后在主干上编译通过时自动关掉。编译失败照旧每个提交建一条。
- CI 下载工具时连不上服务器也重试（#486）：2026-12-22 主干的一次 Android 编译（运行 51066689571）卡在下载 Flutter，`storage.googleapis.com` 有几秒连不上。`curl --retry` 只管超时和 503 这类应答，连不上就直接放弃，要加 `--retry-all-errors`。Flutter 和约定流水线里的 Dart SDK 两处都改了，最多再试 5 次、共约半分钟；下载的文件照旧核对 SHA-256。`tools/tests/test_ci_workflow.py` 查 CI 的脚本里每一处 `curl` 都带这个参数。
- 装测试用的浏览器不再等 Ubuntu 的软件源（#528）：2026-12-22 主干的一次运行（51091735158）里，`web / site` 等 `playwright install --with-deps` 下载 22.7 MB 的包，软件源只有每秒十几 KB，到 20 分钟的时限就被取消。运行器的镜像自带 Chrome，Chromium 要的库本来就齐，`--with-deps` 多装的只有字体，检查用不到。现在 web 流水线和每晚的两个任务都只装 Chromium 本身；`tools/tests/test_ci_workflow.py` 查流水线里没有不先看镜像里有没有就去装系统包的步骤。
- 约定检查的测试只算一次样例（#568）：`tools/tests/test_contracts.py` 有三十多个用例各自改坏一处约定再跑整个检查，每次都把全部测试向量重新算一遍。WP4 的备份文件（#552）的样例要跑 Argon2id，`tools/tests/` 整套在本机因此从约 50 秒变成 2 分多钟。现在样例在这个文件里只算一次，核对仓库本身的那一条照旧从头算。
- 依赖里没有第三方的统计和崩溃上报（#568，需求 R15-14）：`tools/tests/test_no_tracking.py` 查仓库里的每个锁文件，还查 App 的原生库名单（`app/licenses/`）里没有宽到会放它们进来的写法，例如 `com.google.firebase:*`。改了 App、核心库、目录和网页的依赖就会跑。
- 每天查一次安全公告（#380）：停工期间 matrix-sdk 0.20.0 新出了六条公告（RUSTSEC-2026-0699 到 0704，修正版本 0.20.1），主干没有改动，所以没有流水线会报，2026-12-22 复工时才因为动到 `core/` 的 PR 都过不了 `core / deps` 发现。新的 `advisories.yml` 每天在主干上对 `core/` 和 `server/directory/` 跑 `cargo deny check advisories`，查出来就建 issue，打上 `wp0` 和负责方（WP3 或 WP10）的标签，同一条还没关就不再建。`tools/tests/test_ci_workflow.py` 检查仓库里每个 `deny.toml` 都查到。
- 手机里的 SQLite 换成修好的（#860，issue #6）：RUSTSEC-2026-0502 是 SQLCipher 4.19.0 的漏洞，打开别人伪造的数据库和 `-wal` 文件时可能读到没有初始化的内存。版本由 matrix-sdk 定，2026-12-17 出的 0.21.0 才跟上，所以 matrix-sdk 从 0.20.1 升到 0.21.0，rusqlite 从 0.41 升到 0.43（SQLCipher 4.20.0，SQLite 3.54.1），`core/deny.toml` 里的例外去掉。除了记着 SDK 版本的那一行，我们的代码不用改。源码逐处比过：加密那部分的改动都在我们没有打开的功能里，ADR 0008、0009、0010、0013、0015 里“升级 SDK 时逐项核对”的都没变。旧版本写的存档（包括写到一半被杀掉的）和 SDK 的四个数据库，新版本都打得开。SDK 新建的数据库从此会把删掉的内容空出来的地方还给系统，以前建的不会；现在还没有正式的用户，所以不用转换。
- 每晚“两台全新的机器”的测试从签好的发布装（WP1 的 #823 之后，#849）：`main` 上有了公钥，说明里的那条命令就先取签好的清单再装，而 `tests/e2e/wp1/two_servers.sh` 扮演的 GitHub 原来只给得出没有签名的 `main`，公钥合并的那天起就装不上了。现在它用 `trial_release.py` 临时生成密钥、签两版，三台机器都从第一版装，核对签名的那一步是真的；官网上写的安装脚本的 SHA-256 对得上；中间有一次用 `--ref main` 装没有签名的，签好的清单随之去掉；最后发布修了漏洞的第二版（`trial_release.py --security`），自检提示，`usir-admin upgrade` 从 GitHub 升级上去。在 GitHub 的运行器上每对系统约 10 分钟，其中升级半分钟。WP1 的测试里另有 8 条是照“还没有公钥”写的（`test_selfcheck.py`、`test_updates.py`，和连着真的 Synapse 跑的 `test_synapse.py`），公钥一放进去就会失败，也改成了有没有公钥都成立。
- 每天查服务器组件的安全更新（#641，WP1 提的）：Synapse 1.167.1 在 2026-12-17 修了五个严重的漏洞，WP1 过了六天才偶然看到，因为 `advisories.yml` 只看 Rust 依赖。现在它每天另跑 `tools/ci/upstreams.py`，拿镜像里钉的版本去看各自的作者公布了什么：仓库里的安全公告盖不盖住我们的版本，之后的版本在说明里有没有提到安全修正，PostgreSQL 有没有更新的小版本。公共的漏洞库靠不住：修正发布六天以后，OSV 和 GitHub 的公告库里都没有这五条，也没有 7 月 1.157.2 修的十一条，5 月的才有。两个来源都要看，因为 coturn 的公告比版本晚好几天甚至没有，Valkey 有几条公告的版本范围写得不对。用 2026-12-23 能看到的公告回放过：1.167.0 的六条和 1.167.1 都报得出来，别的组件钉的都已经是最新的修正。镜像的标签因此要写到具体的版本，PostgreSQL 从 `18-alpine` 改成 `18.7-alpine`，摘要不变；新加的镜像要登记问谁，没有登记 CI 不通过。自建服务器从 #666 起每天查有没有新的一版（[ADR 0019](../adr/0019-newer-versions.md)），所以升级钉着的组件时，要在同一个 PR 里照 `server/deploy/RELEASES.md` 加一版，issue 的正文也这样写（#691）。从 #1288 起也问 Rust 和 Flutter，它们的代码编在 App 里：开工时用的 Rust 1.97.0，作者五个月前就用 1.97.1 修过一处编错机器码的毛病，没有人会知道；后来又查出它在 arm64 上可能把 C 函数回答的“否”读成“是”，正式的安装包在模拟器上打不开（#1277）。Rust 只有要修东西才出第三位数的版本，所以我们这一版的都报，更新的版本看说明里有没有写漏洞或编错机器码；Flutter 只修最新的一版，所以我们这一版的修正和下一版的第一次发布都报。它每一两周就出一次修正，所以这两样各只开一条 issue，关掉以后有新的再开；安全公告照旧每条都开。
- 每天也查依赖包的安全公告（#822，WP10 提的）：网页和官网的 npm 包、App 的 Dart 包、镜像里的 Python 包，出了公告原来没有人会知道。`advisories.yml` 现在另跑 `tools/ci/advisories.py`，拿仓库里每个锁文件和 Synapse、Sygnal 两个镜像里装的 Python 包去问 GitHub 的公告库，被人塞进恶意代码的版本也查。三个来源比过：npm 和 Dart 的官方源用的就是 GitHub 的公告；PyPI 自己的清单两个月后还缺 Pillow 的一条（GHSA-rfgq-q3w2-pmv2）。GitHub 找 Python 包时分大小写，Pillow 10.2.0 的公告有 20 条记在 `pillow` 名下、33 条记在 `Pillow` 名下，所以各种写法都要问。每个锁文件或镜像各开一条 issue，看过不影响的写明理由关掉，不另外写例外名单。Gradle 和 CocoaPods 下载的库没有锁文件，镜像里的系统包也不在内。
- 每天也看服务器用的镜像有没有重做过（#1345）：镜像里除了程序还有 Debian 或 Alpine 的系统包，例如 coturn 用的 OpenSSL。修了漏洞以后，作者用同一个标签重做镜像，我们按摘要钉着，不换就一直是旧的，以前要靠人在发布之前想起来。`tools/ci/rebuilt_images.py` 问镜像站标签现在指着哪一份，变了就比两份里的系统包，说出换了哪几个，包都一样的不算。同一时间只开一条 issue，服务器的下一版顺手换上。第一次跑就看出 Valkey 的重做过，换的是 Alpine 的几个基本工具，碰不到我们用的东西。
- 每天也查安卓安装包里的库（#1353）：它们由 Gradle 下载，没有锁文件，以前出了安全公告没有人会知道。许可证检查本来就让 Gradle 说出往两种安装包里各放哪些库、哪一版，这一段现在是 `tools/ci/gradle-dependencies.sh`，每天的检查也跑它，`tools/ci/advisories.py` 拿去问 GitHub 的公告库。第一次查了 64 个，都没有公告。iPhone 的 App 没有第三方的 Swift 包，以后加了有测试提醒。
- 给每一版签名用的网页（#746，[ADR 0022](../adr/0022-signed-server-releases.md)）：`tools/release/sign.html` 是一个文件，项目方存在自己的电脑上打开，不联网、不装东西，新建密钥、签名都在里面，服务器和安卓 App 的版本都用它签。签之前要填安全评审写下的核对码，对不上就签不了。新的流水线 release 在 Chrome 和 Firefox 里走一遍，和测试向量比；Windows 和 macOS 上的手动跑。用法、密钥文件的写法和改网页的规矩在 [tools/release/README.md](../../tools/release/README.md)。
- 服务器的代码包，和从加一版到签好的每一步（#755，[ADR 0022](../adr/0022-signed-server-releases.md)）：`tools/release/server_package.py` 从一个提交打出代码包，谁来打都一模一样，约 0.8 MB，官方的社群目录（#754）和官网（#770）也在里面。包里有哪些文件写在 `server_package.txt`，照被打包的那个提交里的算，所以以后加文件不会让签过的那一版对不上（#778）。测试安装和升级用 `trial_release.py`：临时生成两把密钥，从当前的提交做一份签好的发布，验签的那一步也真的跑（#795）。`tools/release/server_release.py` 做其余的：工作流 `server-release` 用它把新的一版放进 GitHub 的 Release、建 issue 等签名；签之前集成值守和安全评审各自用它重新打一遍来比，得到核对码，也看到哪些正式的值还没有定（#840，`contracts/constants.yaml` 里的 `placeholder` 是 WP9 的 #808 加的）；签好的清单用它放进主干。CI 核对主干上的那一份：签名对，代码包就是那个提交打出来的，以前签过的每一版服务器都认得它。server 流水线的 install 从签好的试的发布装，再升级到下一版（WP1 的 #823 之后，#848）：`tools/release/check_upgrade.sh` 核对装好的服务器留着它那一份清单，改过的包、别人签的发布和更旧的一版都被拒绝、什么也没有动，升级之前先备份，升级以后跑的真的是新的一版。约半分钟。项目方的公钥进 `contracts/constants.yaml` 之前，工作流什么也不做，服务器照旧装 `main`。
- 装好以后一律用 `sudo usir-admin upgrade` 升级（#876，[ADR 0022](../adr/0022-signed-server-releases.md) 第 4 条，WP1 的 #823 之后）：信、后台、官网、部署说明和自检原来都叫运营者从 `main` 重新下载 `install.sh` 再运行。核对用的公钥就写在这个脚本里，改得了 `main` 的人能连公钥一起换掉，签名就白做了。现在只有第一次安装和从备份恢复才下载它，以后由服务器上留着的那一份核对新的一版；升级失败要退回去时，也用留在旧目录里的那一份。第 8 版起才有这条命令，更早的服务器这一次照旧下载脚本来升级，写在 `server/deploy/RELEASES.md` 里。安装脚本另外改了两处，都是审 #823 时看到的：在仓库里运行时给了 `--from` 或 `--ref`，原来悄悄不理、装的还是仓库里的源码，现在说明用不了；下载清单和代码包有了上限（清单 64 KiB，代码包是清单里写的大小），给得再多也写不满磁盘。
- 检查少等几分钟，苹果的编译不再每次从头来（#900）：仓库的缓存一共只能放 10 GB，超过了 GitHub 就丢掉最久没人读的，2026-12-23 晚上丢的正好是 iOS 的那一份，每次编译因此要一个多小时，还占着本来就排不上的苹果机器。量下来最大的一份 1.5 GB 里有 1 GB 没有用：我们自己的测试程序和锁文件早已不写的旧版本，一代一代留在里面。`tools/ci/prune_cargo_target.py` 现在存之前把它们都清掉，换了 Rust 的版本就不再拿旧的来用；`tools/tests/test_ci_workflow.py` 核对每一份编译结果的缓存都先清再存。开发环境原来每次起来都把社群目录重新编一遍，占一分半钟，而大多数改动碰不到它；现在 integration 和 server 的 devserver 把编好的镜像也存进缓存，名字由编它用到的每一个文件算出来，每晚的测试照旧从源码编。App 的测试原来只用一半的处理器，现在全用上。
- 核心库编得快几倍（#927，[ADR 0030](../adr/0030-async-trait-macro.md)）：`usir-matrix` 要编将近两分钟，几个连开发环境的测试又各要二十秒到三分钟，每个 PR 的几条任务都要重来一遍。时间花在证明每个异步方法的 future 能换线程上：`async-trait` 给每个引用参数一条自己的生命周期，再加上条件，编译器记住的结果就用不上了。现在用自己写的宏 `core/usir-async-trait`，不需要那些条件；它在工作区里还叫 `async_trait`，各包的代码不用改。同一台电脑上，我们自己的代码连同所有测试从 5 分 36 秒降到 1 分 12 秒。
- 整个 App 对着真实的核心库和真实的服务器跑（#939，WP7 的 #923 之后）：选自建服务器、邮箱注册、三个底部页面、退出并删掉手机上的，再用密钥身份注册，场景和对着 Mock 核心的是同一份。动到核心库或服务器的 PR 在 integration 里跑，不用模拟器（`tests/e2e/wp7/app.sh`）；核心库和那里的测试一次编出来，免得 Matrix SDK 因为特性不同再编一遍。每晚在安卓模拟器上跑，用安装包里的核心库（`android_app.sh`，e2e-nightly 的任务 `app`）。
- 改了脚本和约定，用到它们的检查跟着跑（#939）：#900 给清缓存的脚本改了名字，`tools/ci/pipelines.yaml` 里却还是旧的，改这个脚本时用它的流水线一条都不跑；网页的测试读的几份约定和服务器文件也不在名单里（WP10 列的），改坏了要到下一个动网页的 PR 才发现。都补上了，`tools/tests/test_changes.py` 现在核对每条流水线运行的脚本都在它自己的名单里。同一个 PR：App 的三个任务各自下载、解压 1.5 GB 的 Flutter，每个要四十多秒，现在从缓存取；integration 编测试程序时同时起开发环境；夜间测试在换掉容器之前先打印日志，2026-12-23 那次失败（#920）时 hs1 当时的日志已经跟着旧容器没有了。
- 检查少占机器（#948）：GitHub 同时只给这个账号 20 台机器，十条线程一起开 PR 时常有四十到六十个任务在排队，等的时间比跑的长。连开发服务器的测试从 7 到 8 分钟降到 3 到 4 分钟：`cargo test` 把别人写的库按 `opt-level = 1` 编，开发服务器不按客户端地址限流（本机来的请求都算同一个地址，登录的测试一直在互相等），两个包的测试同时跑（`tools/ci/cargo_test.py`）。只改核心库的 PR 不再跑 App 自己的测试：它们对着 Mock 核心，核心库怎么改都影响不到，每次却占 11 分钟；两边合在一起的检查另成一条流水线 bindings，许可证和截图字体的检查也各成一条，只在相关的文件变了才跑。PR 里只给手机的架构交叉编译，模拟器的那种合并到主干再编。服务器模块的 4351 条测试分给每个处理器（pytest-xdist），从 6 分半降到两三分钟。
- 手机编译合并以后二十多分钟就有结果（#960）：主干上一次只跑一个，一轮原来要一个多小时，通过的几轮平均盖住 10 个 PR，哪一个弄坏的不好找。时间大半花在安装包上，而改了代码弄坏的，模拟器上的测试就看得出来。现在合并以后只跑测试，安装包每晚编一次，手动触发时也编；改了打包的 PR 照旧在合并前手动编一次。按 2026-12-21 到 24 日的 163 次合并推算，从合并到有结果平均从 93 分钟降到 37 分钟。
- 编译结果的缓存有了新东西才存（#960）：缓存原来跟着锁文件起名，2026-12-21 到 24 日锁文件改了 30 次，26 次只是我们自己的包之间的依赖变了，七份缓存却每次都换个名字重存一遍，把别的挤掉（一共只能放 10 GB）；只改了特性或者编译配置的时候锁文件不变，反而不存，以后每次都要重编。现在每次从最新的一份开始，`tools/ci/prune_cargo_target.py` 对照 cargo 记下的指纹，编了缓存里没有的库才存下一份。
- 安卓编译不再卡在 Maven Central（#972）：#919 新加的扫码用的库 zxing 缓存里还没有，每次都要下载，而 Maven Central 有时嫌 GitHub 的运行器问得太多，一分钟里 7 次都答 429（运行 51499428256）；主干上从那以后还没有一次从头编到尾，缓存也就没有补上。现在 CI 里的 Gradle 先向谷歌的镜像要，镜像没有的照旧向 Maven Central 要（`tools/ci/maven-mirror.init.gradle`，用的地方见 CONTRIBUTING.md）。只在流水线里用，国内连不上谷歌的地址。
- 官网版的 App 自己更新，每次手机编译都试一遍（#1009，接在 WP9 的 #951 之后）：在模拟器上从旧的一版更新到新的一版（`tests/e2e/wp9/android_update.sh`）。每晚另编一份官网的安装包，核对里面有更新要用的权限和那段代码，商店的包里没有。同一个 PR：Gradle 下载的库也是有了新的才存（`tools/ci/gradle-downloads.sh`），原来只有从头编到尾、连安装包都编完的一次才存；手机上的测试失败时，编好的和下载好的照样存下，下一轮不用重来。
- 闭源的库只有商店版可以有，由流水线核对（#1009，查两遍的那一半是 WP9 写的）：谷歌登录的对话框是闭源的，只进商店版。licenses 流水线把安卓商店版和官网版的依赖各列一遍、各查一次，闭源的库要在 `app/licenses/gradle.yaml` 的 `closed` 一格里一个一个写上全名，官网版里有了就失败。读 Gradle 印出来的依赖时，原来会漏掉几种写法：没有写版本的（版本由别处定）、写成范围或者必须是哪个版本的、换成了另一个库的。现在每一行都要认得出来，没有下载到的库也算失败，因为看不到它还带了什么。
- 给一种处理器编的安卓包，里面只有那一种处理器的库（#1009，`app/android/` 归 WP9）：官网版不能按处理器拆包（那样会改版本号），而不拆包的时候，Flutter 把它认得的三种处理器都放行。第一次在流水线里编官网版的 arm64 包，就带上了前一步留下的 x86_64 核心库，92 MB 变成 173 MB；从头编的也有 32 位的库（`path_provider` 带来的 `jni` 给每一种处理器都编一份），那样的手机装得上，却打不开。现在 `app/android/app/build.gradle.kts` 只放行这次要编的，`check_release.sh` 核对包里有的每一种处理器都齐全。
- 给手机编核心库时，存着的编译结果真的用得上了（#1040）：#900 起存缓存之前先清掉没用的，清得多了。别人写的库有编译脚本的，脚本是给运行器编的，它做出来的东西是给手机的，放在另一个目录里；清理时没有在那里看到脚本，就把这些当成旧的删了，cargo 只好把用到它们的库都重编。于是 `core / android` 和两个平台的手机编译，每编一种处理器都白编 180 多个库，OpenSSL 和加密用的 C 代码也在内；日志是清完才数的，所以写着“新编 0 个”，没有人看出来。在本机用真的核心库量：清理以后再编一次，从 2 分 12 秒降到 41 秒，别人写的库一个也不重编。
- WP7 和 WP8 的两份真服务器测试并排跑（#1040，WP8 的 #1008 之后）：一份有一分钟在等第二条验证码，原来另一份排在它后面。两份各用一份 `app/` 目录：第一次试的时候在同一个目录里跑，WP8 的那一份实际跑成了 WP7 的三条测试，还显示通过，因为 Flutter 把要编的是哪个测试写在一个名字固定的文件里。写进了 CONTRIBUTING.md。
- iPhone 怎样提醒新消息，每晚在模拟器上试一遍（#1040，测试是 WP9 的 #1023）：App 开着、在后台、没有运行时各来一条推送，点了都回到那个对话。
- 一条测试没过，安装包照样编；模拟器自己的系统界面卡住时，不再挡住 App（#1343）：12 月 27 日 iPhone 模拟器上的通知测试没过，它后面的归档、隐私清单和许可的核对就都没有跑。现在手机编译里编安装包的那些步骤，前面的测试没过也照样跑。12 月 28 日没过的是安卓的“在模拟器上打开安装包”（#1338）：模拟器刚开机，它自己的系统界面卡了几秒，安卓弹出窗口问要不要等，没有人点，窗口一直盖着 App。在 GitHub 的机器上把系统界面停住 8 秒重现了，一分钟以后窗口还在；现在开机以后设 `hide_error_dialogs`，安卓直接重开卡住的程序，不弹窗口。关模拟器之前还列出谁卡住过、谁闪退过。
- 每晚核对 iPhone 真机包的隐私清单（#1055，清单和脚本是 WP9 的 #1048）：苹果点名了几类函数，App 调用了却没有写明原因，苹果就不收。核心库升级 SQLCipher 或者加密用的库，会不知不觉多用一类；现在当晚就知道，不用等提交商店时退回来。
- 开发环境的服务器一启动就把 Synapse 的一次性更新做完（#1040）：全新的数据库要补做 61 个，默认每做一个停一秒，头一分钟里测试和它们一起跑，删房间偶尔撞上其中一个，答 500，`deleted_rooms_are_gone` 就失败（#968 和 #1040 的检查各碰到一次）。`server/deploy/dev/synapse/common.yaml` 去掉了停顿，从 65 秒降到不到 1 秒。
- 自研协议的公开文档有了完整的索引（#1070）：[docs/protocol/README.md](../protocol/README.md) 按账号和身份、私聊、换手机、服务器之间、发布列出每一份，连同 `contracts/formats/` 里的格式和测试向量。列完发现社群的协议还没有写成一篇的，开了 #1056，发布之前由 WP2 和 WP6 写。
- 发布的流水线只装锁定到哈希的包（#1080，接在 WP9 的 #1068 之后）：两条发布流水线原来装 `tools/requirements.txt`，直接用的包钉了版本，它们自己要用的每次都取最新的，而这些代码跑在能写仓库的任务里，或者跑在编译 App 的那台机器上。现在只装 `tools/release/requirements-locked.txt`；App 的那条把写清单和放发布页拆开，写仓库的权限只给放发布页的任务，它只运行 `gh`。
- 每晚的测试卡住、到了时限，也开 issue（审 WP9 的 #1091 时看出来的）：到了时限的任务结果是 `cancelled`，而 `e2e-nightly` 的 `report` 只认 `failure()`，不会开。从来没有卡住过，所以没有露出来；在分支上试了一次才确定（运行 51568132429）。别的几条定时的流水线早就是比较每个任务的结果，这一条也改成这样，测试守着以后新加的。同一个 PR 里，`tools/ci/install-flutter.sh` 不再删掉别人放在 `~/flutter` 的 Flutter：WP9 的编译文档（#1091）叫谁都可以运行它。
- 连着真服务器的测试反复跑了一遍，把时过时不过的找全（2026-12-24）：在分支上用十台机器，核心库的 48 遍，整个 App 的场景 20 遍。App 的场景全过；核心库的找到三处，都查到了原因：两条测试赶在对方知道之前就动手（WP5 的 #1147 改好了）；中继的测试结束时不关通道，开发环境的中继只有 40 个端口，十分钟里跑到第三遍就用完了（WP5 的 #1203 改好了，CI 一次只跑一遍，本来也碰不上）；还有一处是 Synapse 自己的（#1163）：两件事几乎同时写进去时，它叫醒手机早了一步，私聊请求、撤回、“有新手机”的提示偶尔晚半分钟到一分钟，不会丢。WP1 的 #1168 在我们的模块里补上，用真的 PostgreSQL 复测过：故意让前一件事晚写完时，从 19.4 秒（同步等 10 秒）变成 0.1 秒；每秒 50 条时，原来 600 条里晚 8 条，现在 1200 条里一条都不晚。修好以后在四台机器上又跑了 32 遍，全过。
- App 对着真服务器走的场景，新加的不用再登记：integration 和 server 两条流水线跑 `tests/e2e/` 里的哪几个脚本，这些脚本又跑哪些测试、引用哪些文件，原来要一个一个写进 `tools/ci/pipelines.yaml`，漏了的话，改那个文件的 PR 就不跑它。#1149 新加的两个（WP10 提的）和一个更早的都不在名单里。现在名单里只写流水线自己（`follow: …`），其余由 `tools/ci/changes.py` 从里面找出来。
- 开发环境的入口代理第一次启动时不再偶尔没有证书（原因是 WP9 查到的）：`server / devserver` 的冒烟测试有时红一次，日志里 hs1 的代理写着 `Obtain: saving assets: … no such file or directory`，要过一分钟才再试，其间 hs2 连不上它。Caddy 每次启动都清理一次存储，把空目录删掉；全新的数据卷上，正好会删掉刚为证书建好、还没有写进文件的那一个。平时差几十毫秒，机器忙、磁盘慢的时候才撞上：本机空跑 3800 次没有碰到，把两边各拖慢一点就每次都是同样的报错。开发环境的两份配置里关掉了这一步（`storage_clean_interval off`），同样拖慢也不再出错。正式部署的那一份由 WP1 改。
- 文档之间的链接指到不存在的文件或标题时，PR 的 `policy` 会指出是哪一行（`tools/ci/doc_links.py`，不到半秒；本机的 `tools/check.sh` 也查）。起因是 #1229 有一处链接写错了文件名，评审时才看到。主干上 165 份文档互相之间的 1033 处链接现在都对；标题的叫法是照 GitHub 的规则算的，拿 45 份文件的 698 个标题和 GitHub 给的比过，全部一样。别的网站的链接不查：那边一时打不开，不是我们的改动有错。同一步还查文档里的表格（`tools/ci/doc_tables.py`）：空行以后的行 GitHub 不当作表格，格子比表头多的，多出来的不显示。起因是 #1253 新加的一条威胁落在了表格外面；一查，`contracts/CHANGELOG.md` 有一行因为文字里的竖线，后三格一直看不到，已改好。算法和 GitHub 自己显示的比过，116 份文档的 3598 行，行数和格子数都一样。从 #1288 起，文档里用“文件::测试名”写的测试也查：追踪表和威胁模型拿它们作依据，测试改了名字，依据就找不到了。主干上 1396 处里有两处是旧的，已改好。只讲过去的进度页和验证报告不查。
- 检查没过时，一条命令说出是哪几步、为什么（#1337）：`tools/ci/failed_steps.py <运行> --log`。以前要把整份日志下载下来翻：每晚的 `devserver` 有十万行，两台服务器的记录都排在没过的那一步后面，手机上跑的测试连为什么没过都写在后面的步骤里。它按每一步的起止时间切开日志，只留看着像出错的几行、最后几行和 Flutter 说的原因；拿最近十六次没过的运行试过，说出来的 1 到 12 KB。每晚的测试和主干上的手机编译没过时，issue 里也直接写着是哪几步，不再只写哪个任务。
- 手机上的测试没过时，手机自己的日志也看得到（#1368）：以前它只在运行的附件里，开发线程的环境下载不了，App 在手机上出了什么错只能猜。现在印在运行记录里，安卓的由 `tools/ci/phone_log.py` 从九万多行里挑出和 App 有关的几千行；`tools/ci/failed_steps.py <运行> --log --phone` 只给没过之前那一分多钟的。手机编译和每晚的两项手机测试都这样，安装包在模拟器上没过时也这样。
- App 有没有告诉服务器用户读到哪里、正在输入、是不是在线，每次都看真的发出去了什么（#1342，R08-18、R07-18）：integration 流水线跑完核心库的测试和整个 App 的场景以后，从两台服务器的日志里找这几种请求（`tools/ci/app_requests.py`），Matrix SDK 自己发的也算。12 月 27 日晚上两个人在安卓模拟器上用整个 App 的那一次也看过：1316 个请求，一个也没有。同步不写明“不在线”，服务器就当作在线：WP3 让每次同步都写明（#1354）以后，App 有一次没写也算没过（#1358）。它当场找出一处：App 关着时，没有推送服务的手机自己保持的那条连接没有写，也补上了；Synapse 现在不看这一项，但是协议里不写就算在线。每晚整个 App 在安卓模拟器上对着真服务器跑的那一次也这样看（#1372），那里用的是安装包里的核心库。
- 上线那天填正式的名字，事先演练过一遍（#PRNUM，[上线清单](../launch.md)第 1 步）：用编的域名、服务器名和 App 标识，把全部检查和手机编译跑了一遍。App 有 32 条测试没过，核心库 3 条，服务器模块 3 条，官网 2 条，装好的服务器上推送网关的检查也没过，都不是产品的错：名字写死在测试里，24 张页面的样图上印着服务器名。最险的一处是演示数据：里面的官方服务器也写死着，那天重新生成样图，欢迎页会变成“连不上服务器”，不逐张看就发现不了。现在演示数据、模拟的核心和测试都从常量取名字，那天只改常量、重新生成。

0B 第一步（核心库底座）已合并的部分：

- Rust 工作区 `core/`（#4）：钉住 Rust 的版本，十二个 crate 的骨架，集中的依赖版本和静态检查规则，`clippy.toml` 禁止模块直接取时间和睡眠。验证原型放在工作区外，写法见 `core/spikes/README.md`。
- C2 的接口（#4）：`usir-types` 里每个接口一个文件，只有定义方开工必需的方法，其余写在各文件的文档注释里；声明了 0A 生成的 `constants` 和 `error_codes`。
- 四个基础假实现和两套一致性测试（#4）：`FakeMatrix`（附测试用的控制接口）、`MemoryArchive`、`LoopbackTransport`、`ManualClock`，另有 `SeededRng` 和几个平台接口的假实现。
- 自检代码（#4）：SQLCipher 存档、带密钥的 SDK 存储、WebRTC 数据通道的提议，由 `usir_ffi::selfcheck::run_selfcheck` 串起来，第二步在两个平台的模拟器上跑。
- 最小的 Matrix 封装（#134）：`usir_matrix::MatrixClient` 用 matrix-sdk 0.20.0 实现 `MatrixGateway` 和 `CryptoGateway`，连本地 Synapse 跑通 Matrix 一致性测试；开发登录的客户端 `usir_testkit::devlogin`。
- core 流水线：lint、test、deps（cargo-deny 和 `tools/ci/core_deps.py`）、Android 两种架构的交叉编译、连开发服务器的 devserver（现在是 integration 流水线）；mobile-build 的 ios-core 和主干上失败时建 issue 的 report。
- 架构决定记录 0006（提议）：三端编译的做法。

0B 第二步（App 底座）已合并的部分：

- 三端打包（#139）：`app/` 是只有 Android 和 iOS 的 Flutter 工程（Flutter 3.50.3），`app/rust_builder/` 用 cargokit 在打包时从源码编译核心库；`usir-ffi` 接入 flutter_rust_bridge 2.13.0，`tools/gen_ffi.sh` 生成两侧的绑定。mobile-build 的 ios-core 换成 android 和 ios 两个任务，编出安装包，在模拟器上跑核心库的自检。
- C1 的入口对象和 Mock 机制（#309）：`UsirApp`、它给出的九个子接口对象，以及从私聊和社群打开的 `Conversation`、`Community`，一个对象一个文件，另有长操作的任务对象；Mock 核心也是一个对象一个文件，实现生成的抽象类。
- 空壳 App（#309）：消息、社群、我的三个底部页面，每个功能目录自带中英文文案，“我的”页显示 `session_state`。场景测试对着 Mock 核心和本机版的核心库各跑一遍，截图比对用测试自带的字体。
- app 流水线（#309）：格式、静态检查、绑定和文案类与提交的一致、两种语言的文案一致、生成的 Dart 没有 Mock 拦不住的调用、测试字体包含全部文案的字、对着两种核心的测试和截图比对、Dart、CocoaPods 和 Gradle 依赖的许可证名单。
- 架构决定记录 0006 改为已采纳（#309），补上了 App 的打包。

## 下一步

集成值守（本线程）：

- 维护 `.github/workflows/`、`tools/`、`OWNERS.yaml` 和开发环境，按各包的请求加流水线和配置。
- 架构决定记录合并或者状态变了以后更新索引，用 `tools/ci/adr_numbers.py --index` 核对。
- 主干的 CI 和每晚的端到端测试失败时分诊，偶发的失败建 issue 给负责的包。
- 需求文档改了以后同步需求追踪表（`docs/trace/README.md` 的最后一节）；G1 和 G3 时用 `tools/ci/trace_table.py report --gate` 核对。
- 服务器的每一版都签名，正式发布之前做完（[wp1-login](../threat-models/wp1-login.md) 的 R32，安全评审在 #666 提的）：现在拿到仓库的人能改掉以后安装和升级的每一台服务器。做法是 [ADR 0022](../adr/0022-signed-server-releases.md)。安装脚本和模块核对的那一半归 WP1；集成值守这边做完了（#746、#755）。都合并以后请项目方生成密钥，公钥进 `contracts/constants.yaml` 的那个 PR 同时加一版。

0B 已完成，`usir-ffi` 和工具链等已移交 WP3 和 WP7，见“给 WP3 到 WP9 的交接说明（0B 第二步）”。界面的目录怎样分给 WP7 和 WP8，写在 `OWNERS.yaml` 里。

## 给 0B 的交接说明

- 开发服务器：`tools/dev/env.sh up`，地址 `http://127.0.0.1:8008`（第二台 `hs2.usir.test` 在 `8009`，两台互相联邦）。登录先 `POST /_usir/client/v1/auth/dev/login`（body 可以是 `{"localpart": "alice"}`，也可以为空），拿到 `login_token` 后用 matrix-sdk 的令牌登录（`m.login.token`）。服务器名是 `hs1.usir.test`，客户端直接用上面的地址，不需要服务器发现。冒烟测试 `tools/dev/smoke.py` 演示了完整的流程。
- 开发环境默认的限速放得很宽，测试可以连续登录、建房和发消息。`USIR_DEV_LIMITS=baseline tools/dev/env.sh up` 换成配置基线的限速。
- 生成的 Rust 常量在 `core/usir-types/src/constants.rs`，建 `usir-types` 时在 `lib.rs` 里声明 `pub mod constants;`。生成的 Dart 常量在 `app/lib/generated/usir_constants.g.dart`。这两个文件归 wp0，不要手改。
- `OWNERS.yaml`：建出 `usir-ffi` 的接口对象文件、`usir-testkit` 的各接口目录、`app/lib/features/` 下的功能目录时，把它们登记给各自的负责方（功能目录分属 WP7 和 WP8）。`core/` 的其余部分默认归 WP3，`app/` 默认归 WP7。
- 流水线：`.github/workflows/core.yml`、`app.yml`、`mobile-build.yml` 是留给 0B 的空壳。它们由 `ci.yml` 按 `tools/ci/pipelines.yaml` 的路径触发，作为可复用工作流被调用，所以文件里保留 `on: workflow_call`。
- `CONTRIBUTING.md` 末尾留了一处，写在测试里加载主机版核心库的做法。三端编译的问题和解决办法写成一份架构决定记录。

## 给 WP1 的交接说明

- `server/` 除 `server/deploy/dev/` 和目录服务 `server/directory/`（WP10）外归 WP1，包括 `common` 和 `usir_synapse_dev`。别的工作包要改 `common` 时提给 WP1。
- `usir_synapse_dev` 归 WP1。WP1 的 `auth` 用登录检查回调拒绝一切不是由它放行的登录，两者同时加载时，开发登录要在 `auth` 的放行记录里登记，否则会被拒绝。
- Synapse 模块的网页资源会挂到每一个 HTTP 监听端口上，包括联邦端口；哪些路径对外暴露由入口代理决定。
- 经 Synapse 回调拒绝请求时，客户端收到的 `errcode` 就是 `USIR_` 码，这依赖 Synapse 没有写进文档的行为。`tests/integration/` 按 `contracts/testvectors/errors/callback.json` 核对它，升级 Synapse 时这个测试必须通过。WP1 的集成测试另外核对过，1.167.0 的 `check_login_for_spam` 返回（错误码，字段）的元组同样生效。
- 配置基线的初版在 `server/deploy/dev/synapse/baseline.yaml`，这个文件已登记给 WP1。开发环境的 `UsirModule` 配置填了 `client_address_header` 和两个入口代理的 `trusted_proxies`（#10 之后）。入口代理的做法（只在 `/auth/` 和 `/_usir/public/` 上带 `X-Usir-Client-Address`，删掉所有转发头，不转发 `/_synapse/admin`）在 `server/deploy/dev/ingress/Caddyfile`，冒烟测试经回显的上游逐条检查，生产的代理配置可以照着写。
- 替身的接口见 `server/deploy/dev/README.md`。TURN 的共享密钥在 `server/deploy/dev/.local/turn_secret`，两台 coturn 和中继子包共用。中继凭据（#54 之后）：开发环境的 `UsirModule` 配置加了 `relay`，密钥由容器入口复制到 `/data/usir/turn_secret`，`uris` 是本机连这台服务器自己的 coturn 的地址（hs1 3478，hs2 3479，UDP 和 TCP），端口在 `common.yaml` 里写成 `@TURN_PORT@`、由容器入口换成 `USIR_TURN_PORT`。冒烟测试取两台服务器的凭据，在各自的 coturn 上分配中继，并在两个中继之间来回发一遍数据。
- 邮箱验证码（#27 之后）：开发环境的 `UsirModule` 配置加了 `auth.identity_key_path` 和 `auth.email`，验证码发到 Mailpit。两台服务器各有一把身份密钥，`env.sh up` 生成在 `.local/identity_key_hs1`、`.local/identity_key_hs2`，`env.sh reset` 连同数据一起删。冒烟测试在 hs1 上走一遍邮箱验证码的注册和登录（人机验证题由替身的 `POST /_fake/pow` 按接口约定解），也就覆盖了 `auth` 的表在 PostgreSQL 上的读写。可调数值按 WP1 的意见只改了一个：`auth.registrations_per_hour` 放宽到 1000，因为开发环境的请求都算在网关地址下；其他用模块的默认值。后台的登录（#50 之后）：`auth.admin_link_key_path` 指向每台服务器自己的后台链接密钥（`.local/admin_link_key_hs<N>`），`tools/dev/env.sh admin [hs1|hs2] <命令>` 在容器里运行后台的命令行，冒烟测试签一条链接、换会话、核对 Cookie 的属性和退出登录。

## 给 WP3 和 WP9 的交接说明（开启时）

- 推送：App 登记推送时带 `"format": "event_id_only"` 和 `"org.matrix.msc4076.disable_badge_count": true`，网关只收到事件编号、房间编号和优先级。但 Synapse 1.167.0 在读回执让未读的房间数变化时，会另发一条只带未读数的推送，公开和私有的读回执都会，不受这个标志约束。App 不发送任何读回执，网关才看不到未读数。开发环境的推送替身可以复现，见 `server/deploy/dev/README.md`。

## 交给 WP7 到 WP9 的事项

这一节原来叫“代管的工作包”。WP7、WP8 和 WP9 在 2026-12-23 开启，它们的文件和下面指向它们的 issue 都已经交给它们，`OWNERS.yaml` 的 `caretakers` 空了。

指向各包的约定变更 issue 都带 `contracts` 和包的标签，开工时先逐条对照，处理完就关，在 GitHub 上用 `is:issue is:open label:contracts label:wp7` 这样的条件就能列出。表里写了每一条要各包做什么，截至 2026-12-23；以后的新变更只看 issue，这里不再加。

| 工作包 | issue |
| --- | --- |
| WP7 | #16（#10 登录放行和人机验证）、#38（#27 邮箱验证码）、#59（#54 中继凭据）、#69（#64 二次验证和注销账号）、#128（#123 短信验证码）、#172（#165 密钥身份的冻结项）、#193（#181 链接和二维码的冻结项）、#227（#217 Google 和 Apple 登录）、#233（#229 密钥登录先按公钥找账号）、#262（#250 密钥身份格式按安全评审的修订：二次验证的签名、持有证明、版本码）、#281（#275 二次验证：密钥身份按 C7 的新格式签名，也可以用 Google 和 Apple）、#317（#304 私聊的服务器端规则：开发包能切换 `rooms` 和 `two_person` 两条规则，私聊规则的错误码）、#349（#328 恢复时带 `login_only` 只登录，查不到账号答 404、不去注册；更换密钥改交持有证明，接受后其他设备登出、进行中的接管取消）、#357（#351 中继每天的流量上限：凭据答 429 `USIR_RELAY_QUOTA_EXCEEDED`，App 按中继断了处理，到 `retry_in_ms` 之前不再要凭据、只能直连）、#415（#294 身份核对的做法，写在 `contracts/formats/identity.md`。界面上要做五件：“没有绑定”的密钥身份和已绑定的看得出区别，当面核对之前不能私聊和邀请，核对之后显示“没有绑定，已当面核对”；原因码 `unsupported_version` 时，App 不是最新版就提示“对方可能用了更新版本的 App，请更新；也可能有人动了手脚”，已经是最新版时按无效显示；提醒用户不要拿加密货币钱包的助记词当 U社 的身份；恢复时找不到账号，就请用户核对助记词和服务器，绝不跳去注册；更换密钥时，先请用户备份新的助记词并核对一遍，再往下做）、#450（#422 更换密钥、当面核对和链接的做法重新定过，界面上多四件：当面核对只收当面核对页面自己的扫码，迁移二维码只收迁移页面的；链接指向别的服务器时，先显示服务器名和账号，请用户确认再去联系；从提交更换之前到新声明发布出去不出示当面核对的二维码（#539 起从提交之前算起，提交了没有回音也一样），看对方时显示“对方正在更新”；重置一直做不成要告诉用户）、#469（#454 服务器名只认小写：手输的服务器名先转成小写再用，自己写正则核对的地方只收小写、匹配整个字符串）、#482（#476 登录保护口令，只有邮箱和手机号的账号会遇到。界面上要做三件：登录和注销账号时答 `USIR_AUTH_LOGIN_GUARD_REQUIRED` 就出一个输入框，输完接着原来的步骤，不用重新收验证码，答 `USIR_AUTH_LOGIN_GUARD_INVALID` 时写明还要等多久（`retry_in_ms`）；设置页能设置、更改和关掉口令，后两样先过一次二次验证，`wrong_attempts` 大于 0 时提醒用户：有人收得到他的验证码，只是不知道口令；“另一台设备正在登录”的提示旁边放一个“设一个口令”的入口，设了以后那边的登录随即结束）、#490（#478 被登出时分两种说法：`soft_logout` 为真是运营者让大家重新登录，请用户用原来的方式再登录一次，写明不要卸载 App，聊天记录还在手机上；否则是这台设备被移除，或者账号被接管、更换密钥、注销了。重新登录总是一台新设备，不能再用旧设备的加密密钥）、#500（#474 开始更换密钥之前，核心库说有更新版本的 App 留下的过渡秘密时，先告诉用户：更新 App 以后再更换，可以保住上一次更换之前的旧备份；用户不等也可以照常更换，那几份旧备份里的消息就取不回来了）、#548（#539 更换密钥的每一步对上了 C2 的方法，写在 `contracts/formats/identity.md` 的“更换密钥的做法”。取不回来的旧备份分两处告诉用户，里面的消息读不到了：第 2 步 `prepare_key_rotation` 的回答里，因为满了 8 项被去掉的，和当前的备份里找不到私钥的那一个；最后收尾时 `finish_key_rotation` 没有取回的那几个）、#557（#552 备份文件定稿。密钥文件就是只有身份的备份文件，另一种格式 `usir-identity-v1` 不要了，密码的规则和读法都一样。备份、换手机和注册这几页上先问什么、要写明什么，都在 `contracts/formats/backup.md` 的“密钥文件”“导出”和“先认出是谁写的”三节，最要紧的是三件：导出时写明文件和密码都不要给别人，知道密码的人能登录用户的账号；用文件里的种子登录之前先显示是哪个账号，提醒别人给的文件不要用来登录；认不出是本人写的文件不能导入，只能作为只读存档打开） |
| WP8 | #24（#20 社群事件）、#33（#28 目录、举报和治理）、#201（#187 上架资料的分类键）、#206（#203 发给群主和管理员的举报）、#242（#238 私聊事件：`org.usir.dm.ack` 加了必填的 `max_seq`，`gaps` 最多 64 个）、#318（#304 私聊的服务器端规则，同上）、#323（#312 申请结束的通知 `org.usir.community.application_closed`，也就是 #296 的做法：只认社群所在服务器的服务账号发来、自己申请过的空间的，早于当前这次申请的忽略；尽力送达，App 照旧显示申请的时间，允许撤回或者再申请）、#393（#389 社群的成员数和加入的社群数两项上限：预览多了 `max_members`，`member_count` 到了它就是满了；超限答 403 `USIR_COMMUNITY_LIMIT_EXCEEDED`；离开事件的 `org.usir.cause` 带 `error` 时是撤销加入，照错误码提示用户，不显示成被管理员或运营者移出）、#416（#294 私聊的对方记录加 `declaration_ts`，和 `chain_end` 同时出现；“没有绑定”的密钥身份不能私聊和邀请，界面见 WP7 的 #415）、#442（#436 和 WP10 的 #456 因为屏蔽而退出社群或私聊、或者被移出社群时，离开事件的 `org.usir.cause` 带 `USIR_GOVERNANCE_SERVER_BLOCKED` 或 `USIR_GOVERNANCE_COMMUNITY_BLOCKED`。界面说清楚是谁屏蔽了谁：以用户自己的名义发出的，是他自己的服务器屏蔽了对方；由社群的服务账号发出的，是社群的服务器屏蔽了他的服务器，见 [ADR 0004](../adr/0004-server-blocking.md) 第 8 条。社群的由 WP6 的核心库读出来，私聊的归 WP5）、#470（#454 服务器名只认小写：手输或粘贴的账号 ID 也先把服务器名转成小写）、#509（#503 入群问题可以取消：`org.usir.community.join_question` 的内容是 `{}` 就当作没有问题，社群预览里也不再有 `join_question`）、#563（#542 解散了的社群：手机收不到移出各频道的事件，看到空间里的解散标记就当频道都没有了，WP6 的核心库照这样给出“已解散”，手机上已有的内容还看得到；超过 7 天没有同步的看不到标记，社群预览这时答 410 `USIR_COMMUNITY_DISSOLVED`）、#575（#541 删除私聊的确认框写明手机上留着什么，对方正在更换身份密钥时提示“对方正在更新”，WP5 提的）；备份文件（#552）没有给 WP8 建 issue，会话页上有三件：备份里待发的消息先给用户看，由他决定再发；来自更换密钥之前的备份的消息，界面上看得出来，一律当作没有人担保是谁发的；只读存档里的会话不联网，不取图片、不做链接预览、不能发送 |
| WP9 | #173（#165 密钥身份的冻结项）、#194（#181 链接和二维码的冻结项）、#263（#250 同上；WP4 托转：`signing.md` 新加的嵌套最多 128 层也适用于安卓版本清单等 `android-release` 的签名对象）、#417（#294 身份核对的做法；签名对象的格式和测试向量不变）、#452（#422 App 要登记的链接：官网域名下 `/u`、`/c`、`/oidc` 的整段路径，和 `usir://` 的 `u`、`c`、`m`、`oidc` 四种，见 `contracts/formats/links.md`）、#471（#454 服务器名只认小写，同上）、#558（#552 备份文件经系统的文件选择器存取：注册时 App 要读回刚存下的密钥文件来核对，导入要把文件从头到尾读两遍，解密后的内容不写到磁盘上，所以选择器给的文件要能重新打开、边读边处理；默认的文件名不带账号 ID） |

加密记录的格式（#422、#455）给这三个包建的 #451、#460、#461 看过了：它们不读加密记录，对方记录里面的内容也没变，不受影响，已经关掉。更换密钥用的两个秘密（#474）给 WP9 建的 #501，记录密钥的交接（#521）给三个包建的 #532、#533、#534，更换密钥的步骤（#539）给 WP9 建的 #549 同样不受影响，也关掉了。

C1 里已经有签名和 Mock 的部分，WP7 和 WP8 开工时可以直接对着做，用法写在 `core/usir-ffi/src/api/` 各文件的注释里，不另开 issue：私聊列表、请求、拉黑名单和每个私聊的传送设置（`ChatsApi`，WP5 的 #396；#541 起多一种告警“对方正在更新”，没有要用户确认的，发起和接受私聊时遇到就请他过一会儿再试；删除私聊的确认框要写明，手机和它的备份文件里仍留着对方的账号 ID 和身份密钥），社群和目录（`CommunitiesApi`、`Community`、`DirectoryApi`，WP6 的 #377、#432 和 #516；批准和补交返回任务对象，能报进度、能停下；管理社群的改动等服务器确认，最长 20 秒，等不到时 App 提示还没确认；#551 起能凭用户的链接或二维码邀请，加密的社群里批准、邀请和补交之前先核对对方的加密身份，没有通过的五种情形各怎样提示，写在 `community.rs` 开头的“Who gets the earlier messages”里）。真实的核心库现在大多答 `Unsupported`。

C2 的改动同样不开 issue。和这三个包有关的是 WP3 的本地存档（#522，[ADR 0014](../adr/0014-local-archive.md)）：

- WP7 和 WP8：手机没有空间了（`USIR_ARCHIVE_STORAGE_FULL`）时，这一次什么也没写下，要告诉用户；密钥没了（`USIR_ARCHIVE_KEY_MISSING`）、文件坏了（`USIR_ARCHIVE_UNREADABLE`）和存档是更新的 App 写的（`USIR_ARCHIVE_TOO_NEW`）也要说清楚，不能显示成没有消息。会话列表每一行的最新一条按屏取，不要一次取完全部会话。
- WP9：`SecretStore` 要存得下 48 字节，手机第一次解锁之后就读得到，因为通知扩展也用它；存档的文件不参加系统的自动备份；测量 App 照 `core/usir-store/examples/archive_bench.rs` 的步骤做一页存档的测试，参考机型上的数值最晚在 G2 的真机走查里补上（[验证 08](../verification/08-local-archive.md)）。

另有三条不是约定变更的 issue，同样留给各包：

- #74 Android 上连 HTTPS 服务器之前要初始化证书校验（0B 提的）：WP9 的 #619 做好了，见 [ADR 0016](../adr/0016-android-certificate-checks.md)。
- #133 测量 App 的结果写成和 `mainland_probe.py` 一样的 JSON 行（验证 03）：WP9 的 #692 做好了不要账号的几步，和电脑上量的能一起汇总；要账号的几步（注册、中继的凭据、收发消息）只在电脑上测。
- #430 登记推送：推送网关（WP1 的 #420，[ADR 0012](../adr/0012-push-gateway.md)）之后，`contracts/events/push/pusher-data.schema.json` 要加 UnifiedPush 的 `endpoint`、`auth` 和 `events_only`，App 的配置要带网关的地址、VAPID 公钥和推送服务的名单，WP9。

WP3 到 WP6 已在 2026-12-16 开启，原来列在这里指向它们的 issue 交给了各包，包括不是约定变更的 #6（RUSTSEC-2026-0502，WP3 和 0B）和 #76（频道加入被拒时的重试，WP6）。

0B 的 #309 在 `OWNERS.yaml` 里把 `app/lib/features/messages/` 和 `communities/` 登记给 wp8，`app/lib/features/me/` 和 `app/.flutter-version` 登记给 wp7（`app/` 本来默认归 wp7），`app/licenses/` 和推送的接口对象（`core/usir-ffi/src/api/push.rs`、`app/lib/core_api/mock/mock_push.dart`）登记给 wp9。WP7 的 #600 又把 `app/test/features/messages/`、`communities/` 和演示数据里的三个文件登记给 wp8。

## 给 WP3 到 WP6 的交接说明（0B 第一步）

- 归属：`core/` 默认归 WP3；`usir-types` 的 `transport.rs`、`signaling.rs` 和 `usir-testkit` 的 `transport/`、`signaling/` 归 WP5，`identity.rs` 和 `identity/` 归 WP4；`core/Cargo.toml`、`core/deny.toml` 共写，各工作包只加自己的依赖和许可证例外，成员、静态检查和编译配置的改动先问 WP3；`usir-ffi/` 和工具链暂归 wp0，第二步完成后移交 WP3（#309 已移交）。C2 不冻结，改动由定义方合并，条件是全部使用方的测试在同一个 PR 里通过。
- 规则由 CI 把关：只有 `usir-matrix` 依赖 matrix-sdk、ruma 和 vodozemac；各模块之间只经 `usir-types`；只有一份 `libsqlite3-sys`；不依赖 ring、native-tls 和 openssl crate；模块取时间和睡眠一律经 `Clock`，测试用 `ManualClock`。
- 连开发服务器的测试：`tools/dev/env.sh up`，然后在 `core/` 里 `cargo test --workspace --features usir-matrix/devserver --test devserver`。一律用 `usir_testkit::devlogin::DevServer::login()` 新建的随机账号，因为开发环境的数据会留存。`DevServer::get_json` 可以直接读客户端 API，用来检查服务器上存的是什么。第二台服务器用 `DevServer::new("http://127.0.0.1:8009")`，联邦的测试由 WP3 加。
- 最小封装做了：令牌登录（带同一个登录结果里的 `device_id`，见 C3 的 `LoginResult`；`FakeMatrix` 和登录检查一样只认签发时的设备，开发登录不限设备，测试也照样带上）和恢复会话，一次一个同步、每个订阅者都收到同样的条目；加密的房间（默认加密）、邀请、加入、离开、状态事件、房间消息、房间账号数据；向指定设备发加密的设备间消息，查询设备；交叉签名是单独的一步，账号已有身份时什么也不做。事件内容一律是 JSON，接口上不出现 SDK 的类型。SDK 自己处理的 `m.*` 设备间消息和不加密的设备间消息不交给调用方。不发读回执和输入提示，原因见上面给 WP3 和 WP9 的交接说明。
- 还没做（WP3）：`usir-types/src/matrix.rs` 文档注释里的清单，其中最要紧的是按房间的密钥接收者规则，由 WP3 在第一阶段定接口并实现；另外是解密时对发送设备的信任要求（现在是 SDK 的默认值，也解密未签名设备的消息）、刷新令牌和令牌变化的通知、媒体。SDK 存储的连接池默认按 CPU 核数放大，通知扩展里要用 `SqliteStoreConfig::pool_max_size` 调小。
- 密钥只发给本人交叉签名过的设备（`KeyRecipients::CrossSignedDevices`），邀请时不交出以前消息的密钥。所以同一账号的第二台设备在被验证之前，发不出也收不到加密的内容，要靠 WP4 的设备验证解决。
- 扩充一致性测试：在 `usir-testkit/src/matrix/conformance.rs` 或 `archive/conformance.rs` 加一个 `async fn`，再把名字加进对应的宏。只有真实服务器才能检查的内容放进 `MatrixHarness` 的可选钩子，假实现的一侧不做。`FakeMatrix` 的测试控制接口：服务器擅自把账号加进房间、扣下某个成员的房间密钥、换掉一个账号的交叉签名身份、改动账号数据；它不模拟联邦，也还没有媒体。
- 验证原型放在 `core/spikes/wp<编号>/<名字>/`，自带工作区和锁文件，用路径依赖引用工作区里的 crate，写法见 `core/spikes/README.md`。

## 给 WP3 到 WP9 的交接说明（0B 第二步）

- 归属：`core/usir-ffi/`、`core/rust-toolchain.toml`、`app/flutter_rust_bridge.yaml` 和 Mock 核心的共用部分移交 WP3，`app/.flutter-version` 移交 WP7。C1 的接口对象（`core/usir-ffi/src/api/` 下一个对象一个文件）和它的 Mock（`app/lib/core_api/mock/mock_<对象>.dart`）归定义方：`auth`、`settings`、`diagnostics`、`conversation` 归 WP3，`chats` 归 WP5，`communities`、`community`、`directory` 归 WP6，`security`、`backup` 归 WP4，`push` 归 WP9。它们的测试（`app/test/mock_core/mock_<对象>*` 和 `app/test/host_core/<对象>_test.dart`）归同一方。`app/rust_builder/`、`app/android/`、`app/ios/`、`app/licenses/` 和 `app/lib/platform/` 归 WP9，`app/lib/features/messages/` 和 `communities/` 归 WP8，`app/` 的其余部分归 WP7。生成的绑定（`core/usir-ffi/src/frb_generated.rs`、`app/lib/core_api/generated/`）是共用的，改 C1 的工作包一并重新生成。
- C1 的写法：规则写在 `core/usir-ffi/src/api/mod.rs` 的开头，三条限制都是为了让 Mock 核心能代替真实的核心库。除了 `UsirApp::open` 和 `run_selfcheck`，不写自由函数和静态方法，CI 的 `tools/ci/app_checks.py ffi-calls` 检查生成的 Dart 有没有在别处直接调用核心库；接口对象都是 opaque 的，只从 `UsirApp` 或别的接口对象的方法拿到；数据类型是没有方法的结构体和枚举。`crate::api` 里也不要有 `#[derive(Default)]` 这类会变成 Dart 静态方法的东西，内部的部分放在 `api/` 外面，例如 `src/task.rs`。改完运行 `tools/gen_ffi.sh`，CI 用 `--check` 核对。
- 流是 `StreamSink<T>` 参数，先给当前值，再给每一次变化。列表按 C1 的 `Vec<Diff<T>>`，绑定里没有泛型，所以每个列表有自己的变化枚举，都是 `Reset`、`Insert`、`Update`、`Remove` 四种。长操作立即返回任务对象，带进度流、`cancel` 和 `wait`：没有结果值的用 `TaskHandle::start` 得到句柄和 `TaskReporter`，有结果值的在定义方的文件里另建一个有同样三个方法的对象。
- Mock：给 Rust 的接口对象加了方法，对应的 Mock 不补就编译不过，在同一个 PR 里用内存里的假数据补上。共用的工具在 `app/lib/core_api/mock/mock_support.dart`（`MockValue` 像真实核心库一样先推当前值、再推变化；`MockErrors` 是带核心库错误码的常见错误）和 `mock_task.dart`（`MockTaskHandle`，由测试推进度、结束任务）。对着 Mock 的测试先调用 `installThrowingCore()`，绕过 Mock 的调用会报出函数名。
- 文案：每个功能目录有自己的 ARB 文件，`l10n/<功能>_zh.arb` 是模板，另有 `_en`，改完运行 `tools/gen_l10n.sh`。新功能的文案类要加进 `lib/shell/usir_shell.dart` 的 `localizationsDelegates`。CI 检查两种语言的键一致，测试字体包含全部文案里的字，缺字时按 `app/test/fonts/README.md` 加。
- 截图比对：WP7 的 #593 起用 `app/test/support/page_goldens.dart` 的 `pageGolden`，一个页面一张图，怎样写见 `app/README.md` 的“写一个页面”。只在 Linux 上生成和比对，改了布局用 `--update-goldens` 重新生成，逐张看过再提交；CI 上比对失败时，不同的截图和差异图在产物 `golden-failures` 里。
- 宿主服务：`HostServices` 是打开时的一份数据，有数据和缓存目录、是否在前台和网络的种类；之后的变化由界面调用 `UsirApp` 的 `set_foreground` 和 `set_network` 推给核心库。外壳已经接上前后台的切换；网络在 WP9 的平台层接上之前一直是 `unknown`。核心库现在只把它们记下来，WP3 把它们转成 C2 的 `AppLifecycle` 和 `Connectivity`。
- 测试要对着两种核心：`app/test/scenarios/` 里的场景对着 Mock 核心和本机版的核心库各跑一遍，后者打 `host-core` 标签、用 `loadHostCore()`；`integration_test/smoke_test.dart` 在两个平台的模拟器上再跑一遍接 Mock 核心的。做法见 `CONTRIBUTING.md` 的“App 的界面测试”。
- 三端编译和打包：见架构决定记录 0006，包括 cargokit 的改动清单（代码里标了 `U社:`，升级时照着重做）、NDK 27.3.13750724、Android 只出 `android-arm64` 和 `android-x64`（构建命令都要带 `--target-platform`），以及升级 Flutter 和 flutter_rust_bridge 时要一起改的文件。mobile-build 在主干上合并后运行，失败时建 issue；PR 改了打包相关的文件时，合并前在自己的分支上手动触发一次。
- 当时的待办里，Android 连 HTTPS 服务器之前的初始化（#74）由 WP9 的 #619 做好了：核心库由 Kotlin 加载，证书由系统校验，见 [ADR 0016](../adr/0016-android-certificate-checks.md)。RUSTSEC-2026-0502（#6）在 2026-12-23 随 matrix-sdk 0.21.0 修好了，见上面。

## 已经达到的验收标准

G0 的六条要等 0A 和 0B 都完成。骨架这一段的交付物都有测试或检查为证：

- 常量：`tools/tests/test_gen_constants.py`，CI 的 contracts 流水线编译四种生成结果。
- 归属、分流、SPDX：`tools/tests/` 下的测试，CI 的 tools 流水线。
- 开发登录：`server/synapse-modules/tests/dev/` 的单元测试；CI 的 server 流水线拉起开发环境跑 `tools/dev/smoke.py`；手工确认过在非开发域名的服务器上 Synapse 拒绝加载这个模块。

0A 已合并的部分：

- 接口约定：`tools/ci/contracts.py validate` 和 `tools/ci/check_contracts_tools.sh`，CI 的 contracts 流水线；测试在 `tools/tests/test_contracts.py`。
- 测试向量：`tools/testvectors/generate.py --check`，`tools/tests/test_testvectors.py` 用 PyNaCl 和 OpenSSL 两种实现核对每个签名用例。
- 服务器底座：`server/synapse-modules/tests/` 的 331 个单元测试和 8 个集成测试（#3 的 CI 记录），开发环境的冒烟测试检查路由、启动和服务账号。
- 开发环境：`tools/dev/smoke.py` 检查两台服务器的登录、配置基线（不能公开房间、不能搜人、上传上限 100 MB、邀请带标记事件）、私聊模板的房间、推送不带未读数、经入口代理的联邦、入口代理不转发管理接口也不泄露客户端地址、两台 coturn 的凭据、模块签发的中继凭据和两个中继之间的数据、四种替身、邮箱验证码登录、后台的登录链接、经两台服务器的模块访问目录服务。CI 的 server 流水线在宽松和基线两种限速下各跑一遍；发消息的频率改由模块计数（#84）以后，宽松模式经 `common.yaml` 里只在这种模式下保留的一行关掉模块的计数。

0B 第一步：

- G0 第 3 条的 C2 部分：`cargo test --workspace` 通过，`FakeMatrix` 和 `MemoryArchive` 通过各自的一致性测试，`LoopbackTransport` 和 `ManualClock` 有单元测试（CI 的 core / test）。
- G0 第 4 条：core / devserver 连本地 Synapse 跑 Matrix 一致性测试，两个账号登录、同步、建立交叉签名，一方建加密的房间并邀请另一方，互发加密的房间消息和加密的设备间消息；房间消息从服务器取回时是 `m.room.encrypted` 且找不到明文，设备间消息在接收方同步之前在服务器上只有 `m.room.encrypted`。另有恢复会话、存储密钥和拒绝邀请三个测试。
- G0 第 2 条的 core 部分：core 流水线的六个任务都由 `ci.yml` 触发并汇总进 `summary`。Android 两种架构的冷编译在 CI 上约 2 到 3 分钟（运行器 4 核、15 GiB 内存，NDK 27.3.13750724）。
- G0 第 6 条的交叉编译：Android 两种架构每个 PR 都编；iOS 由 mobile-build 的 ios-core 在本分支上手动触发，真机和模拟器两个目标都编过（macOS 15.8 运行器、Xcode 16.4，冷编译分别 3 分 19 秒和 2 分 42 秒）。第一次触发时 GitHub 的 macOS 运行器容量不足，任务没排上，重新触发后通过。两边的 `usir-ffi` 还没有导出函数，链接器会丢掉用不到的代码，所以完整的链接要到第二步接上 C1 的导出函数和自检时才算验证过。

0B 第二步：

- G0 第 3 条的 C1 部分：`UsirApp` 和十一个接口对象编进 `usir-ffi`，`tools/gen_ffi.sh --check` 核对提交的 Dart 绑定和生成的一致，`tools/ci/app_checks.py ffi-calls` 确认生成的 Dart 只在 `UsirApp.open` 和自检里直接调用核心库（CI 的 app / analyze）；Mock 核心实现了全部生成的抽象类，否则编译不过。
- G0 第 5 条：场景“启动并切换三个底部页面”（`app/test/scenarios/three_tabs.dart`）对着 Mock 核心和本机编出的核心库各跑一遍（CI 的 app / test），断言“我的”页显示出 `session_state` 的第一份快照“未登录”和核心库报告的版本：Mock 核心报告 `mock`，真实的核心库报告 crate 的版本，测试确认两者不同。
- G0 第 6 条：Android 和 iOS 的安装包里有核心库，两个平台的模拟器上自检都通过：SQLCipher 写入读回、文件是密文，SDK 的存储带密钥打开并写入，WebRTC 生成数据通道的提议（#139 的 mobile-build；耗时、运行器的配置和自检的数据在 ADR 0006 的“影响”）。接 Mock 核心的冒烟测试在两个平台的模拟器上也通过（#309 的 mobile-build）。
- G0 第 2 条的 app 和 mobile-build 部分：app 流水线的 analyze、test、licenses 和 test font 四个任务由 `ci.yml` 触发并汇总进 `summary`；mobile-build 在主干上每次改动 `core/` 或 `app/` 后运行，失败时由 report 建一条 issue。

## 没有解决的问题

- Docker Hub 对匿名拉取限流，开发容器和别人共用出口地址，拉新镜像时可能要等。`env.sh up` 会重试，镜像拉过一次就不用再拉。
- 镜像里的系统包要等作者重做镜像才换得到，Synapse 的从发布起就没有重做过，要等它的下一个版本。
- macOS 运行器偶尔因为 GitHub 的容量不足排不上（“not acquired by Runner”）。mobile-build 会自己再排一次，还排不上时建 issue；等不及就在主干上手动触发，平台选 ios。
- flutter 工具在 iOS 模拟器上偶尔一直等不到 App 的 VM Service 地址（flutter/flutter#181771），`tools/ci/device-test.sh` 等 3 分钟后重来，最多三次；三次都卡住时任务失败，重新触发即可。上游修好以后去掉重试。

## 正在等什么

- 项目方在 GitHub 上给 `main` 开启分支保护：必过检查只选 `summary`（来源是 GitHub Actions），要求经过 PR 合并，不要求审批，不允许强推和删除。开发环境的代理不允许线程修改这项设置。开启之前，各线程照样只在 `summary` 通过后合并。这一项不阻塞开发，正式发布之前要开好：放代码包的工作流有权写仓库，只有分支保护拦得住它改 `main`（#755 的安全评审）。

## 需要的真实凭据

无。

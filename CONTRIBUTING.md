# 开发协作规范

U社首版由多条开发线程并行开发，每条线程负责一个工作包（WP0 到 WP10）。所有线程共用一个 GitHub 身份，所以分工靠本文的规则和 CI 的检查来保证。能自动检查的部分由 CI 强制执行。

开工前按顺序读：本文、[OWNERS.yaml](OWNERS.yaml)、`docs/status/` 下各工作包的进度页、开发计划里自己的工作包和相关的接口约定。产品规则以需求文档为准。开发计划“风险与待决事项”一节列出的细化、偏离和补充按计划执行；除此之外计划与需求文档有出入时，按需求文档做，并在仓库里提 issue 说明。

## 分支和 PR

| 事项 | 规则 |
| --- | --- |
| 分支 | 在 `wp<编号>/<主题>` 分支上开发，例如 `wp5/ack-frames`。开发环境指定了分支名（例如 `claude/...`）时用指定的分支。不保留长期的大分支 |
| 还没开 PR 的代码 | 每做完一个小阶段，或者额度快用完时，推到自己的分支上，当作备份，不用再往共享文件夹里放一份。没开 PR 的分支推上去不跑任何流水线，不用等检查；开了 PR 以后每推一次都重跑，所以攒到一起再推。仓库是公开的，推之前和开 PR 一样，先看一遍有没有密钥、令牌、账号和真实的个人信息 |
| PR 标题 | 约定式提交的格式，范围写工作包编号：`feat(wp5): 送达确认的汇总帧`。类型是 feat、fix、docs、test、refactor、perf、style、build、ci、chore、revert 之一。CI 按标题的范围判断 PR 属于哪个工作包；分支名是 `wpN/` 开头时必须与标题一致。合并方式是 squash，标题就是主干上的提交说明 |
| PR 说明 | 按模板填写，写清推进了哪一条验收标准。PR 要小 |
| 合并的前提 | 汇总检查 `summary` 通过。它是 `main` 唯一的必过检查 |
| 谁来合并 | 只改自己文件的 PR，检查通过后由开发线程自行合并。改到别人的文件时，打上 `cross-wp` 标签，在说明里写明对方是谁；检查通过，对方的线程看过、在 PR 里写下同意以后，由开 PR 的线程合并 |
| 改了标题之后 | 标题和标签在检查运行时实时读取。打标签、去标签会自动重跑；只改标题不会，要推一个新提交或重跑失败的任务 |

## 文件归属

每个文件归哪个工作包登记在 [OWNERS.yaml](OWNERS.yaml)。CI 按目标分支上的这份文件检查 PR 改动的每个路径，PR 自己对它的修改不影响本次检查。

- 规则从上到下排列，最后一条匹配的生效，与 GitHub 的 CODEOWNERS 相同。`dir/` 表示目录，`*` 不跨路径层级，`**` 跨层级。
- 负责方是 `wp0` 到 `wp10`，或者 `shared`。`shared` 的文件谁都可以改，例如 `contracts/CHANGELOG.md` 和锁文件。
- `caretakers` 列出还没有开启的工作包和代管它们文件的工作包。代管方改这些文件不算跨包。协调者开启一个工作包时，集成值守删掉对应的一行。现在全部开启了，这一项是空的。
- 负责的工作包决定目录里的结构，并负责解决合并冲突。其他工作包可以提小改动，结构性的改动先向负责方提出。
- 新建的文件按最近的规则归属。要在别人的目录里放自己的文件，先请负责方在 `OWNERS.yaml` 里登记。
- 几个工作包都要往里加东西的地方一律做成各写各的文件：`usir-ffi` 和 Mock 按接口对象分文件，存档的表按模块加前缀并自带升级脚本，`usir-core` 的装配用注册的方式，`usir-testkit` 里的假实现归实现真实版本的工作包，界面文案按功能目录分开。
- 查某个路径归谁：`python3 tools/ci/owners.py who <路径>`。

## 标签

| 标签 | 用途 |
| --- | --- |
| `wp0` … `wp10` | issue 和 PR 涉及的工作包。跨包协作时打上对方的标签 |
| `cross-wp` | PR 改到了别的工作包的文件，对方同意以后才合并 |
| `contracts` | PR 改动接口约定 |
| `security-review` | 登录、身份、加密、私聊协议和备份格式的改动 |
| `security-update` | 每天的检查开的 issue：用到的东西有了安全更新，或者可能有。集成值守先看有没有影响 |

## 接口约定

模块之间只通过 `contracts/` 下的接口约定（C3 到 C7）和核心库内部的接口（C1、C2）协作。

1. 初版：0A 写出 C3 到 C7 的文件，审核线程评审一次后合并；0B 写出 C1 的入口对象、数据模型和 C2 的接口。
2. 试用期：从初版合并到冻结之前，定义方自己合并对约定的改动。每个这样的 PR 打上 `contracts` 标签，在 `contracts/CHANGELOG.md` 里自己工作包的那张表最上面加一行，写明影响哪些使用方。CI 按 `OWNERS.yaml` 给每个使用方建一条 issue，提 PR 的线程再直接给使用方的线程发一条消息。别的工作包想改约定时，提 PR 或 issue 给定义方。
3. 冻结分两步。G1 冻结有长期后果的格式：账号 ID、密钥推导、签名的通用做法、身份声明和更换链、链接和二维码的写法、事件的类型名和命名空间、直连协议的握手。G2 之后冻结 C3 到 C7 的其余部分。冻结之后只允许向后兼容的增补；破坏兼容的改动要先写架构决定记录，经审核线程同意，并由定义方给出使用方的改动清单。
4. C1 和 C2 不冻结。改动由定义方合并，条件是全部使用方的测试在同一个 PR 里通过。

全局常量（命名空间、域名、包名的占位值）集中在 `contracts/constants.yaml`，错误码登记在 `contracts/errors/`，改它们也按接口约定的规则走。改完运行 `python3 tools/gen_constants.py`，把生成的 Rust、Python、Dart 和 TypeScript 文件一起提交。错误码的生成文件谁都可以重新生成，不算改别人的文件。

每个约定文件的使用方写在 `OWNERS.yaml` 那一条的 `consumers` 里。约定的改动合并到主干后，`contracts-notify` 流水线给每个使用方建一条 issue，打上 `contracts` 和使用方的标签。只有一种情况不建：squash 提交的说明里有一行 `Contracts-Notify: skip`，这只用于初版和纯粹的排版修改。

提 PR 之前在本地跑一遍 `python3 tools/ci/contracts.py validate`，它和 CI 做同样的检查。新加的约定文件要先在 `OWNERS.yaml` 里登记定义方和使用方，否则检查不通过。

## 提交、测试和生成的代码

- 提交说明用约定式提交的格式，范围写工作包编号，说明用中文。
- 新逻辑带单元测试，跨模块的行为带契约测试或端到端测试。验收标准里的每一条都要有自动化测试，确实只能人工验证的，在进度页里留下验证记录。
- 不允许用跳过或删除测试的办法让 CI 通过。
- 生成的代码不手改。Dart 绑定、OpenAPI 客户端、Protobuf 类型和全局常量都由生成器生成（`tools/` 里的脚本，直连帧的 Protobuf 类型是 `core/usir-dm/protogen`），统一的入口是 `tools/gen.sh`，CI 检查生成结果与提交的一致。新加生成器的工作包把它也接进 `tools/gen.sh`。改了接口签名的 PR 要一并提交重新生成的绑定，并保证 Mock 仍然能编译。
- 数据库的升级脚本（服务器模块和社群目录的 `migrations/`，手机存档的 `core/usir-store/src/schema/`）发布以后一个字也不改，要改就写下一个。装好的服务器和手机不会把旧脚本再跑一遍，改了，它们就和新装的不一样，而从空库开始的测试看不出来。CI 拿这些脚本和发布的标签比。
- `Cargo.lock` 和 `pubspec.lock` 冲突时不手工合并，在最新的主干上重新生成。依赖的版本集中写在工作区的根文件里。

## CI

提 PR 之前先跑 `tools/check.sh`：它按改动挑出 CI 会跑的流水线，在本机跑这些流水线的检查。

CI 没过时先跑 `python3 tools/ci/failed_steps.py <运行的编号> --log`：它说出哪几步没过、为什么，不用下载整份日志来翻。手机上的测试没过时再加 `--phone`，看那时手机自己的日志说了什么。集成值守每天跑一次 `python3 tools/ci/oncall.py`：主干和定时的运行通过没有，有没有还开着的安全更新、私下报告的漏洞，外面的人写了什么。

`.github/workflows/ci.yml` 是 PR 和主干的入口。`plan` 按 [tools/ci/pipelines.yaml](tools/ci/pipelines.yaml) 决定本次要跑哪几条流水线，`policy` 检查 PR 标题、文件归属、SPDX 许可标识、架构决定记录的编号、发布过的数据库脚本、文档之间的链接、文档里写的测试名和表格，各流水线是同目录下的可复用工作流，`summary` 等它们全部结束后给出唯一的结论。没有被触发的流水线算通过，所以 PR 不会停在等待状态。同一个 PR 有新的提交或改了标签时，还在跑的旧运行自动取消，它的 `summary` 记为“已取消”（cancelled），不是没通过，看最新的那次运行。

主干上一次跑一个、等一个，PR 接连合并时，GitHub 会丢掉中间那几次运行。所以主干上的运行不只看自己那次合并，而是看从上一次通过的提交以来的全部改动：最新一次通过，就说明到这里的主干都查过；没有通过时，后面的运行会把同样的检查再跑一遍，直到修好。

| 流水线 | 触发 | 内容 |
| --- | --- | --- |
| contracts | 改动 `contracts/`、生成的文件（常量和错误码、直连帧的 `core/usir-dm/src/frame/v1.rs`）、帧的生成器 `core/usir-dm/protogen/`，或相关的脚本 | `tools/ci/contracts.py validate` 的全部检查；`tools/gen.sh --check`：生成的常量、错误码、测试向量和直连帧的 Rust 类型与来源一致（帧的生成器用 `core/rust-toolchain.toml` 的工具链），常量和错误码在四种语言里能编译；PR 改了约定就要在 `CHANGELOG` 里加一行 |
| contracts-notify | 合并到主干且改动了 `contracts/` | 按 `OWNERS.yaml` 给每个使用方建一条 issue |
| server | 改动 `server/` 或 `tools/dev/`（开发环境从源码构建目录服务和后台的网页，安装脚本还构建官网，所以改动 `server/directory/` 和 `web/` 也算），或模块的测试读的接口约定：`contracts/http/`、`contracts/events/`、`contracts/testvectors/`，或在装好的服务器上跑的两个检查（`tests/e2e/wp1/` 的 `backup_restore.sh` 和 `push_gateway.sh`） | Synapse 模块的 ruff 和 pytest；拉起开发环境跑冒烟测试；在新的 Ubuntu 机器上跑一键安装脚本 `server/deploy/install.sh`，和运营者一样从签好名的发布装（密钥是这一次临时生成的，`tools/release/trial_release.py`），装好且自检全部通过，再升级到下一版，改过的、别人签的和更旧的都要被拒绝（`tools/release/check_upgrade.sh`）；然后在这台服务器上跑 WP1 的两个检查：备份、从备份恢复和升级（`backup_restore.sh`），打开推送网关、经它发推送再去掉（`push_gateway.sh`） |
| directory | 改动 `server/directory/`，或它编进去的常量和错误码、它读的签名测试向量 | 目录服务的 rustfmt、clippy 和连 PostgreSQL 的 cargo test；按 `server/directory/deny.toml` 跑 cargo-deny |
| core | 改动 `core/`，或它的测试对照的测试向量、接口约定和协议文档（逐个列在 `tools/ci/pipelines.yaml`），或 `app/licenses/` 和 `app/rust_builder/NOTICES` | rustfmt 和 clippy（含 `core/clippy.toml` 禁止的方法）；`cargo test`，含两套一致性测试；cargo-deny 和 `tools/ci/core_deps.py` 的依赖规则；App 的许可页上核心库的那一份和依赖一致（`app/licenses/notices.py --check`）；Android 的交叉编译，和只在 Android 上编译的代码（`core/usir-platform`）的 clippy。PR 里只编手机的架构，模拟器的那种（x86_64）等合并到主干再编 |
| integration | 改动 `core/`、Synapse 模块的代码（`server/synapse-modules/` 下的 `usir_synapse/` 和 `usir_synapse_dev/`）或开发环境（`tools/dev/`、`server/deploy/dev/`），或 App 对着它们走的场景：流水线跑的脚本和测试，连同它们引用的文件（`tools/ci/changes.py` 自己找出来，新加的不用登记） | 核心库连开发环境的测试（`core/*/tests/devserver.rs`）：Matrix 一致性测试和密文检查、中继、对着服务器运营者的私聊测试、跨两台服务器的社群。然后整个 App 用真实的核心库走两遍：一个人注册和使用，账号被暂停的人看得到原因（`tests/e2e/wp7/app.sh`），两个人在两台服务器上从注册走到私聊（`tests/e2e/wp8/app.sh`）。最后让一台服务器谁也不答，另一台上的成员在它的社群里照旧收发消息（`tests/e2e/wp6/owner_server_away.sh`）。都跑完了看两台服务器的日志：App 没有告诉它们用户读到哪里、正在输入或者在线（`tools/ci/app_requests.py`）。它们认的是模块的行为，所以只改模块也要跑 |
| app | 改动 `app/`，或它运行的脚本。只改 `core/` 时不跑：这里的测试都对着 Mock 核心 | 格式和静态检查；重新生成的文案类与提交的一致，两种语言的文案一致，生成的 Dart 里没有 Mock 拦不住的调用，文案里的字都在截图测试的字体里；组件测试、截图比对和场景测试 |
| bindings | 改动 `app/`、`core/`，或它运行的脚本 | App 和核心库合在一起：重新生成的绑定与提交的一致；场景测试对着本机编出的核心库再跑一遍（`app/test/host_core/`） |
| licenses | 改动 App 的依赖：`app/pubspec.lock`、`app/android/`、`app/rust_builder/`、iOS 的 Xcode 工程、Flutter 的版本，或许可证名单 `app/licenses/` | Dart、Swift 和 Gradle 依赖的许可证。安卓的商店版和官网版各查一遍：闭源的库只有商店版可以有，在 `app/licenses/gradle.yaml` 的 `closed` 一格里一个一个写上全名，官网版里有了就失败 |
| font | 改动截图测试的字体 `app/test/fonts/` 或做字体的 `tools/fonts/` | 从固定的 Ubuntu 软件包重新做字体，和提交的比对 |
| web | 改动 `web/`、`contracts/testvectors/links/`、`tests/e2e/wp10/browser/`，或官网的测试对照的文件（安装脚本、部署的说明、入口代理里官网的那一份） | 管理后台的网页（`web/admin/`）和官网（`web/site/`）各一个任务：先查 lockfile 里所有包的许可，再 `npm ci`（不运行安装脚本）、tsc 和 Biome、Vitest、构建。Node 的版本取各自的 `.nvmrc`。官网建好以后，在真的浏览器里跑 WP10 的 `tests/e2e/wp10/browser/site.mjs`（页面发出的请求、`/oidc` 的交还、`links/` 里网页的测试向量），不需要开发环境 |
| tools | 改动 `tools/`、`OWNERS.yaml`、`.github/`、需求追踪表 `docs/trace/`，或者 App、核心库、目录和网页的依赖（锁文件和 `app/licenses/`） | CI 脚本和生成器的测试，需求追踪表的格式检查，依赖里没有第三方的统计和崩溃上报，actionlint |
| release | 改动 `tools/release/`、它用的测试向量和常量、`server/deploy/install.sh`，或签好的清单 `server/deploy/signed-release.json` | 服务器的代码包谁来打都一样、不缺安装脚本用的文件；主干上签好的清单签名对、代码包就是那个提交打出来的，以前签过的每一版都认得它。项目方签名用的网页（`tools/release/sign.html`）在 Chrome 和 Firefox 里各走一遍：新建密钥、打开、签名，结果和测试向量一致，不发出任何请求 |
| mobile-build | 合并到主干且改动了 `core/` 或 `app/`，每晚，或手动触发 | 在 Android 模拟器和 iOS 模拟器上跑核心库的自检和接 Mock 核心的冒烟测试。Android 上还让系统各做一次云备份和换机迁移，核对带不走 App 的文件（`tests/e2e/wp9/android_backup.sh`），打开测量 App 量一遍（`app/integration_test/measure_test.dart`），把界面要用的手机功能走一遍（点链接、存取文件、验证机主、扫码、录音这些，`tests/e2e/wp9/android_system.sh`；iOS 模拟器上能试的少一些，`tests/e2e/wp9/ios_system.sh`），让核心库连七台证书有好有坏的 HTTPS 服务器（`tests/e2e/wp9/android_https.sh`），让官网版的 App 从旧的一版更新到新的一版（`tests/e2e/wp9/android_update.sh`）。安装包编得慢，只在每晚和手动触发时编，改了打包的 PR 合并前在自己的分支上手动触发一次：Android 两种架构的商店版、交给 Google Play 的 `.aab` 和 arm64 的官网版，核对里面有联网的权限和核心库按名字找的类，只有官网版带着更新自己的那一份（`app/android/check_release.sh`）；给测试者用的测量 App（附件 `measuring-app`，只有 arm64，签名是临时的）；这些安装包都在模拟器上打开一次，再用同样的编法跑一遍自检和 HTTPS 测试（`tests/e2e/wp9/android_release.sh`）；iOS 模拟器的包和不签名的真机构建，核对它只给 iPhone 用、向用户要的权限不多不少、核心库只有一份（`app/ios/check_release.py`），调用的函数里苹果点名的那几类都在隐私清单里写了原因（`app/ios/check_privacy.py`）。iPhone 怎样提醒新消息（`tests/e2e/wp9/ios_notice.sh`）、App 没有了以后留下什么（`tests/e2e/wp9/ios_storage.sh`）也只在这时候试。手动触发时 `ios` 填一个版本，例如 `15.5`，就在那一版的 iOS 上测，多花十分钟。主干上失败时建一条 issue |
| store-pictures | 手动触发 | 给两个商店截 App 的图：在安卓模拟器和 iPhone 模拟器上打开 App 自己的页面，中英文各六张，是运行的附件。提交新版本之前跑（[说明](docs/stores/README.md#截图图标和宣传图)） |
| building | 每月 5 日，或手动触发 | 照 [docs/building.md](docs/building.md) 的“安卓”一节，在一台什么都没装的 Ubuntu 24.04 容器里从取源码做到编出安装包（`tests/e2e/wp9/building.sh`），约 17 分钟。改了那一节的命令，合并前手动跑一次。编不成时建一条 issue |
| e2e-nightly | 每晚 | 开发环境的冒烟测试，然后在同一个环境里跑 `tests/e2e/` 下各工作包的套件（目前有 WP1 的登录架构、短信验证码、Google 和 Apple 登录以及私聊的服务器端规则，WP2 的社群服务、WP10 的举报、举报的转交、目录、治理、服务器的屏蔽和与别的 Matrix 服务器的互通；换成配置基线的限速后，WP1 的批量批准和 WP10 在浏览器里的管理后台、目录页、治理页、设置页和官网注销页检查；最后给每个接口发坏掉的请求，再让一台别的服务器发坏掉的事件，看服务器出不出内部错误）；整个任务约四十五分钟。另外几个任务并行，各用自己的机器：WP1 的 5000 人社群模拟（验证 14），约四十分钟；用一键安装脚本装一台服务器，在浏览器里打开它的后台；在两组全新的系统上各装两台服务器；把两台旧版的服务器升到现在的提交，一台是最新的版本号，一台每晚轮一版，升级前放上的东西都要还在；三部没有页面的手机在两台服务器上随机收发，断网、被杀掉、连不上服务器，最后比对每个人看到的，再从旧版的 App 更新到现在的，看原来的东西还在不在；整个 App 在安卓模拟器上对着真的服务器走一遍；在两版旧的安卓模拟器上（Android 7.0，App 支持的最旧的一版，内核也旧；Android 8 到 15 里每晚轮一版）跑核心库的自检、接 Mock 核心的冒烟测试、云备份和换机迁移（Android 10 起）、App 关着时的通知、测量 App 和界面要用的手机功能，再连那七台 HTTPS 服务器，让官网版的 App 更新自己；核心库的随机测试换新的序列各跑 3 万组（见下面）；36 组人在真的服务器上随便用社群，每组 300 步（见下面）。全部的套件见 [tests/e2e/README.md](tests/e2e/README.md)。失败或者到了时限时自动建一条 issue，由集成值守分诊 |
| server-release | 合并到主干，且加了一版服务器或放进了签好的清单；另外每天一次 | 把那一版的代码包放进 GitHub 的 Release，建一条 issue 等签名，过了一天还没有签就每天在那里提醒；签好的那一版去掉“预发布”。失败时建一条 issue。项目方还没有密钥时什么也不做。之后怎样签，见 [tools/release/README.md](tools/release/README.md) |
| app-release | 手动触发 | 编安卓的两种安装包（官网的 `.apk`，上传到 Google Play 的 `.aab`），在另一台机器上签名，写好更新清单，放上 GitHub 的发布页。签名的密钥在受保护的环境 `app-release` 里，每次都要项目方批准。默认只试一遍：任何分支都行，密钥当场做，什么都不发布。怎样发一版，见 [app/release/README.md](app/release/README.md) |
| measuring-app | 手动触发 | 编给测试者的测量 App（安卓），在另一台机器上签名，安装包放在那次运行的附件里。密钥是测试专用的，在受保护的环境 `app-testing` 里，每次都要项目方批准。默认只试一遍，密钥当场做。见 [app/release/README.md](app/release/README.md#给测试者的测量-app) |
| advisories | 每天，或手动触发 | 查主干用的东西有没有新的安全漏洞，查出来就建一条 issue 给集成值守和负责方。锁定的 Rust 依赖按 `core/deny.toml` 和 `server/directory/deny.toml` 查公告库，同一条还没关就不再建。服务器上跑的 Synapse、PostgreSQL、Caddy、HAProxy、coturn、Valkey 和 Sygnal，还有编 App 的 Rust 和 Flutter，用 `tools/ci/upstreams.py` 直接看它们的作者公布了什么；Rust 和 Flutter 的修正版不管和安全有没有关系都报，同一时间各只开一条。锁文件里的 npm 包和 Dart 包、`requirements*.txt` 里和 Synapse、Sygnal 两个镜像里的 Python 包，还有 Gradle 放进安卓安装包的库，用 `tools/ci/advisories.py` 查 GitHub 的公告库，每个锁文件或镜像各建一条，安卓的库合成一条。服务器用的镜像，作者用同一个标签重做过、里面的系统包换新了的，由 `tools/ci/rebuilt_images.py` 说出是哪几个包，同一时间只开一条，服务器的下一版顺手换上。后面这三种 issue 带标签 `security-update`，不受影响时写明理由关掉，同一条更新或公告不会再提醒 |

`.github/workflows/` 归集成值守。其他线程要改流水线时提给集成值守，不直接改。第三方的 Action 一律按提交的 SHA 固定版本。

在 CI 里起开发环境或装服务器的任务（server 的 devserver 和 install、integration、e2e-nightly），拉镜像之前先跑 `tools/dev/ci-docker-mirror.sh`。GitHub 的运行器自带 Docker Hub 的凭据，Docker Hub 拒绝它们时所有拉取都失败（`incorrect username or password`，接着是 `toomanyrequests: too many failed login attempts`）。这个脚本让运行器的 Docker 退出 Docker Hub 的登录（运行器的用户和 root 都退出，因为安装脚本经 sudo 用 Docker）、匿名拉取，并先经 Google 的 Docker Hub 镜像站 `mirror.gcr.io` 拉。镜像都按摘要固定，内容一样；镜像站没有的照旧从 Docker Hub 拉。新加这样的任务也照做。

Maven Central 有时嫌 GitHub 的运行器问得太多，回答 `429 Too Many Requests`，缓存里还没有的库就下载不到，安卓编不过。所以运行 Gradle 的任务（mobile-build 的 android、licenses、e2e-nightly 的 app 和 older-android）先放好 `tools/ci/maven-mirror.init.gradle`：Gradle 先向谷歌的镜像要，镜像没有的照旧向 Maven Central 要。它只用在流水线里，不写进 App 的 Gradle 文件，因为国内连不上谷歌的地址。新加这样的任务也照做。

编 Rust 的任务从缓存里最新的一份开始，里面只有第三方的库（`tools/ci/prune_cargo_target.py`）。只有主干写缓存，而且只在编了缓存里没有的库时才存下一份：全部缓存一共只能放 10 GB，存得勤了，会把别的挤掉。安卓编译时 Gradle 下载的库也这样存（`tools/ci/gradle-downloads.sh`）。手机编译有测试失败时也存，不然直到下一次通过，每一轮都要重新编、重新下载。

核心库里有几条随机测试（proptest，`usir-dm` 的 `random::…` 和 `--test delivery`、`usir-community` 的 `random::…`）：随便做一串事情，看最后对不对。core 流水线里给了固定的种子，每个 PR 跑的都是同样的序列，不会因为抽到新的情形，在不相干的 PR 上失败；新的序列每晚跑，多一两百倍（e2e-nightly 的 `random` 任务）。每晚失败的，不管多少次才有一次，都是真的缺陷：日志末尾有最短的那一串和一行 `cc …`，把这一行写进 proptest 在那里说的文件（`…/proptest-regressions/….txt`），再跑那一条测试，马上就重现。改了这几个包，想先多跑一些：`PROPTEST_CASES=5000 cargo test -p usir-dm --test engine random::`。

另外五条随机测试不用 proptest，前四条的名字都以 `whatever_happens` 开头。三条是 WP4 的，在 `usir-security` 和 `usir-core` 里：一个账号，或者聊着天的两个人，几年里换手机、换密钥、重新设置加密，随时断网、关掉 App，之后该在的都在。一条是 WP3 的，`usir-core` 的 `whatever_happens_each_message_goes_once`：往频道里发消息，网断了、服务器没有回音、App 被关掉、管理员删掉了一条，最后每条正好发出去一次。第五条也是 WP4 的，`usir-testkit` 的 `nothing_from_before_a_rotation_is_used_on_a_random_walk`：更换密钥，几部手机一起做，做到一半又换，服务器还一直说假话，以前的密钥都不会再用上。每个 PR 跑同样的几段，新的同样由每晚的 `random` 任务跑。没过的时候，日志里最后一段经过就是没过的那一段，写着 `seed <数>`，再跑它一次：`WALK_FROM=<数> WALKS=1 STEPS=18 cargo test -p usir-core --lib whatever_happens_the_two_can_talk -- --nocapture`（`usir-security` 的两条不用写 `STEPS`；第五条没过时不说是哪一段，写 `WALKS=1000` 一千段一千段地找，六万段也只要几分钟）。要赶上某个时刻才出的错，多跑几次才会再出现。

社群服务也有一条：七个人在一台真的 Synapse 上随便加入、退出、任免、改频道，服务器中途还会被杀掉，每次停下来都要和他们最后的决定一样（`server/synapse-modules/tests/community/wp2_people.py`）。server 流水线每个 PR 跑同样的 60 步，新的人每晚来（e2e-nightly 的 `people` 任务）。没过时日志里写着种子、最后的 60 行经过，和哪里跟决定的不一样。有几件事是同一刻做的，所以用同一个种子再跑，不一定每次都碰得上：在 `server/synapse-modules` 里把 `python tests/community/wp2_people.py --seed <种子> --steps 300` 多跑几遍，交给 WP2。

编社群目录的镜像要一分半钟，所以 integration 和 server 的 devserver 把编好的存进缓存（`USIR_DEV_DIRECTORY_IMAGE`，见 `tools/dev/env.sh`）。缓存的名字由编它用到的每一个文件算出来，改了哪一个都重新编；只有主干写这份缓存，每晚的测试照旧从源码编。以后编这个镜像要多用一个文件，`server/directory/Dockerfile.dockerignore` 和两个工作流里的名单一起改，漏了 `tools/tests/test_ci_workflow.py` 会报。

服务容器（`services:`）在任何步骤之前就由运行器带着它自己的凭据拉取，上面的脚本管不到，所以直接写镜像站的地址：`mirror.gcr.io/library/<镜像>:<标签>@sha256:<摘要>`，摘要和 Docker Hub 上的一样（例如 `directory.yml` 的 PostgreSQL）。

一部分运行器的 TCP 443 从开机起就被平台自己的程序 `outbound-proxy` 占着（#120），而安装脚本要独占这个端口。所以用 `server/deploy/install.sh` 装服务器的任务（server 的 install、e2e-nightly 的 installed 和 upgrade）先跑 `tools/ci/own-network.sh`：它在运行器上隔出一个网络命名空间 `usir`，里面的端口全空着，再把 Docker 搬进去，`network_mode: host` 的容器用的就是这个网络。安装脚本，以及要和服务器“在同一台机器上”的检查，都用 `sudo nsenter --net=/run/netns/usir <命令>` 运行；`docker` 命令在哪里都能用。新加这样的任务也照做。

## 跨包协作

- 需要别的工作包配合时，在仓库里建 issue，打上对方工作包的标签，并直接给对方的线程发一条消息。进度页不用来传递跨包的事情。
- 每次开工先处理指向自己的 issue。
- 被别人卡住时不停工，先用假实现继续：核心库用 `usir-testkit`，界面用 Mock 核心，HTTP 接口用按 OpenAPI 生成的模拟服务器。
- 对别的工作包有影响的决定，写一份架构决定记录放在 `docs/adr/`。索引 `docs/adr/README.md` 归集成值守，记录合并以后由集成值守加进去。

## 进度页

每个工作包维护 `docs/status/wp<编号>.md`：做到哪一步、下一步做什么、已经达到的验收标准、没有解决的问题、正在等什么。每次合并 PR 之后更新。线程中断后重新开启时，从进度页接续。停下来等待之前，写明在等什么、等到什么条件可以继续。

一个阶段算完成，要同时满足五点：代码已合入主干，CI 通过，本阶段的验收标准有测试或记录为证，相关的文档已更新，进度页已更新。

## 技术验证、协议文档和威胁模型

- 每项技术验证写一份报告放在 `docs/verification/`，文件名以验证项的两位编号开头，例如 `08-local-archive.md`。报告写明做法、数据、结论和复现命令。结论只有两种：通过，或者改用需求文档写明的备选方案。
- 第一阶段的验证原型可以放在 `core/spikes/wp<编号>/` 下直接调用 SDK，G1 时删除或并入正式模块。
- 自研协议在实现的同时写公开文档，放在 `docs/protocol/`，文件名以 `wp<编号>-` 开头。
- WP1、WP4、WP5 在第一阶段各写一份威胁模型，WP6 随后补一份社群的，WP9 补官网版 App 自己更新的，WP10 在第四阶段补网页后台、治理、目录和官网的，放在 `docs/threat-models/`，文件名以 `wp<编号>-` 开头。
- `docs/trace/` 的需求追踪表把需求文档的每一条对应到工作包和测试。各工作包在第一阶段填自己牵头的行的测试一栏，G1 和 G3 各核对一次。格式、范围的取值和检查脚本 `tools/ci/trace_table.py` 的用法见 [docs/trace/README.md](docs/trace/README.md)。

## 安全、隐私和凭据

- 登录、身份、加密、私聊协议和备份格式的 PR 打上 `security-review` 标签。
- 日志里不出现消息内容、密钥、令牌、IP 地址、手机号和邮箱。首版不接入第三方的统计分析和崩溃上报服务。测试数据不使用真实的个人信息。
- 仓库里不放任何密钥、令牌和账号。外部服务一律先接替身。需要真实凭据时写在进度页里，由项目方放进 GitHub 的受保护环境，每次使用要项目方批准，并且只对 `main` 和发布标签开放。

## 许可

- 每个源文件开头带 `SPDX-License-Identifier: AGPL-3.0-only`。CI 检查新增和改动的文件，JSON 和 Markdown 这类不能写注释或不是源码的文件除外。
- App 和核心库只依赖宽松许可（Apache-2.0、MIT、BSD 这类）的第三方代码，外加按文件生效的 MPL-2.0。CI 检查 Rust、Dart、Gradle 和 Swift 四类依赖，出现 GPL、AGPL 或 LGPL 的第三方代码时直接失败。闭源的组件只允许出现在 Android 的商店版里。
- App 的许可页要列出用到的第三方代码。核心库的那一份在 `app/rust_builder/NOTICES`：加了、去掉了核心库的依赖，或者依赖换了许可，运行 `python3 app/licenses/notices.py` 重新生成，和 `Cargo.lock` 一起提交。只升级版本多半不用。
- 不阅读、不参考、不复制 Element X、Element 安卓版和其他采用 GPL 类许可的 Matrix 客户端的源码。

## 语言

代码里的标识符和注释用英文，仓库文档和提交说明用中文。给用户看的文案全部放在文案文件里，按功能目录分开，中英文各一份。核心库和服务器不返回给用户看的文案，只返回错误码和参数。

## 要先问项目方的事

改动需求文档写明的产品行为、放弃某一条验收标准、引入新的外部服务，都先在自己的线程里问项目方。纯技术的实现细节自行决定，对别的工作包有影响的写成架构决定记录。

## 本地开发环境

见 [README.md](README.md) 的“快速开始”和“开发容器的实测结论”。开发登录接口只在开发环境里存在，测试用它建新账号、登录，不用走一遍注册。

## App 的界面测试

C1 的写法和三条限制写在 `core/usir-ffi/src/api/mod.rs` 的开头。改了 `core/usir-ffi/src/api/` 之后运行 `tools/gen_ffi.sh`，改了某个功能目录的 ARB 文件之后运行 `tools/gen_l10n.sh`，生成结果和改动一起提交。给 Rust 的接口对象加了方法，`app/lib/core_api/mock/` 里对应的 Mock 不补就编译不过，在同一个 PR 里补上，用内存里的假数据实现。

```sh
(cd core && cargo build -p usir-ffi)      # 本机版的核心库，在 core/target/debug/
cd app
flutter test -j 4 --exclude-tags host-core # 对着 Mock 核心；-j 写处理器的个数，不写只用一半
flutter test test/host_core                # 对着本机版的核心库
```

- 接口对象自己的测试跟它的 Mock 归同一个工作包：对着 Mock 的叫 `app/test/mock_core/mock_<对象>_test.dart`（多写几个时在 `<对象>` 后面加词），对着真实核心库的叫 `app/test/host_core/<对象>_test.dart`。照这样起名，改 C1 的 PR 就不用打 `cross-wp`。界面的测试、场景、截图和 `support/` 归 App 的工作包。
- 对着 Mock 核心的测试在 `setUpAll` 里调用 `installThrowingCore()`。它给核心库装一个对任何调用都抛错的桩，绕过 Mock 的调用会在测试里报出函数名。
- 对着真实核心库的测试放在 `app/test/host_core/`，打上 `@Tags(['host-core'])`，在 `setUpAll` 里调用 `loadHostCore()`。它显式打开 `core/target/debug/` 下的动态库，因为生成的代码默认去 `rust/target/release/` 找；环境变量 `USIR_FFI_LIBRARY` 可以指定别的文件。
- `testWidgets` 跑在假的时钟里，真实核心库返回的 Future 和 Stream 不会自己完成。打开核心库放在 `tester.runAsync` 里，等界面变化用 `pumpUntilFound`，它在两帧之间让真实的时间走一会儿。辅助函数都在 `app/test/support/core_harness.dart`。
- `app/test/scenarios/` 里的场景对着 Mock 核心和真实核心库各跑一遍，`integration_test/smoke_test.dart` 再在两个平台的模拟器上跑接 Mock 核心的那一遍，防止两者越走越远。新场景按同样的办法写，两边都调用它。
- `integration_test/` 里的两个测试不要同时在同一个 `app/` 目录里跑。Flutter 把这一次要编的是哪一个写进 `build/` 下的一个文件，文件名是固定的，后写的盖掉先写的，结果两边跑的是同一个测试，还都显示通过。要同时跑，就各用一份目录，像 `.github/workflows/integration.yml` 那样。`test/` 里的测试不受影响。
- 截图比对用 `app/test/support/page_goldens.dart`：`pageGolden` 把一个页面按中英文 × 浅色深色画进一张图，放在测试文件旁边的 `goldens/`，同时检查点按的大小、读屏的名称、文字的对比度，以及小屏幕加两倍字号时有没有溢出。测试放在和页面对应的目录，例如 `app/test/features/me/`；怎样写见 `app/README.md` 的“写一个页面”。文字用测试自带的字体画（`app/test/fonts/`，说明见那里的 README），只在 Linux 上生成和比对，因为别的系统画出来略有不同。改了页面就在 Linux 上对那个测试文件运行 `flutter test --update-goldens`，逐张看过新截图再提交。CI 上比对失败时，不同的截图和差异图在产物 `golden-failures` 里。
- `app/test/checks/` 读 `app/lib/` 的源码：界面里不能有写死的文字，不能访问网络，`app/lib/design/` 不引用别的目录，新加的直接依赖要在那里写明理由。

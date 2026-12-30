# tools

脚本和代码生成，归集成值守。依赖装在 `pip install -r tools/requirements.txt`，测试是 `python3 -m pytest -q tools/tests`。`release/` 的测试另要一个浏览器：`pip install -r tools/release/requirements.txt`，`python3 -m pytest -q tools/release`。

发布用的流水线 `server-release` 和 `app-release` 只装 `release/requirements-locked.txt`：版本和 `requirements.txt` 的一样，每个包写明是哪一个文件（哈希），它们自己要用的包也在里面。升级 `requirements.txt` 时两份一起改，有测试核对。

| 路径 | 用途 |
| --- | --- |
| `check.sh` | 提 PR 之前的本地检查：按改动挑出 CI 会跑的流水线，在本机跑它们的检查；也可以点名流水线或 `--all` |
| `gen.sh` | 重新生成全部生成的代码，`--check` 只检查是否过期；新的生成器都接到这里 |
| `gen_constants.py` | 从 `contracts/constants.yaml` 生成 Rust、Python、Dart 和 TypeScript 的常量；`--check` 只检查，`--release` 查还有没有占位值 |
| `gen_ffi.sh` | 用 flutter_rust_bridge 2.13.0 从 `core/usir-ffi/src/api/` 生成 C1 的绑定：`core/usir-ffi/src/frb_generated.rs` 和 `app/lib/core_api/generated/`，补上许可标识并格式化 |
| `gen_l10n.sh` | 按功能目录生成 App 的文案类：`app/lib/features/<功能>/l10n/` 里的中文和英文 ARB 文件，各生成一个 `<功能>Localizations` |
| `ci/app_checks.py` | App 的三项检查：`ffi-calls` 确认生成的 Dart 只在 Mock 拦得住的地方调用核心库，`l10n` 确认每个功能的中英文文案条目和占位符一致，`host-core` 确认要用核心库的测试都在 `app/test/host_core/`，CI 只在那里找它们 |
| `ci/app_licenses.py` | App 第三方依赖的许可证：`dart` 读 pub 缓存里的许可证全文，`swift` 和 `gradle` 对照 `app/licenses/` 的名单；GPL、LGPL、AGPL 和认不出的都失败。名单里 `closed` 一格的库是闭源的，只有商店版可以有（`gradle --store`），官网版里有了就失败 |
| `fonts/golden_font.py` | App 截图测试用的字体：从固定版本和校验值的 Ubuntu 软件包 fonts-noto-cjk 取出 Noto Sans CJK SC，做出子集（`app/test/fonts/`），检查提交的字体与之一致、文案里的字都在字体里 |
| `ci/owners.py` | `OWNERS.yaml` 的校验（`validate`）、查归属（`who <路径>`）和 PR 的归属检查（`check`） |
| `ci/changes.py` | 按 `ci/pipelines.yaml` 决定一次改动要跑哪几条流水线；`--paths` 读路径清单，`--list` 逐行输出，给 `check.sh` 用 |
| `ci/failed_steps.py` | GitHub 上的一次运行里哪几步没过：给运行的编号或网址。加 `--log` 还说为什么：每一步看着像出错的几行和最后几行，Flutter 的测试连同它说的原因，不用自己翻十万行的日志。手机上的测试没过时，加 `--phone` 看手机自己的日志里没过之前那一分多钟。每晚的测试和手机编译没过时，issue 里的清单也是它写的 |
| `ci/oncall.py` | 集成值守每天看一遍 GitHub：主干最新的检查和手机编译，定时的运行都开始了没有、通过没有，主干上没过的是哪几步，还开着的安全更新、私下报告的漏洞、流水线开的 issue，外面的人写的。给小时数看得更早，比如 `72` |
| `ci/spdx.py` | 检查源文件开头的 SPDX 许可标识 |
| `ci/doc_links.py` | 文档之间的链接指到的文件和标题都要在，用“文件::测试名”写的测试也要在（只讲过去的进度页和验证报告不查测试名）；别的网站的链接不查，官网的页面（`web/site/content/`）由官网自己的测试查 |
| `ci/doc_tables.py` | 文档里的表格在 GitHub 上看得全：每一行都在表格里（空行会把表格断开），格子不比表头多（多出来的不显示，多半是文字里的竖线没有写成 `\|`） |
| `ci/upstreams.py` | 服务器上跑的 Synapse、Caddy 等程序，还有编 App 的 Rust 和 Flutter，它们的作者有没有公布我们还没有的安全更新或修正版；`check` 去问，不带参数只列出钉了哪些版本 |
| `ci/rebuilt_images.py` | 服务器用的镜像，作者有没有用同一个标签重做过，里面换了哪几个系统包：我们按摘要钉着，不换摘要就一直是旧的。每天查一次，发布服务器的一版之前也跑一次 |
| `ci/advisories.py` | 锁文件里的 npm、Dart 和 Python 包，Synapse 和 Sygnal 镜像里的 Python 包，Gradle 放进安卓安装包的库（`check --gradle`），GitHub 的公告库里有没有它们的安全公告；用法同上 |
| `ci/trace_table.py` | 需求追踪表 `docs/trace/` 的格式检查（`validate`）和按牵头工作包的统计（`report`，闸口时加 `--gate g1` 或 `--gate g3`） |
| `ci/pathmatch.py` | 上面几个脚本共用的路径模式 |
| `ci/install-flutter.sh` | CI 装 `app/.flutter-version` 的 Flutter，按写死的 SHA-256 核对下载的包 |
| `ci/cargo_test.py` | 和 `cargo test` 一样，但是几个测试程序同时跑；连开发服务器的测试用它，`cd core && ../tools/ci/cargo_test.py 2 --workspace --features usir-matrix/devserver --test devserver` |
| `ci/app_requests.py` | App 有没有告诉服务器用户读到哪里、正在输入、是不是在线（R08-18、R07-18），每次同步有没有写明“不在线”：看开发环境里两台服务器的日志，核心库和整个 App 的测试跑完以后，里面有它们发过的几千个请求。看的是真的发出去了什么，Matrix SDK 自己发的也算 |
| `ci/prune_cargo_target.py` | CI 存 Rust 的编译结果之前，清掉以后用不上的：我们自己的代码，锁文件里已经没有的旧版本；再说出这次有没有编了缓存里没有的库，有才存 |
| `ci/android-emulator.sh` | CI 在 Linux 运行器上开 KVM，启动和关闭无界面的 Android 模拟器；关之前列出这段时间里谁卡住过、谁闪退过；有测试没过时（`log`）印出模拟器最后说了什么、手机的日志里和 App 有关的几千行 |
| `ci/phone_log.py` | 从安卓手机的日志里挑出和 App 有关的：App 的进程自己写的、别人写到它名字的、谁崩溃了。25 分钟的测试有九万多行，挑完剩几千行 |
| `ci/maven-mirror.init.gradle` | CI 里的 Gradle 先向谷歌的镜像要 Maven Central 上的库；工作流把它放进 `~/.gradle/init.d/` |
| `ci/gradle-dependencies.sh` | Gradle 往两种安卓安装包里各放哪些库、哪一版，写成它自己打印的那种树，给 `ci/app_licenses.py` 和 `ci/advisories.py` 读 |
| `ci/gradle-downloads.sh` | CI 存 Gradle 下载的库之前，说出这次有没有下载缓存里没有的，有才存；再去掉不该存的锁和压缩包 |
| `release/` | 发布的签名：项目方用的网页 `sign.html`（存在自己的电脑上打开，不联网），服务器代码包的 `server_package.py`，从加一版到签好的 `server_release.py`，测试安装和升级用的 `trial_release.py` 和 `check_upgrade.sh`。谁做什么见 [release/README.md](release/README.md) |
| `dev/env.sh` | 本地开发环境：`up`、`down`、`reset`、`ps`、`logs`、`smoke`、`ca` |
| `dev/stale.py` | `env.sh up` 用它找出启动以后文件又变过的服务，重启它们 |
| `dev/smoke.py` | 开发环境的冒烟测试，只用标准库 |
| `dev/stun.py` | 冒烟测试用的最小 TURN 客户端：用 TURN REST 凭据分配并释放中继 |
| `dev/probe.sh` | 实测开发容器里 Docker 和容器网络能做什么，结论写在根目录的 README |

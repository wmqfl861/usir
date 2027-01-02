# 0006 三端编译：aws-lc、一份 SQLCipher、各平台的 libcrypto，以及 App 的打包

- 状态：已采纳（“影响”里 Android 校验证书的做法改由 [0016](0016-android-certificate-checks.md) 决定）
- 日期：2026-12-16
- 提出方：wp0
- 影响的工作包：wp3、wp4、wp5、wp7、wp9

## 背景

核心库要编到 Android（`aarch64-linux-android`，模拟器用的 `x86_64-linux-android`）、iOS（真机 `aarch64-apple-ios` 和模拟器 `aarch64-apple-ios-sim`）和 Linux（开发、CI 和 `flutter test` 加载的主机版）。三样带 C 代码的依赖决定了编译的难度：TLS 和 WebRTC 用的密码库、SQLCipher、WebRTC 本身。

约束：

- `libsqlite3-sys` 声明了 `links = "sqlite3"`，一个工作区里只能有一份。matrix-sdk 0.20.0 的存储用 `rusqlite` 0.41，本地存档只能用同一份。
- 只用宽松许可的依赖，不引入 GPL 类的代码（`CONTRIBUTING.md`）。
- 一套密码库，避免同一个进程里有两套 TLS 实现，也少一套要交叉编译的 C 代码。

## 决定

1. TLS 和 WebRTC 一律用 aws-lc-rs。matrix-sdk 开 `rustls-aws-lc-rs`，webrtc 0.21.4 关掉默认特性、开 `crypto-aws-lc-rs`，`usir_core::platform::install_tls_provider` 在启动时把 aws-lc-rs 装成 rustls 的默认提供者（同一进程里重复安装时忽略返回值）。`core/deny.toml` 禁止 `ring`、`native-tls` 和 `openssl` 三个 crate，禁止 `aws-lc-sys` 的 `bindgen`、`all-bindings` 和 `fips` 三个特性：用它自带的预生成绑定，编译时不需要 clang 和 cmake 以外的工具。
2. SQLite 只有一份：`rusqlite` 的 `bundled-sqlcipher`，版本和 matrix-sdk 用的一样（现在是 0.43，里面是 SQLCipher 4.20.0、SQLite 3.54.1），SDK 的三个存储和本地存档都是 SQLCipher 库。打开时用调用方给的 32 字节随机密钥，不用口令，避免每个库每次打开都做 20 万轮 PBKDF2。
3. SQLCipher 的密码实现按平台选：Linux 链接系统的 libcrypto（`libssl-dev`）；Android 上从源码静态编译 OpenSSL（`bundled-sqlcipher-vendored-openssl`），这个特性只在 `usir-ffi/Cargo.toml` 里按 `target_os = "android"` 打开，Cargo 的特性是累加的，不用改 `usir-store`；iOS 用系统的 CommonCrypto，这是 SQLCipher 在苹果平台上的默认做法。
4. 编译环境：Android 用运行器自带的 NDK（实测 27.3.13750724），`tools/ci/android-env.sh` 按目标设好编译器、归档工具和链接器，最低 API 24；App 的 `android/app/build.gradle.kts` 写死同一个 NDK，不用 Flutter 默认的 28.2.13676358，核心流水线的交叉编译和打包用的是同一套编译器。iOS 在 macOS 26 运行器上用它默认的 Xcode（26.6），原来是 macOS 15 和 Xcode 16.4：苹果从 2026 年 4 月 28 日起[只收用 Xcode 26 和 iOS 26 的 SDK 编的 App](https://developer.apple.com/news/upcoming-requirements?id=07242025a)，2026-12-24 换。编译输出的缓存按 Xcode 的版本分开，里面的 C 库是用它的 SDK 编的。`IPHONEOS_DEPLOYMENT_TARGET` 是 15.0，这是 Flutter 3.50 的最低版本。
5. `usir-ffi` 的自检把三样都走一遍：SQLCipher 库写入并读回、确认文件是密文；SDK 的存储带密钥打开并写入；WebRTC 生成数据通道的提议。报告带核心库的版本和每一项的耗时。App 的集成测试 `app/integration_test/selfcheck_test.dart` 在 Android 模拟器（API 35，google_apis，x86_64，运行器开 KVM）和 iOS 模拟器上调用它。App 打开核心库一律经过 `app/lib/core_api/library.dart` 的 `loadCoreLibrary()`：iOS 上的静态库链接进 `UsirCore.framework`（ADR 0023），生成的代码默认去找的 `usir_ffi.framework` 并不存在，所以在 iOS 上打开这个框架；别的平台用生成的代码默认的位置。
6. App 的打包：Flutter 3.50.3（Dart 3.14.3）写在 `app/.flutter-version`，CI 用 `tools/ci/install-flutter.sh` 从 Google 的发布桶下载并核对写死的 SHA-256。绑定用 flutter_rust_bridge 2.13.0，Rust 的 crate、Dart 的包和代码生成器三者版本相同，代码生成器要的 cargo-expand 固定为 1.0.130；`tools/gen_ffi.sh` 生成两侧的绑定，结果提交进仓库。`usir-ffi` 同时产出动态库（Android、Linux）和静态库（iOS）。Android 出 arm64-v8a 和 x86_64 两种；iOS 出真机和 Apple 芯片模拟器两种，不编 x86_64 的模拟器。
7. 核心库在 Gradle 和 Xcode 打包时由 cargokit 从源码编译：Android 上经过 `app/rust_builder/` 这个 Flutter 插件，iOS 上由 App 的 Xcode 工程里的目标 `UsirCore`（`app/ios/UsirCore/`）来调用，不经过插件，也不用 CocoaPods（见“理由”）。cargokit 在 `app/rust_builder/cargokit/`，拷自 flutter_rust_bridge 2.13.0 的模板，有下面几处改动，代码里都标了 `U社:`，升级时照着重做：
   - 工具链读工作区的 `rust-toolchain.toml`，原来固定用 `rustup run stable`；`rustup toolchain list` 里以版本号命名的工具链也算已安装，原来只认 stable、beta、nightly。
   - 编译输出放进工作区自己的 `core/target`（用 `cargo metadata` 取），原来放在 Gradle 和 Xcode 的临时目录里，`flutter clean` 就没了，CI 也缓存不到。
   - 库文件名按 `[lib] name` 或把包名里的 `-` 换成 `_`，原来直接用包名，`usir-ffi` 会找不到 `libusir_ffi.so`，打出的安装包里没有核心库。
   - Android 的 debug 构建不再另外编 32 位的 `android-x86`；只接受 `android-arm64` 和 `android-x64`，所有构建命令都带 `--target-platform`。这项检查放在编译核心库的任务里，IDE 同步和 `dependencies` 这类不编译的 Gradle 任务照常可用。
   - `build_pod.sh` 不再把整个编译环境（`env`）打印进构建日志；它由我们自己的 Xcode 目标运行，不是由一个 pod，所以按工程的目录找核心库，编好的静态库放进目标的临时目录，也不用再骗 Xcode 每次都运行它。
   - Android 上可以带 Cargo 的特性编译（`cargokit { features = … }`），官网版的 App 用它（ADR 0032）。
   - Gradle 的一半（`gradle/plugin.gradle`）只用安卓 Gradle 插件（AGP）公开的接口 `androidComponents`：编好的库放在 AGP 指定的目录里，由它收进安装包。原来用的 `applicationVariants`，[AGP 10 里没有了](https://developer.android.com/build/releases/gradle-plugin-roadmap)，Flutter 以后的版本也会在那之前就不让用；原来还要按名字找到 AGP 的任务，让它排在后面。
   - 编译用的小工具 `build_tool` 只用 `cargokit/runner/pubspec.lock` 里写明版本和哈希的 Dart 包，对不上就停下。原来只写死了直接用的那些，它们再用到的包每次取最新的，而这个工具编出来的库直接进安装包。
   - 去掉了只给 Linux、Windows 和 macOS 桌面用的 CMake 脚本和 Windows 的启动脚本；拷入的文件补上上游的许可证标识 `MIT OR Apache-2.0`。
8. CI 上的模拟器：Android 的模拟器由 `tools/ci/android-emulator.sh` 启动，等到开机完成，最多 10 分钟，模拟器退出或超时就打印它的日志并失败。iOS 用和所选 Xcode 的模拟器 SDK 同一版本的系统（`tools/ci/ios_simulator.py`）：Xcode 16.4 配 iOS 26 的模拟器时，测试一直卡住到任务超时。flutter 工具在 iOS 模拟器上偶尔一直等不到 App 的 VM Service 地址（flutter/flutter#181771），`tools/ci/device-test.sh` 等 3 分钟还没等到就结束这一次、关掉 App 重来，最多三次。每一步都有超时，模拟器上的测试日志在任务日志里摘出要点，失败时整份作为产物保存。

## 理由

- matrix-sdk 和 webrtc 都支持 aws-lc-rs，统一之后进程里只有一套 TLS 实现。ring 只要被任何一个 crate 打开，rustls 就可能改用它，所以由 cargo-deny 和 `tools/ci/core_deps.py`（所有目标平台上 `cargo tree -i ring` 为空）一起把关。
- iOS 上不用 CocoaPods（2026-12-24 改）：它的公共目录从 2026-12-02 起[只能读、不再更新](https://blog.cocoapods.org/CocoaPods-Specs-Repo/)，Flutter 改用 Swift Package Manager，[对 CocoaPods 只做维护](https://docs.flutter.dev/packages-and-plugins/swift-package-manager/for-plugin-authors)，插件里只剩核心库还是 pod，每次编译都提醒以后会当作错误。Swift 的包不能在编译时运行 cargo，要用就得先编好一份二进制放进仓库或网上，所以核心库做成 App 工程里的一个目标。编 App 从此不用装 CocoaPods，第三方的 Swift 包和别的依赖一样要查许可。静态库要的系统框架写在目标的 `OTHER_LDFLAGS` 里，清单由 mobile-build 的 ios 任务用 `--print native-static-libs` 核对。
- 手机系统自带的 SQLite 没有 SQLCipher，只能自己编；和 SDK 共用一份是 `links` 的硬性要求。
- Android 的 NDK 不提供可链接的 libcrypto。静态编译 OpenSSL 多了 perl 和 make 两个编译依赖，换来不依赖系统库。没有选 SQLCipher 自带的其他密码实现，因为 `libsqlite3-sys` 没有对应的特性，要自己维护编译脚本。

## 影响

- 加依赖时不能引入 ring、native-tls 或 openssl crate，否则 deps 任务失败；新的 C 依赖要在 core 流水线的 android 任务和 mobile-build 的 iOS 任务里都编过。
- Android 的冷编译在 CI 的 4 核运行器上约 2 到 3 分钟；本地交叉编译要装 NDK、perl 和 make。
- mobile-build 的实测（2026-12-17，#139 分支上的第一次全部通过）：android 任务 26 分钟，运行器是 Ubuntu 24.04、4 核、15 GiB 内存，模拟器约 30 秒开机，自检连同 debug 构建 6 分 39 秒，两种发布包 16 分 31 秒，`libusir_ffi.so` 是 42 MB（arm64-v8a）和 48 MB（x86_64），各 LOAD 段都按 16 KB 对齐；ios 任务 49 分钟，运行器是 macOS 15.8、Apple 芯片 3 核、7 GiB 内存、Xcode 16.4，模拟器是 iPhone 16（iOS 18.5），自检连同构建 14 分 29 秒（其中一次是 3 分钟后的重试），模拟器包 3 分 09 秒，不签名的真机构建 25 分 32 秒。自检的三项（SQLCipher、SDK 的存储、WebRTC 的提议）在 Android 模拟器上是 6、65、27 毫秒，在 iOS 模拟器上是 27、358、161 毫秒；SQLCipher 的密码实现分别是 OpenSSL 和 CommonCrypto，和第 3 条一致。mobile-build 只在合并到主干后运行，改了打包的 PR 合并前在自己的分支上手动触发一次。2026-12-24 起，合并以后只跑模拟器上的测试，两个平台都是二十多分钟；安装包每晚编一次，手动触发时也编。没有做成“打包的文件变了就编”：主干上一次只跑一个，一轮盖住好几次合并，按之前三天的合并推算，七次里有一次改到打包，就有四成的轮次要连安装包一起编，大家都跟着等。
- SQLCipher 的版本跟着 matrix-sdk 走，所以它有了安全公告，要等 matrix-sdk 换了 rusqlite 才修得了。RUSTSEC-2026-0502（SQLCipher 4.19.0，打开别人伪造的数据库和 `-wal` 文件时可能读到没有初始化的内存）就在 `deny.toml` 里当例外列着，到 2026-12-23 升级 matrix-sdk 0.21.0 才去掉（issue #6）。所以只打开 App 自己在私有目录里建的数据库，不打开别人提供的 SQLite 文件，修好以后也一样。
- Android 上 reqwest 用 `rustls-platform-verifier` 按系统的证书库校验证书。它要在原生层用 JNI 初始化（`rustls_platform_verifier::android::init_with_env`），还要把它的 Android 组件（crate `rustls-platform-verifier-android` 带的本地 Maven 仓库）加进 Gradle 依赖，否则第一次校验证书时出错，连不上 HTTPS 的服务器。自检不联网，不受影响；在 Android 上第一次连真实服务器之前由 WP9 和 WP3 解决，见 #74。
- 改 C1 接口（`core/usir-ffi/src/api/`）的 PR 要用 `tools/gen_ffi.sh` 重新生成绑定并一起提交。升级 Flutter 要同时改 `app/.flutter-version` 和 `tools/ci/install-flutter.sh` 里的校验值；升级 flutter_rust_bridge 要同时改 `core/Cargo.toml`、`app/pubspec.yaml` 和 `tools/gen_ffi.sh`，并重新生成。

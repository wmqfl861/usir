# 0006 三端编译：aws-lc、一份 SQLCipher、各平台的 libcrypto，以及 App 的打包

- 状态：提议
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
2. SQLite 只有一份：`rusqlite` 0.41 的 `bundled-sqlcipher`（SQLCipher 4.19.0），SDK 的四个存储和本地存档都是 SQLCipher 库。打开时用调用方给的 32 字节随机密钥，不用口令，避免每个库每次打开都做 20 万轮 PBKDF2。
3. SQLCipher 的密码实现按平台选：Linux 链接系统的 libcrypto（`libssl-dev`）；Android 上从源码静态编译 OpenSSL（`bundled-sqlcipher-vendored-openssl`），这个特性只在 `usir-ffi/Cargo.toml` 里按 `target_os = "android"` 打开，Cargo 的特性是累加的，不用改 `usir-store`；iOS 用系统的 CommonCrypto，这是 SQLCipher 在苹果平台上的默认做法。
4. 编译环境：Android 用运行器自带的 NDK（实测 27.3.13750724），`tools/ci/android-env.sh` 按目标设好编译器、归档工具和链接器，最低 API 24；App 的 `android/app/build.gradle.kts` 写死同一个 NDK，不用 Flutter 默认的 28.2.13676358，核心流水线的交叉编译和打包用的是同一套编译器。iOS 在 macOS 15 运行器上用 Xcode，`IPHONEOS_DEPLOYMENT_TARGET` 是 15.0，这是 Flutter 3.50 的最低版本。
5. `usir-ffi` 的自检把三样都走一遍：SQLCipher 库写入并读回、确认文件是密文；SDK 的存储带密钥打开并写入；WebRTC 生成数据通道的提议。报告带核心库的版本和每一项的耗时。App 的集成测试 `app/integration_test/selfcheck_test.dart` 在 Android 模拟器（API 35，google_apis，x86_64，运行器开 KVM）和 iOS 模拟器上调用它。
6. App 的打包：Flutter 3.50.3（Dart 3.14.3）写在 `app/.flutter-version`，CI 用 `tools/ci/install-flutter.sh` 从 Google 的发布桶下载并核对写死的 SHA-256。绑定用 flutter_rust_bridge 2.13.0，Rust 的 crate、Dart 的包和代码生成器三者版本相同，代码生成器要的 cargo-expand 固定为 1.0.130；`tools/gen_ffi.sh` 生成两侧的绑定，结果提交进仓库。`usir-ffi` 同时产出动态库（Android、Linux）和静态库（iOS）。Android 出 arm64-v8a 和 x86_64 两种；iOS 出真机和 Apple 芯片模拟器两种，不编 x86_64 的模拟器。
7. 核心库由 `app/rust_builder/` 这个插件在 Gradle 和 Xcode 打包时用 cargokit 从源码编译。cargokit 拷自 flutter_rust_bridge 2.13.0 的模板，有下面几处改动，代码里都标了 `U社:`，升级时照着重做：
   - 工具链读工作区的 `rust-toolchain.toml`，原来固定用 `rustup run stable`；`rustup toolchain list` 里以版本号命名的工具链也算已安装，原来只认 stable、beta、nightly。
   - 编译输出放进工作区自己的 `core/target`（用 `cargo metadata` 取），原来放在 Gradle 和 Xcode 的临时目录里，`flutter clean` 就没了，CI 也缓存不到。
   - 库文件名按 `[lib] name` 或把包名里的 `-` 换成 `_`，原来直接用包名，`usir-ffi` 会找不到 `libusir_ffi.so`，打出的安装包里没有核心库。
   - Android 的 debug 构建不再另外编 32 位的 `android-x86`；只接受 `android-arm64` 和 `android-x64`，所有构建命令都带 `--target-platform`。这项检查放在编译核心库的任务里，IDE 同步和 `dependencies` 这类不编译的 Gradle 任务照常可用。
   - `build_pod.sh` 不再把整个编译环境（`env`）打印进构建日志。
   - iOS 的 podspec 补上静态库要的系统框架，清单由 mobile-build 的 ios 任务用 `--print native-static-libs` 核对。
   - 去掉了只给 Linux、Windows 和 macOS 桌面用的 CMake 脚本和 Windows 的启动脚本；拷入的文件补上上游的许可证标识 `MIT OR Apache-2.0`。

## 理由

- matrix-sdk 和 webrtc 都支持 aws-lc-rs，统一之后进程里只有一套 TLS 实现。ring 只要被任何一个 crate 打开，rustls 就可能改用它，所以由 cargo-deny 和 `tools/ci/core_deps.py`（所有目标平台上 `cargo tree -i ring` 为空）一起把关。
- 手机系统自带的 SQLite 没有 SQLCipher，只能自己编；和 SDK 共用一份是 `links` 的硬性要求。
- Android 的 NDK 不提供可链接的 libcrypto。静态编译 OpenSSL 多了 perl 和 make 两个编译依赖，换来不依赖系统库。没有选 SQLCipher 自带的其他密码实现，因为 `libsqlite3-sys` 没有对应的特性，要自己维护编译脚本。

## 影响

- 加依赖时不能引入 ring、native-tls 或 openssl crate，否则 deps 任务失败；新的 C 依赖要在 core 流水线的 android 任务和 mobile-build 的 iOS 任务里都编过。
- Android 的冷编译在 CI 的 4 核运行器上约 2 到 3 分钟；本地交叉编译要装 NDK、perl 和 make。
- SQLCipher 的版本跟着 matrix-sdk 走。现在的 `sqlcipher-src` 419.0.6 有一条安全公告 RUSTSEC-2026-0502，修复要 `libsqlite3-sys` 0.40，在 `deny.toml` 里暂时列为例外，跟进见 issue #6。在那之前只打开 App 自己在私有目录里建的数据库，不打开别人提供的 SQLite 文件。
- Android 上 reqwest 用 `rustls-platform-verifier` 按系统的证书库校验证书。它要在原生层用 JNI 初始化（`rustls_platform_verifier::android::init_with_env`），还要把它的 Android 组件（crate `rustls-platform-verifier-android` 带的本地 Maven 仓库）加进 Gradle 依赖，否则第一次校验证书时出错，连不上 HTTPS 的服务器。自检不联网，不受影响；在 Android 上第一次连真实服务器之前由 WP9 和 WP3 解决，见 #74。
- 改 C1 接口（`core/usir-ffi/src/api/`）的 PR 要用 `tools/gen_ffi.sh` 重新生成绑定并一起提交。升级 Flutter 要同时改 `app/.flutter-version` 和 `tools/ci/install-flutter.sh` 里的校验值；升级 flutter_rust_bridge 要同时改 `core/Cargo.toml`、`app/pubspec.yaml` 和 `tools/gen_ffi.sh`，并重新生成。
- 状态是“提议”：mobile-build 在 Android 模拟器和 iOS 模拟器上跑完自检、把编译耗时和运行器的配置写进来之后，改为“已采纳”。

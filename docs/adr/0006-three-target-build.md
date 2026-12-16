# 0006 核心库在三端的编译：aws-lc、一份 SQLCipher、各平台的 libcrypto

- 状态：提议
- 日期：2026-12-16
- 提出方：wp0
- 影响的工作包：wp3、wp4、wp5、wp9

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
4. 编译环境：Android 用运行器自带的 NDK（实测 27.3.13750724），`tools/ci/android-env.sh` 按目标设好编译器、归档工具和链接器，最低 API 24；iOS 在 macOS 15 运行器上用 Xcode，`IPHONEOS_DEPLOYMENT_TARGET` 是 13.0。
5. `usir-ffi` 的自检把三样都走一遍：SQLCipher 库写入并读回、确认文件是密文；SDK 的存储带密钥打开并写入；WebRTC 生成数据通道的提议。

## 理由

- matrix-sdk 和 webrtc 都支持 aws-lc-rs，统一之后进程里只有一套 TLS 实现。ring 只要被任何一个 crate 打开，rustls 就可能改用它，所以由 cargo-deny 和 `tools/ci/core_deps.py`（所有目标平台上 `cargo tree -i ring` 为空）一起把关。
- 手机系统自带的 SQLite 没有 SQLCipher，只能自己编；和 SDK 共用一份是 `links` 的硬性要求。
- Android 的 NDK 不提供可链接的 libcrypto。静态编译 OpenSSL 多了 perl 和 make 两个编译依赖，换来不依赖系统库。没有选 SQLCipher 自带的其他密码实现，因为 `libsqlite3-sys` 没有对应的特性，要自己维护编译脚本。

## 影响

- 加依赖时不能引入 ring、native-tls 或 openssl crate，否则 deps 任务失败；新的 C 依赖要在 core 流水线的 android 任务和 mobile-build 的 iOS 任务里都编过。
- Android 的冷编译在 CI 的 4 核运行器上约 2 到 3 分钟；本地交叉编译要装 NDK、perl 和 make。
- SQLCipher 的版本跟着 matrix-sdk 走。现在的 `sqlcipher-src` 419.0.6 有一条安全公告 RUSTSEC-2026-0502，修复要 `libsqlite3-sys` 0.40，在 `deny.toml` 里暂时列为例外，跟进见 issue #6。在那之前只打开 App 自己在私有目录里建的数据库，不打开别人提供的 SQLite 文件。
- 状态是“提议”：0B 第二步在 Android 模拟器和 iOS 模拟器上跑完自检，并把 cargokit 的改动写进来之后，改为“已采纳”。

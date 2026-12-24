# usir_rust_builder

把核心库 `core/usir-ffi` 编进 App 的 Flutter 插件。Gradle 和 Xcode 打包时由 cargokit 从源码编译：Android 按 Flutter 要的架构（arm64-v8a、x86_64）编出 `libusir_ffi.so`，iOS 编出静态库 `libusir_ffi.a`，链接进框架 `UsirCore.framework`，只留下外面按名字找的函数（`ios/UsirCore.exports`）和它们用到的代码。归 WP9。

Android 上还有一小段 Kotlin（`android/src/main/kotlin/`），做法和理由见 `docs/adr/0016-android-certificate-checks.md`：

- `org.usir.core.CoreLibrary` 加载核心库，把应用的 `Context` 交给它。插件在 Flutter 引擎启动时调用；不经过 Flutter 使用核心库的原生代码（例如后台服务）要自己先调用 `CoreLibrary.load(context)`，否则核心库打不开。
- `org.rustls.platformverifier.CertificateVerifier` 让核心库按系统的规则校验服务器的证书，由核心库经 JNI 按名字调用。
- `org.usir.core.Notices` 读推送说的那条消息，不经过 Flutter，App 没有打开也能用（`docs/adr/0023-notification-extension.md`）。
- `android/consumer-rules.pro` 让发布包保留这几个名字。

iOS 上分成两个 pod（`ios/`），因为通知扩展也要用核心库，但是用不着 Flutter，内存也很紧：

- `UsirCore`：核心库，加上 App 和通知扩展共用的 Swift（`Core/`）：数据放在哪里，读推送说的那条消息。框架只在 App 里放一份，扩展用的也是它。
- `usir_rust_builder`：Flutter 的插件，依赖 `UsirCore`，告诉 Dart 数据目录在哪里（`Classes/`）。

`NOTICES` 是核心库用到的第三方代码的许可，Flutter 自己把它收进 App 的许可页。里面有各个 Rust 组件，SQLCipher、OpenSSL 和 AWS-LC，Rust 的标准库，和安卓那一半用到的库。由 `app/licenses/notices.py` 按 `core/Cargo.lock` 生成，不手改；核心库的依赖有增减时重新生成，CI 会核对。

`cargokit/` 是从 flutter_rust_bridge 2.13.0 的模板拷来的（上游许可是 MIT 或 Apache-2.0，见 `cargokit/LICENSE`），我们改过的地方都标了 `U社:`，清单和原因见 `docs/adr/0006-three-target-build.md`。升级 cargokit 时照着清单重做。

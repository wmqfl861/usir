# usir_rust_builder

把核心库 `core/usir-ffi` 编进 App 的 Flutter 插件。Gradle 和 Xcode 打包时由 cargokit 从源码编译：Android 按 Flutter 要的架构（arm64-v8a、x86_64）编出 `libusir_ffi.so`，iOS 编出静态库 `libusir_ffi.a` 并整个链接进 App。归 WP9。

Android 上还有一小段 Kotlin（`android/src/main/kotlin/`），做法和理由见 `docs/adr/0016-android-certificate-checks.md`：

- `org.usir.core.CoreLibrary` 加载核心库，把应用的 `Context` 交给它。插件在 Flutter 引擎启动时调用；不经过 Flutter 使用核心库的原生代码（例如后台服务）要自己先调用 `CoreLibrary.load(context)`，否则核心库打不开。
- `org.rustls.platformverifier.CertificateVerifier` 让核心库按系统的规则校验服务器的证书，由核心库经 JNI 按名字调用。
- `android/consumer-rules.pro` 让发布包保留这几个名字。

`cargokit/` 是从 flutter_rust_bridge 2.13.0 的模板拷来的（上游许可是 MIT 或 Apache-2.0，见 `cargokit/LICENSE`），我们改过的地方都标了 `U社:`，清单和原因见 `docs/adr/0006-three-target-build.md`。升级 cargokit 时照着清单重做。

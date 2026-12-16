# usir_rust_builder

把核心库 `core/usir-ffi` 编进 App 的 Flutter 插件。Gradle 和 Xcode 打包时由 cargokit 从源码编译：Android 按 Flutter 要的架构（arm64-v8a、x86_64）编出 `libusir_ffi.so`，iOS 编出静态库 `libusir_ffi.a` 并整个链接进 App。归 WP9。

`cargokit/` 是从 flutter_rust_bridge 2.13.0 的模板拷来的（上游许可是 MIT 或 Apache-2.0，见 `cargokit/LICENSE`），我们改过的地方都标了 `U社:`，清单和原因见 `docs/adr/0006-three-target-build.md`。升级 cargokit 时照着清单重做。

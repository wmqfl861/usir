# app

U社的手机 App（Flutter）。Flutter 和 Dart 的版本写在 `.flutter-version`（3.50.3，Dart 3.14.3），核心库 `core/usir-ffi` 经 flutter_rust_bridge 2.13.0 接入，打包时由 `rust_builder/` 里的 cargokit 从源码编译进安装包，做法见 `docs/adr/0006-three-target-build.md`。

现在只有一个占位的页面和核心库的自检。三个底部页面、Mock 核心和界面测试随 0B 的下一个 PR 加上。

## 常用命令

```sh
flutter pub get
../tools/gen_ffi.sh                      # 改了 core/usir-ffi/src/api/ 之后重新生成绑定，一起提交
flutter build apk --release --split-per-abi --target-platform android-arm64,android-x64
flutter build ios --release --no-codesign
flutter test integration_test/selfcheck_test.dart -d <模拟器>   # 核心库的自检
```

Android 的构建必须带 `--target-platform`，只支持 `android-arm64` 和 `android-x64`。iOS 只能在 macOS 上编，模拟器只支持 Apple 芯片。手机上的编译和自检在 CI 的 mobile-build 流水线里跑，可以在 GitHub 上手动触发，只选一个平台。

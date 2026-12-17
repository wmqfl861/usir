# app

U社的手机 App（Flutter）。Flutter 和 Dart 的版本写在 `.flutter-version`（3.50.3，Dart 3.14.3），核心库 `core/usir-ffi` 经 flutter_rust_bridge 2.13.0 接入，打包时由 `rust_builder/` 里的 cargokit 从源码编译进安装包，做法见 `docs/adr/0006-three-target-build.md`。

现在是一个空壳：消息、社群、我的三个底部页面，“我的”页显示核心库报告的登录状态。

| 目录 | 内容 |
| --- | --- |
| `lib/main.dart` | 启动：加载核心库，用 App 的数据和缓存目录打开 `UsirApp`，交给外壳 |
| `lib/shell/` | 外壳和三个底部页面的切换；`CoreScope` 把核心库交给下面的界面，真实的来自 `UsirApp.open`，测试里换成 Mock 核心 |
| `lib/features/<功能>/` | 一个功能一个目录，`l10n/` 里是它自己的中文和英文文案（`<功能>_zh.arb` 是模板） |
| `lib/core_api/generated/` | flutter_rust_bridge 生成的绑定，不手改 |
| `lib/core_api/mock/` | Mock 核心：每个接口对象一个文件，实现生成的抽象类，数据都在内存里 |
| `test/` | 对着 Mock 核心的组件测试和截图比对（`mock_core/goldens/`，字体在 `fonts/`）；`scenarios/` 里的场景再对着本机版的核心库跑一遍（`host_core/`） |
| `integration_test/` | 手机上的核心库自检和接 Mock 核心的冒烟测试 |
| `licenses/` | CocoaPods 和 Gradle 依赖的许可证名单 |

## 常用命令

```sh
flutter pub get
../tools/gen_ffi.sh                      # 改了 core/usir-ffi/src/api/ 之后重新生成绑定，一起提交
../tools/gen_l10n.sh                     # 改了 ARB 文件之后重新生成文案类，一起提交
flutter test --exclude-tags host-core    # 对着 Mock 核心
(cd ../core && cargo build -p usir-ffi) && flutter test --tags host-core   # 对着本机版的核心库
flutter build apk --release --split-per-abi --target-platform android-arm64,android-x64
flutter build ios --release --no-codesign
flutter test integration_test/selfcheck_test.dart -d <模拟器>   # 核心库的自检
flutter test integration_test/smoke_test.dart -d <模拟器>       # 接 Mock 核心的冒烟测试
```

测试的写法见 [CONTRIBUTING.md](../CONTRIBUTING.md) 的“App 的界面测试”。

Android 的构建必须带 `--target-platform`，只支持 `android-arm64` 和 `android-x64`。iOS 只能在 macOS 上编，模拟器只支持 Apple 芯片。手机上的编译和自检在 CI 的 mobile-build 流水线里跑，可以在 GitHub 上手动触发，只选一个平台。

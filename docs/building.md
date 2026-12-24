# 从源码编译 App

写给想自己编译 App 的人：核对它做了什么，改一处自己用，或者给自己的社群做一个。服务器怎样从源码装，见[自建服务器的一键安装](../server/deploy/README.md)；只编核心库，见 [README](../README.md) 的“核心库（Rust）”。

“安卓”一节的命令，`.github/workflows/building.yml` 每月在一台全新的 Ubuntu 24.04 上照原样跑一遍。

## 编哪一种

安卓有两种，差在编译时写不写 `--dart-define=USIR_WEBSITE=true`。写了的是官网版，App 自己去官网看有没有新版本；不写的是应用商店版，由应用商店更新，App 里没有这段代码。官网版里没有闭源的代码；商店版里有谷歌的登录窗口，一共 10 个组件，列在 `app/licenses/gradle.yaml` 的 `closed` 里。自己用的编官网版。iPhone 只有一种。

## 安卓

要一台 x86_64 的 Linux，16 GB 内存，20 GB 空闲的磁盘。下面按 Ubuntu 24.04 写；Windows 上用 WSL 2 里的 Ubuntu，也是这些命令；苹果电脑见本节最后。各步在同一个终端里做：后面的要用前面 `export` 的。

装系统软件包：编译用的 C 编译器、make 和 perl，JDK 17，解压用的几个。

```sh
sudo apt-get update
sudo apt-get install -y git curl unzip zip xz-utils build-essential perl pkg-config openjdk-17-jdk-headless
```

取源码。要编某一个发布的版本，再切到它的标签，例如 `git checkout app-v1.0.0`。

```sh
git clone https://github.com/wmqfl861/usir
cd usir
```

装 Rust。用哪个版本写在 `core/rust-toolchain.toml` 里，[rustup](https://rustup.rs) 照着它下载。

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none
. "$HOME/.cargo/env"
(cd core && rustup toolchain install)
```

装 Flutter，也是固定的版本，放在 `~/flutter`。下载的文件和脚本里写死的 SHA-256 核对过才用。最后一行不让 Flutter 的工具把使用情况发给谷歌。

```sh
tools/ci/install-flutter.sh
export PATH="$HOME/flutter/bin:$PATH"
flutter --disable-analytics
```

装安卓的 SDK，用谷歌的[命令行工具](https://developer.android.com/tools/agents/android-cli)。它装下来的东西适用[谷歌的许可条款](https://developer.android.com/studio/terms)，运行就算接受。`--no-metrics` 同样是不发使用情况。

```sh
curl -fsSL https://dl.google.com/android/cli/latest/linux_x86_64/install.sh | bash
export PATH="$HOME/.local/bin:$PATH" ANDROID_HOME="$HOME/Android/Sdk"
android --no-metrics sdk install platform-tools platforms/android-36 build-tools/36.0.0 ndk/27.3.13750724
```

编译。第一次要下载三方库、编译整个核心库，4 核的电脑上约 15 分钟。中间有几条警告，说有的插件要更新的 NDK、有的还没有换成新的 Kotlin 设置，不用理。

```sh
cd app
flutter pub get --enforce-lockfile
flutter build apk --release --target-platform android-arm64 --dart-define=USIR_WEBSITE=true
```

编好的是 `app/build/app/outputs/flutter-apk/app-release.apk`。`android-arm64` 是手机，要在 x86_64 的模拟器上用，换成 `android-x64`；别的处理器不支持。

Apple 芯片的 Mac 上也能编，命令一样，只有两处不同：第一步换成 `xcode-select --install` 和 `brew install openjdk@17`，再照 Homebrew 的提示把它放进 `PATH`；安卓的命令行工具换成 `https://dl.google.com/android/cli/latest/darwin_arm64/install.sh`，SDK 在 `~/Library/Android/sdk`。这两处是照它们各自的说明写的，还没有在 Mac 上从头试过。

## 签名、装到手机上

安卓只装签过名的安装包。编译时用的是这台电脑自己的调试密钥（`~/.android/debug.keystore`，第一次编译时自动生成），自己试用够了：在手机的开发者选项里打开“USB 调试”，连上电脑，在手机上点“允许”，再从源码的目录里装：

```sh
cd ~/usir
"$ANDROID_HOME/platform-tools/adb" install app/build/app/outputs/flutter-apk/app-release.apk
```

电脑连不到手机时（例如在 WSL 里），把这个 `.apk` 传到手机上点开也行，手机会先问准不准装别处来的应用。

要给别人用，做一把自己的密钥，用它重新签：

```sh
keytool -genkeypair -keystore ~/my-app.p12 -storetype PKCS12 -alias my-app -keyalg RSA -keysize 4096 -validity 10000 -dname CN=my-app
"$ANDROID_HOME/build-tools/36.0.0/apksigner" sign --ks ~/my-app.p12 --out ~/my-app.apk app/build/app/outputs/flutter-apk/app-release.apk
```

这把密钥要备份好。以后的每一版都要用它签，换了密钥，手机就不让更新，只能删掉 App 重装。

手机上已经装了官方的 App 时，自己编的装不上去：安卓只让同一把密钥签的更新它。先在“我的”里打开“账号与备份”导出备份，再删掉官方的。

## iPhone

苹果只让在苹果电脑上编：Apple 芯片的 Mac，Xcode 26 或更新的（流水线用的就是它，App Store 也[只收用它编的](https://developer.apple.com/news/upcoming-requirements?id=07242025a)），[CocoaPods](https://cocoapods.org)（`brew install cocoapods`）。Xcode 装好以后先打开一次，同意它的许可。取源码、装 Rust、装 Flutter 都和“安卓”一节的一样，那三段命令在 Mac 上也能用。

先在模拟器上看看。打开一个模拟器（`open -a Simulator`），然后在源码的目录里：

```sh
cd app
flutter pub get --enforce-lockfile
flutter run
```

装到自己的手机上，要用自己的苹果账号签名：

1. 苹果那里一个包名只归一个账号，所以先换掉 `app_id`，见“改成自己的 App”。
2. 用 Xcode 打开 `app/ios/Runner.xcworkspace`，在 Xcode 的设置里登录苹果账号；再选中左边的 Runner，在 Runner 和 NotificationService 两个 target 的“Signing & Capabilities”里都选上自己的 Team。
3. 没有付费的开发者账号也行，但是苹果不让这样的账号用推送、网站的链接和[苹果的登录窗口](https://developer.apple.com/forums/thread/766107)：从 `app/ios/Runner/Runner.entitlements` 里删掉 `aps-environment`、`com.apple.developer.associated-domains` 和 `com.apple.developer.applesignin` 这三项；Xcode 说别的哪一项不支持，也删掉。这样装的 App [七天以后就打不开了](https://developer.apple.com/support/compare-memberships/)，要重新编一次。
4. 手机连上电脑，按提示打开它的“开发者模式”，在 `app` 里运行 `flutter run --release`。

## 改成自己的 App

App 里写死的公开的值都在 [`contracts/constants.yaml`](../contracts/constants.yaml)，每一项是什么写在它的 `doc` 里。改完重新生成各种语言用的文件（要 Python 3.10 或更新的，和 PyYAML：`sudo apt-get install -y python3-yaml`），再编译：

```sh
python3 tools/gen_constants.py
```

| 名字 | 什么时候改 |
| --- | --- |
| `app_id` | 包名。装到 iPhone 上一定要改；安卓上改了，就能和官方的 App 装在同一台手机上 |
| `official_server_name` | 注册和登录时排在第一位的服务器 |
| `push_gateway_url`、`push_vapid_public_key` | 装了自己的推送网关时。改了 `app_id`，项目的推送网关就不再替它转发提醒，要[装自己的](../server/deploy/README.md#推送网关)，装的时候加上 `--push-app-id <自己的包名>`，不加它只收官方的包名；装完会打印这两项该写什么 |
| `website_domain` | 有自己的官网时。App 里做出来的链接和二维码都指向它，官方的 App 就打不开这些链接了；更新也从它那里找 |
| `android_release_key` | 有自己的官网，又想让官网版自己更新时：换成自己的公钥，私钥用来签版本清单，格式见 [android-release.md](../contracts/formats/android-release.md) |
| `google_web_client_id`、`apple_services_id` | 自己的服务器开放了用 Google 或 Apple 账号注册时 |

`namespace` 和 `link_scheme` 不要改：改了就和别的 U社 服务器、别人的 App 说不到一起。

名字和图标在别的地方。给别人用的 App 请换成自己的，免得和官方的弄混：

- 手机桌面上的名字：安卓是 `app/android/app/build.gradle.kts` 的 `label`，iPhone 是 `app/ios/Runner/Info.plist` 和 `app/ios/NotificationService/Info.plist` 的 `CFBundleDisplayName`；
- 页面上的名字：`app/lib/features/*/l10n/*.arb` 里的“U社”，改完运行 `tools/gen_l10n.sh`；
- iPhone 请用户用 Face ID 时说的那句话：`app/ios/Runner/Info.plist` 和 `app/ios/Runner/{zh-Hans,en}.lproj/InfoPlist.strings` 的 `NSFaceIDUsageDescription`；
- 安卓上存图片的相册：`app/android/app/src/main/kotlin/org/usir/app/Photos.kt` 的 `ALBUM`；
- 图标：见 [app/README.md](../app/README.md) 的“App 的图标”。

App 的许可证是 AGPL-3.0：把改过的 App 给了别人，也要让他们拿得到你改过的源码。

## 自己编的 App 少了什么

用官方服务器和用自建的服务器都一样能登录、聊天。少的是要靠项目方的账号和密钥的几样：

| | 没有改包名（安卓） | 改了包名 |
| --- | --- | --- |
| 安卓的消息提醒 | 照常 | 要自己的推送网关；没有的话，在提醒的设置里选“App 自己保持连接” |
| iPhone 的消息提醒 | | 要付费的开发者账号和自己的推送网关；没有的话，打开 App 才看得到新消息 |
| 从官网更新（安卓的官网版） | 看得到新版本，但是签名不同，手机不让装；自己重新编 | 一样，除非换成了自己的官网 |
| 点官网的链接 | 先打开网页，再从网页打开 App | 一样 |
| 用 Google 或 Apple 账号登录 | 走网页，一样能登录。商店版里谷歌的窗口不认得别的签名，也改走网页 | iPhone 上走网页，一样能登录。用 Apple 账号的要先从 `Runner.entitlements` 里删掉 `com.apple.developer.applesignin`：苹果的窗口给出的令牌写着自己的包名，官方的服务器不认；自己的服务器把包名写进 `--apple-client-ids` 就认，不用删。安卓上不行，官网的网页只把结果交给官方的包名，要有自己的官网 |

官方的安装包是不是从这份源码编出来的，首版还不能逐字节核对。

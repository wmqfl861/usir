# app

U社的手机 App（Flutter）。Flutter 和 Dart 的版本写在 `.flutter-version`（3.50.3，Dart 3.14.3），核心库 `core/usir-ffi` 经 flutter_rust_bridge 2.13.0 接入，打包时由 `rust_builder/` 里的 cargokit 从源码编译进安装包，做法见 `docs/adr/0006-three-target-build.md`。

现在有界面底座：设计规范和通用组件，消息、社群、我的三个底部页面的外壳，装满数据的 Mock 核心，截图比对，为什么这样做见 [ADR 0017](../docs/adr/0017-app-ui-foundation.md)；还有对着 Mock 核心的消息页、首次启动里注册和登录的几页，以及“我的”页里的资料、二维码和设置。做到哪里见各工作包的进度页 `docs/status/`。

| 目录 | 内容 |
| --- | --- |
| `lib/main.dart` | 启动：加载核心库，用 App 的数据和缓存目录打开 `UsirApp`；打不开时说明原因，可以重试 |
| `lib/main_mock.dart` | 用 Mock 核心和场景数据启动，不用服务器，也不用编译核心库 |
| `lib/main_scroll_test.dart` | 只有长列表的性能自测页：自己滚完一万条消息，报告每一帧的耗时 |
| `lib/main_measure.dart` | 测量 App，发给测试者用：从自己的网络连测试服务器要多久，手机里有一百万条消息时多快，长列表滚动流不流畅。页面在 `lib/features/measure/` |
| `lib/design/` | 颜色、间距、主题和通用组件，不带文案 |
| `lib/shell/` | 三个底部页面的外壳，页面怎样订阅核心库、跳转和执行操作；`CoreScope` 把核心库交给下面的页面，真实的来自 `UsirApp.open`，测试里换成 Mock 核心；`SessionGate` 按会话的状态决定第一个页面，登录做到一半 App 被关掉的，从那一页接着做；`ConnectionWatch` 留意和服务器的连接，断开超过 3 秒才告诉页面；`NewPhoneStrip` 在另一台手机正在登录时，在所有页面上方提示；`AppLock` 在 App 锁打开时盖住所有页面，等用户解锁；`SystemServices` 是页面要用到的手机功能，如打开浏览器、挡住截屏、让用户用手机的锁屏密码或指纹验证、复制密码、选文件和存文件、扫码的相机、Google 和 Apple 的登录组件，由 `lib/platform/` 实现（WP9，还没有）；`followLink` 打开链接和二维码该去的页面，`OpenedLinks` 把在 App 外面点开的链接交给它；`PhoneNotices` 把手机上的提醒（`lib/platform/push.dart`）交给下面的页面，用户点了通知就打开那个会话；`UpdatesScope` 把 App 自己的更新（`lib/platform/updates.dart`）交给下面的页面；`CorePicture` 显示核心库取来的头像 |
| `lib/features/common/` | 各功能共用、要带文案的部分：出错说明，时间和大小的写法，口令和验证码的输入框 |
| `lib/features/<功能>/` | 一个功能一个目录，`l10n/` 里是它自己的中文和英文文案（`<功能>_zh.arb` 是模板） |
| `lib/core_api/generated/` | flutter_rust_bridge 生成的绑定，不手改 |
| `lib/core_api/mock/` | Mock 核心：每个接口对象一个文件，实现生成的抽象类，数据都在内存里 |
| `lib/core_api/demo/` | 场景数据：每种状态的私聊和社群、通知、目录，全是编造的 |
| `test/` | 对着 Mock 核心的测试和截图比对，截图在各个测试旁边的 `goldens/`；`scenarios/` 里的场景再对着本机版的核心库跑一遍（`host_core/`）；`support/` 是各个测试共用的，如 `page_goldens.dart` 和点按、输入用的 `taps.dart`；`checks/` 检查源码 |
| `integration_test/` | 手机上的核心库自检，接 Mock 核心的冒烟测试，对着真实的服务器注册（`server_test.dart`），连 HTTPS 服务器的测试，测量 App 的测试 |
| `licenses/` | Swift 和 Gradle 依赖的许可证名单 |

## 写一个页面

先看 `test/design/goldens/` 里的图，那是现有组件的样子，代码在 `test/design/components_test.dart`。

- **页面**：`UsirPage` 是标题栏加一列内容，内容用 `Section` 和 `SectionRow`、`SwitchRow`、`ChoiceRow` 拼；一步一页的流程用 `StepPage`。
- **数据**：一个值用 `CoreValue`，一个列表用 `CoreList`，参数变了会重新订阅，所以流用到的参数要写进 `arguments`。还没有值时显示 `PageLoading`，空列表和读不出来时用 `PagePlaceholder`、`PageError`。
- **账号的状态**：三个底部页面，和下面跟账号有关的页面，把 `AccountBanner`（`lib/features/account/account_banner.dart`）放进 `banner`：账号只能看时按原因说明，点进去可以重新登录；密钥换到一半时，点进去接着换；账号的安全出了事（`SecurityState.alerts`），点进去看怎么办；聊天记录坏了一部分时，点进去修复；手机上还没有账号的加密密钥时，点进去把它带过来；没有网络、连不上服务器时也由它提示，平时什么都不显示。App 有新版本的，和没有打开时收不到提醒的，只在第一个页面上说（`onFirstTab: true`）。只读时要收起的按钮和选项用 `ReadOnlyValue`。
- **操作**：每个按钮一个 `UserAction`，运行时按钮的 `busy` 转圈，出错时在页面上放 `ActionError`。要花一阵子的，如导出和清理，用 `UserTask`：它跟着核心库的任务对象，给出进度（画成 `ProgressLine`），可以停下。做完之前不能离开的页面用 `PopScope` 挡住返回键，`StepPage` 加上 `canLeave: false`，不画返回的箭头；导出和导入备份、从服务器恢复、面对面迁移共用 `TransferPage`（`lib/features/backup/transfer_page.dart`），它让屏幕一直亮着：手机锁屏以后系统会停掉 App，也就断了。别的页面要这样，包一层 `KeepScreenOn`；核心库先要看用户输入的内容、可能马上拒绝的，等任务的 `isUnderWay` 变成真再换上它，输错了还在原处改。弹窗用 `confirm`、`tell`、`choose`，成功的提示用 `toast`。操作做完以后的事，如关掉这一页、打开另一页、弹提示，由页面的 State 来做，不由列表里的一行来做：真实的核心库先把改变告诉页面，再答复这次操作，答复到的时候，那一行可能已经不在列表里了（#1090）。
- **设置**：核心库记着的开关和选项用 `SettingSwitch`、`SettingChoices`（`lib/features/me/setting_rows.dart`）：点了马上变，没有成功就变回去，在原处说明原因。选项是 `SettingChoice`，这台手机上用不了的写 `isPossible: false`，再在 `subtitle` 里写明原因。
- **头像**：`Avatar(image: CorePicture.maybe(context, 地址, width: 宽))`，取到之前和取不到时显示名字的第一个字。让用户给账号或者社群选一张用 `chooseSquarePicture`（`lib/features/pictures/square_picture.dart`）：手机自己的图片选择器只交出那一张，用户移动、放大，选好要显示的方形部分；交给 `onUse` 的是新画的 PNG，不带拍摄的时间和地点。`onUse` 失败时页面留着，用户可以直接再试。
- **二维码**：`QrCodeImage(data: 链接)`，深色主题里也是白底黑码。扫码用 `CodeScanner(onCode: …)`（`lib/features/scan/code_scanner.dart`），它填满给它的地方，相机不能用时自己说明；要用户去手机的设置里给权限的，用 `PhoneSettingsButton`（`lib/shell/phone_settings.dart`）；扫到的文字原样交给核心库的 `openLink`，带上这一页的入口。测试里用 `systemOf(tester).showCode('…')` 让相机看到一个码。
- **链接**：扫到的、点开的、粘贴的链接都用 `followLink(context, link: …, entry: …)`（`lib/shell/follow_link.dart`）：打开人或社群的页面，网页地址先给用户看清楚再交给浏览器，打不开的说明原因。当面核对和迁移的页面有自己的入口，自己处理结果。
- **跳转**：`openPage(context, 页面(参数))`，关掉用 `closePage`，回到三个底部页面用 `backToTabs`，关掉自己上面的几页、回到自己用 `backToPage`。等核心库答复的页面用 `closePageOf` 关掉自己，用 `replacePageOf` 换成下一页（`overFirst: true` 连同带到这里来的几页），用 `backToTabsFrom` 连同那几页一起关掉，回到下面的某一页用 `backToPage(那一页的 context, from: context)`：等的时候会话可能已经变了，App 已经换了第一个页面、关掉了上面的；用户也可能点了通知、打开了链接，那一页压在上面，不能动它。`await` 以后还用 `closePage`、`replacePage`、`openOverFirstPage`、`backToTabs` 的，`test/checks/source_rules.dart` 会指出来。会话变了以后还要告诉用户一句话的，用 `openOverFirstPage(…, stays: true)`，它不会跟着关掉。做完了的一页，怎样离开都算数的（导入好了，都传过来了），把做完以后的内容包在 `PageResult(result: true)` 里：点按钮、点箭头和系统的返回，`openPage` 得到的都是它。
- **不能外泄的内容**：显示或者输入助记词、密码、恢复密钥的页面包一层 `SecretScreen`，密码用 `SecretField` 输入；不写日志，不自动放进剪贴板。App 生成的密码和密钥用 `MadeUpSecret` 显示，它的复制按钮走 `SystemServices.copySecret`；再用 `TypeBackField` 让用户把结尾输回来，记下了才能继续。
- **提醒**：App 没有打开时，新消息怎样到这台手机，由 WP9 的 `PhonePush`（`lib/platform/push.dart`）负责。页面用 `PhoneNotices.pushOf(context)` 取得它，App 在那种手机上还不会提醒时是 null，相关的行就不显示。现在用的是哪一条、登记好了没有，看核心库的 `push().state()`。测试里用 `FakePush`（`test/support/fake_push.dart`），`tapNotice('房间编号')` 就是用户点了那条通知。
- **App 的更新**：只有从官网安装的安卓 App 自己更新，由 WP9 的 `AppUpdates`（`lib/platform/updates.dart`）负责。页面用 `UpdatesScope.of(context)` 取得它，应用商店版和 iPhone 上是 null，相关的行和提示就不显示。版本太旧的，`UpdateFirst` 每次启动以后先打开更新的那一页，用户总能选“以后再说”。测试里用 `FakeUpdates`（`test/support/fake_updates.dart`）。
- **只有机主能做的事**：谁拿着解了锁的手机都能借它把账号带走的操作，如换恢复密钥、导出备份，先 `if (!await confirmOwner(context, reason: …)) return;`（`lib/shell/app_lock.dart`）。它弹出手机自己的解锁验证，手机没有锁屏密码时直接放行。有哪些操作写在 `core/usir-ffi/src/api/security.rs` 的“The app lock”。测试里用 `systemOf(tester).owner` 决定用户怎样回答，`leaveApp`、`comeBack` 离开和回到 App。
- **再验证一次身份**：核心库的函数给出 `Reauth` 时，操作还没有做，要用户再证明一次账号是自己的。用 `verifyAgain`（`lib/features/account/reauth.dart`），给它这个对象，和写明要确认什么、会怎样的文字：用邮箱和手机号登录的账号收一次验证码，用 Google 和 Apple 登录的去那边登录一次。它给出 `true` 才算做成了，会话因此结束、页面被 App 关掉的也算。密钥身份没有这一步，核心库直接就做，所以先用 `confirm` 问清楚。
- **文件**：要交给用户的文件先写到 `SystemServices.newFile()` 给的路径，再用 `keepFile` 让用户选地方存，页面关掉时 `deleteFile`；读用户的文件用 `PickedFile` 和 `FileField`，它们只读一份复制件，关掉页面就删；知道这种文件最大多少的给 `limit`，更大的不复制，直接说不是。要发出去的图片用 `pickPictures` 选，一次可以选几张，每张一份复制件；核心库没有接手的，页面自己删，显示时用 `ResizeImage` 缩小了再解码。给文件设密码用 `NewPassword` 和 `NewPasswordFields`，可以自己设，也可以让 App 生成。打开一个有密码的文件用 `OpenFilePage`，打开以后它接着给出 `next` 做的那一页，两页都关掉才放开文件；关掉以后还要用的，拿着那个 `OpenedBackup` 调 `hold()`，用完 `release()`。这几个在 `lib/features/backup/`，密钥文件和备份文件共用。
- **颜色和间距**：只用 `UsirColors.of(context)` 和 `Gaps`，不写颜色的数值。提示的轻重用 `Tone`。
- **屏幕的边上**：页面铺满整个屏幕，顶上的时间和底下的返回键浮在页面上面。`UsirPage` 和 `StepPage` 已经照顾到：滚到底时最后一行在按键上面，时间和按键跟着页面的深浅变色。自己写 `Scaffold`、列表或者固定在底部的东西时，底下留出 `MediaQuery.paddingOf(context).bottom`；深浅和主题相反的页面，外面套一层 `SystemBars`（`lib/design/system_bars.dart`）。
- **大字体**：手机上把字调大以后，页面照样要读得完、点得到。组件已经照顾到的：标题比别的字少放大一些；一行只放得下几个字的时候（`TextSizes.areLarge`），图标和头像放到文字上面；一直在屏幕上的提示条最多放大一倍，也不超过页面高度的四成（字小到放得下为止），键盘弹出来、剩下的地方很少时先让开。写页面时要注意这几件事：
  - 标题、名字和按钮上的字用 `WholeText`，有一个词放不下时字小一点，不把词拆成两行。
  - 列表里的一行（`ListRow`）放不下时，别人起的名字和消息切掉，App 自己的话要换行写完：加上 `wholeTitle: true`、`wholeLine: true`。
  - 输入框外面套一层 `LabeledField`，不用 `labelText`：名称在框里放不下时写到框的上面，不会切掉。查找这样只在空着时有一句提示的，套 `HintedField`。`test/checks/source_rules_test.dart` 会查。
  - 宽度要跟着字变大时，按正文的字算，例如十个字宽是 `10 * textScaler.scale(16)`。`textScaler.scale(160)` 不行：它当成 160 号的字，标题那样大的字放大得很少。
  - 固定在屏幕上、不跟着滚动的部分，如底部的按钮，限定最多占多高，超过了自己滚动。
- **读屏**：看不见屏幕的人靠手机把页面念出来。组件已经照顾到的：打开一页先念它的标题，这一页换了标题再念新的；一节下面的说明念在它说的那几行后面；进度只在开始和换一步的时候念，不跟着数字反复念。写页面时要注意这几件事：
  - 每一页都有标题：`UsirPage` 的 `title`，`StepPage` 的 `heading`。
  - 自己排的一块里，文字和按钮穿插着的，外面套一层 `ReadInOrder`，不然全部文字连成一段，念在按钮前面。几行字说的是同一样东西的，反过来用 `MergeSemantics` 合成一段。
  - 要用户对照或者抄写的编号和密钥，一个一个字符念：`SectionRow` 加上 `isCode: true`，别处用 `TextSpan(spellOut: true)`。
  - 输入框一直要有名称。只有一句提示的，打了字以后提示就没了，`HintedField` 替读屏软件把它留住。
- **别人起的名字**：设备、账号和社群的名字没有人核实过，可以带换行、改变文字方向的字符和看不见的字符，冒充页面上的另一行字。显示之前过一遍 `nameLine`（`lib/features/common/names.dart`），它只留一行看得见的字，太长的截短。
- **App 的图标**：画在 `lib/design/app_mark.dart` 里，页面上用 `AppMark(size: …)`。两个平台工程里的图片由 `flutter test --update-goldens test/design/app_icon_test.dart` 画出来，不手改；安卓的几个矢量图和两边启动画面的底色是手写的，同一个测试核对它们和图标、`UsirColors.page` 一致。
- **文案**：写进自己功能的 ARB 文件，运行 `../tools/gen_l10n.sh`。新的功能目录还要把文案类登记到 `lib/shell/usir_shell.dart` 的 `localizationsDelegates`。
- **措辞**：先写出了什么事、有什么后果，再写怎么办。整个 App 里同一件事只有一种说法：
  - 中文写“这台手机”“另一台手机”，不写“部”；写“12 个词”，“助记词”只在第一次介绍它和说到钱包时出现；写“名字”，不写“昵称”。“恢复密钥”“恢复密码”“密钥文件”“备份文件”“登录保护口令”“更换密钥”“重新设置加密”是各不相同的东西，每次都写全。
  - 英文写 log in、log out，只有苹果自己的 “Sign in with Apple” 例外；不用缩写，写 cannot、do not、it is；拼写用英式的（cancelled、licence）。
  - 让用户去别的页面，就写出那一页的名字，加上引号：在“我的”里打开“账号与备份”。
  - 标题和按钮要短，标题换行以后第二行不要只剩一个词。改完看一遍重画的截图，英文多半比中文长。
- **启动画面**：点开 App 以后，手机自己的启动画面一直留到有内容可看，最多 2 秒，中间不闪空白页。`PageLoading` 已经照顾到；启动时别的空页面，外面套一层 `KeepStartScreen`（`lib/design/start_screen.dart`）。
- **时间**：现在几点用 `clock.now()`，不用 `DateTime.now()`，测试才能让它停住。
- **测试**：`pageGolden('名字', page: () => 页面())` 画出中英文 × 浅色深色的截图，顺带检查点按的大小、读屏的名称、打开时念不念得出标题，还有对比度；再放到最小的手机（320 × 568）上，字号调到最大（苹果手机的“更大的辅助功能字体”，3.1 倍），中英文各从头滚到尾，看有没有溢出，有没有字被顶上的时间或者底下的按键挡住。还只放得下两倍字号（安卓最大的）的页面列在 `page_goldens.dart` 的 `_roomForAndroidOnly`，改好一页就从里面去掉。页面里各种状态的数据可以从 `demoCore()` 取。按钮和输入另写交互测试，控件用 `Key` 找。一页念出来是什么、按什么顺序，用 `readAloud(tester)` 查（`test/support/read_aloud.dart`）。

## 常用命令

```sh
flutter pub get
flutter run -t lib/main_mock.dart        # 在模拟器上看界面，数据是编造的
flutter run --profile -t lib/main_scroll_test.dart   # 在真机上量长列表的滚动，约 4 分钟
flutter run --release -t lib/main_measure.dart --dart-define=USIR_MEASURE_SERVER=https://<测试服务器>   # 测量 App，在真机上
../tools/gen_ffi.sh                      # 改了 core/usir-ffi/src/api/ 之后重新生成绑定，一起提交
../tools/gen_l10n.sh                     # 改了 ARB 文件之后重新生成文案类，一起提交
flutter test --exclude-tags host-core    # 对着 Mock 核心
flutter test --update-goldens test/features/<功能>   # 重新画截图，只在 Linux 上，逐张看过再提交
(cd ../core && cargo build -p usir-ffi) && flutter test test/host_core   # 对着本机版的核心库
../tests/e2e/wp7/app.sh                  # 整个 App 对着本机版的核心库和开发环境的服务器，先跑 ../tools/dev/env.sh up
flutter build apk --release --split-per-abi --target-platform android-arm64,android-x64
flutter build apk --release --target-platform android-arm64 --dart-define=USIR_WEBSITE=true   # 官网版，见下面
flutter build ios --release --no-codesign
flutter test integration_test/selfcheck_test.dart -d <模拟器>   # 核心库的自检
flutter test integration_test/smoke_test.dart -d <模拟器>       # 接 Mock 核心的冒烟测试
flutter test integration_test/measure_test.dart -d <模拟器>     # 测量 App 打得开、量得完
```

测试的写法见 [CONTRIBUTING.md](../CONTRIBUTING.md) 的“App 的界面测试”。

安卓有两种版本。命令里写了 `--dart-define=USIR_WEBSITE=true` 的是官网版，App 自己检查和安装更新；不写的是应用商店版，里面没有这段代码，也没有安装应用的权限。页面用 `lib/platform/updates.dart` 的 `isFromWebsite` 分辨。为什么这样分，见 [ADR 0032](../docs/adr/0032-updates-of-the-website-app.md)；`android/check_release.sh` 核对编好的包是哪一种。

从一台什么都没装的电脑开始，编出来装到自己的手机上，步骤见 [docs/building.md](../docs/building.md)。包名写在 `contracts/constants.yaml` 的 `app_id`，两个平台的工程都从那里取。

Android 的构建必须带 `--target-platform`，只支持 `android-arm64` 和 `android-x64`。iOS 只能在 macOS 上编，模拟器只支持 Apple 芯片。手机上的编译和自检在 CI 的 mobile-build 流水线里跑，可以在 GitHub 上手动触发，只选一个平台。

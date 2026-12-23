# 0023 通知扩展怎样用上核心库：iOS 上自成一个框架，两边各一个手写的函数

- 状态：提议
- 日期：2026-12-23
- 提出方：wp9
- 影响的工作包：wp0、wp3、wp5、wp6、wp7

## 背景

推送来的时候，App 多半没有打开。[ADR 0020](0020-reading-messages-for-notifications.md) 定了怎样读到推送说的那条消息；这一篇定由谁来读，核心库怎样交到它手里。

- **iOS** 上是通知扩展：装在 App 里的另一个小程序，自己一个进程。系统收到推送先交给它，[最多等 30 秒](https://developer.apple.com/documentation/usernotifications/unnotificationserviceextension/didreceive(_:withcontenthandler:))，再显示通知。内存很紧，有开发者说[约 24 MB](https://developer.apple.com/forums/thread/67202)。
- **Android** 上是后台的服务，和 App 同一个进程，但是没有界面，也没有 Flutter。

核心库现在只有 Dart 能调用。iOS 上它链接在 Flutter 插件的框架里，扩展拿不到；Android 上 Kotlin 能加载它，没有能调用的函数。

## 决定

1. **读消息的代码只有一份**，在 `core/usir-notify`。给它房间、消息编号和时限，它打开 App 的数据，取回那条消息并解密，再对照房间的规则，看发的人是不是可信。Swift 和 Kotlin 只管把推送里的两个编号交给它，等答案。
2. **怎样都有答案，没有错误。** 来了消息，用户总得知道。读不到时，答案里只有一个词，说停在哪一步（没有登录、连不上服务器、密钥还没到、时间到了……），通知照推送自带的文字显示。这个词可以进日志：里面没有房间、消息和账号。
3. **Swift 和 Kotlin 各用一个手写的函数调用它**（`ios.rs` 是 C 函数，`android.rs` 经 JNI）：参数是文字，答案是 JSON。开发计划写的是用 UniFFI 生成，不合适就手写。
4. **iOS 上核心库自成一个 pod，`UsirCore`**，不带 Flutter。静态库链接进它的框架，只留下 Dart、Swift 和 C 按名字找的函数（`UsirCore.exports`）和它们用到的代码。App 和通知扩展用的是同一个文件，安装包里只有一份。原来的插件 `usir_rust_builder` 只剩和 Dart 打交道的几行，依赖它。
5. **每条消息用一个新的线程和运行时，答案交出去之前就结束**，数据库也跟着关上。iOS 会结束[挂起时还占着共享容器里文件锁的进程](https://developer.apple.com/documentation/xcode/sigkill)。线程的栈是 8 MB，用到多少才占多少内存。不能直接用 Swift 那边的线程：它的栈只有 512 KB，而读一条密钥还没到的消息，调试版要用 825 KB，在模拟器上闪退过。
6. **一条读完再读下一条。** iOS 可能同时交来几条，都在一个进程里。扩展让它们排队，占的内存不会叠起来。每条从交来时算起最多 25 秒，留几秒给系统。
7. **扩展不建目录，不改数据。** 数据目录只由 App 建，建的时候还要标上不备份、清掉上一次安装留下的密钥（ADR 0018）。App 没有打开过就没有登记推送，所以扩展找不到这个目录是出了错，照“出错了”答。
8. **现在还读不到消息。** 登录信息的保存、别的进程怎样打开存档，是 WP3 接下来做的；房间的规则来自存档（WP5、WP6）。在那之前两边都答“没有登录”。接进来的地方是 `entry.rs` 的 `DataDir`。

## 理由

- **为什么手写，不用 UniFFI。** 现在只有一个函数。UniFFI 的 Kotlin 一边要带上 JNA，多一个原生库和一组不能被 R8 改名的类；两边还各多一步生成，结果也要进仓库核对。手写的一共几十行，类型不会错：答案是 JSON，参数只有文字和一个数。以后函数多了，再改用 UniFFI。
- **为什么不给 App 和扩展各链接一份。** 核心库在 Android 的 arm64 安装包里有 45 MB，两份就多出这么多。
- **为什么不给扩展另编一个小的库。** 系统算一个进程占多少内存时，[只算写过的，不算代码](https://developer.apple.com/videos/play/wwdc2018/416)，所以编小了省不下多少。另编一个还要多一次完整的编译，一个安装包里也会有两份行为可能不一样的代码。
- **为什么不让运行时一直开着。** 省下的时间很少，而扩展在两条推送之间会被挂起，那时开着的数据库和连接都是麻烦。

## 验证

- `core/usir-notify` 的测试：私聊、社群和不加密的频道各自认谁，读不到的每一种原因，到时间就停并且关上数据库，出了意外也有答案。
- Android：`tests/e2e/wp9/android_notice.sh` 在模拟器上先结束 App，再用一条广播代替推送。系统为它新开一个进程，不开界面，不经过 Flutter，核心库照样答得出。`app/android/check_release.sh` 核对发布包里两边按名字找的类和函数都在。
- iOS：手机编译流水线把扩展编进模拟器和真机的包。系统叫起它的这一步，流水线里测不了：[模拟的推送叫不起通知扩展](https://developer.apple.com/documentation/xcode-release-notes/xcode-11_4-release-notes)，苹果的沙盒推送要等开发者账号。所以手动试过一次（Xcode 16.4，iOS 18.5 的模拟器）：App 照系统的做法叫起自己的扩展，交给它一条通知。扩展在自己的进程里启动，问到了核心库，16 毫秒后答复，通知原样交回，占 14 MB 内存。试的代码用了苹果没有公开的接口，不进仓库。

## 影响

- WP0：`tools/ci/app_licenses.py` 里我们自己的 pod 多一个 `UsirCore`；手机编译流水线多一步 `android_notice.sh`。
- WP3：`usir-ffi` 依赖 `usir-notify`，这样它的函数才在同一个库里。登录信息存下来以后，由 WP9 在 `DataDir` 里打开 `MatrixReader`。
- WP5、WP6：通知要在 App 之外查到一个房间的规则（`KeyRule`），等存档可以只读地打开时一起定。
- WP7：iOS 上核心库的位置换成 `UsirCore.framework`（`app/lib/core_api/library.dart`）。
- 以后别的原生代码要用核心库（Android 的后台服务、iOS 的后台任务），也走 `UsirCore` 和 `CoreLibrary`，不经过 Flutter。

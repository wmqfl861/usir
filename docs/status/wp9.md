# WP9 消息提醒、平台集成与发布

- 阶段：第三阶段（到 G3）做完了，差真手机、账号和域名的见“已经达到的验收标准”；第四阶段的商店材料、发布流水线和编译文档有了第一稿
- 先在模拟器上验：项目方 2027-01-02 定了，真手机、开发者账号和上架都以后再说，先把项目做出来。只能在真手机上核对的，到现在一样都没有验过，逐条列在[下面](#只能在真手机上核对的)
- 更新时间：2027-01-02

## 做到哪一步

2026-12-23 开启。

Android 上核心库连得上 HTTPS 服务器了，由系统校验证书（#74）。

- 新的 crate `core/usir-platform`：手机系统直接给核心库的东西，不经过 Dart，这样通知的后台服务和通知扩展与 App 用同一份。
- Kotlin 这一边在 `app/rust_builder/android/`：`CoreLibrary` 加载核心库、交给它应用的 `Context`，插件在 Dart 代码运行之前调用；`CertificateVerifier` 用系统的信任管理器校验证书。没有用 `rustls-platform-verifier` 自带的组件，因为它连不上放吊销列表的主机时会拒绝好的证书，还信任用户自己装的 CA。做法、理由和剩下的风险见 [ADR 0016](../adr/0016-android-certificate-checks.md)。
- App 的发布包原来没有 `INTERNET` 权限（只有调试包有），已补上。网络安全配置写明只信任系统自带的 CA；Android 7 上另外带一份 Let's Encrypt 的根证书，那时的系统还没有它，而服务器的证书几乎都来自 Let's Encrypt。
- 自检（`runSelfcheck`）可以带一台服务器的地址，多做一次 HTTPS 请求；不带时照旧不联网。
- Android 7 的一些手机，内核比 3.17 旧，没有 `getrandom`。那里 rustls 用的加密库 AWS-LC 第一次要随机数之前，要等内核记的余量到 256 位；别的程序每读一次 `/dev/urandom` 余量就少一些，等不到时第一次连接一直卡着（#635）。现在核心库替内核答这一问：`/dev/random` 读得到了，就说明余量攒够过一次，不用再等。做法和理由写在 `core/usir-platform/src/android/entropy.rs`。在 Android 7.0 的模拟器上对照过：没有这一处时两遍都卡住，直到往内核里加余量才接着走；有了以后，余量一直在 256 以下，九条测试都通过，约 2 秒。手机编译用的是新版安卓的模拟器，7.0 的每晚跑一遍（`e2e-nightly` 的 `older-android`）。
- 测试：
  - `tests/e2e/wp9/android_https.sh` 在模拟器上跑 `app/integration_test/https_test.dart`：一台证书没有问题的服务器，六台证书各错一处的（名字不对、过期、自签、CA 只装在用户的证书库里、缺中间证书、只能给客户端用）。每次合并到主干后由手机编译流水线运行。
  - `app/android/check_release.sh` 核对两个发布包里权限、JNI 要用的类和函数都在，也由手机编译流水线运行。
  - `usir-platform` 的测试在 `rustls-platform-verifier` 换版本时失败，提醒对照接口。

App 的数据和密钥有了地方放（R11-17、R11-18），做法、理由和剩下的风险见 [ADR 0018](../adr/0018-on-device-storage.md)。

- 数据目录由原生代码定，Dart 用 `app/lib/platform/data_directory.dart` 问。Android 上是系统从不备份的目录，清单另外关掉云备份和换机迁移；iOS 上是 App 组的共享容器，通知扩展以后读同一份，标上不备份。
- `usir_platform::secret_store()` 是 `SecretStore` 的原生实现：Android 的密钥用 Keystore 里导不出来的密钥加密后存成文件，iOS 的在钥匙串里。手机重启后从第一次解锁起读得到，卸载就没有了。
- 秘密分两级：平常的一级锁着屏也读得到，通知要用；更严的一级只有手机解锁着时才读得到，给密钥身份的种子这一类。读不出来时说得清是手机锁着，还是永远没有了，别的都算一时的。
- iPhone 的系统有时会弄丢共享容器：有人报告过，iOS 26 上更新 App 以后它是空的。那时聊天记录没有了，密钥身份还在钥匙串里，App 不删它，第一页会问用户要不要接着用。重装一定从头来，连个别 iPhone 卸载后留着的旧数据也清掉。`tests/e2e/wp9/ios_storage.sh` 在模拟器上走这几种情形。
- 测试：自检（`runSelfcheck`）多一步，在模拟器上存、换、删一个秘密，两级之间来回换，再看上次自检留下的两个还在不在；`tests/e2e/wp9/android_backup.sh` 在 Android 模拟器上各做一次云备份和换机迁移，核对 App 的文件一个也不在里面。两样都在手机编译流水线里。

测量 App 的五项都有了，给测试者用，入口是 `app/lib/main_measure.dart`。

- 连接测试服务器：域名解析、连接、握手、两个请求、中继的三种查询各要多久，默认 10 轮。做法和结果的格式见[验证报告 03](../verification/03-mainland-connectivity.md)。
- 手机上的聊天记录：先写进一百万条编造的消息，重启手机，然后量打开存档、第一屏、往上翻、跳到日期、搜索和全部读出。步骤和 `core/usir-store/examples/archive_bench.rs` 一样，存档用另外的目录和密钥，量完就删。
- 滚动很长的聊天：WP8 的自测页（#657），结果在那一页上复制。
- 消息提醒：App 没有打开时，新消息的提醒来不来、晚多久，做法见[验证报告 12](../verification/12-android-push-china.md)。App 在测试服务器上建两个只用一次的账号，请服务器在一天里不定时地发 48 条消息（Synapse 的定时发送，测试服务器要打开）；手机上的原生代码记下每条什么时候知道，第二天和服务器上的发送时间对。它只碰自己建的账号，结束时退出、删干净。安卓先有，iOS 等推送接上。
- 直连：两台手机各有一个只给测试用的账号，一台等着，另一台连它 20 次，记下直连还是经中继、每一段多久。做法见[验证报告 02](../verification/02-p2p-success-rate.md)。用的是私聊的同一个连接器，所以核心库登录后的那套模块（`Modules`）多给出 `signaling` 和 `connector`。
- 除了滚动，都由核心库的 `core/usir-measure` 测，用的是 App 自己连服务器、存消息和收推送的代码。结果只留在手机上，由测试者自己分享出来，每行一个 JSON，`tests/e2e/wp1/mainland_probe.py report` 汇总，里面没有消息内容、账号和 IP 地址。
- Android 上它有自己的名字和应用编号（`org.usir.app.measure`），能和正式的 App 装在同一部手机上。手机编译流水线每晚编出它的安装包（附件 `measuring-app`），签名是临时的，装新的一版要先卸载旧的。iOS 上编号还和正式的 App 一样，等有了苹果的开发者账号再分开。
- 测试：`app/integration_test/measure_test.dart` 在模拟器上打开它，量一份两千条消息的存档，再连一台不存在的服务器，核对两种测量都走得完。安卓的每次手机编译都跑；iPhone 的手动跑过一遍（2026-12-28，iOS 26.5），发给测试者以前再跑一遍。2027-01-02 又照测试者的步骤，在安卓 16 的模拟器上对着开发服务器把每一页手动走了一遍：连接服务器、聊天记录、提醒、图标上的数字、滚动、两台手机直连 20 次，再看结果、分享；分享出来的文件 `mainland_probe.py report` 读得出。消息提醒：`core/usir-measure/tests/devserver.rs` 对着开发服务器从建账号走到结束，另一条把一小时缩成两秒，真的等消息来；原生代码记没记下时间，由 `tests/e2e/wp9/android_notice.sh` 核对。直连：`core/usir-measure/tests/direct.rs` 用假的，`devserver.rs` 里一条让两台“手机”在两台开发服务器之间连三次。

通知能读到一条消息了，做法、理由和剩下的风险见 [ADR 0020](../adr/0020-reading-messages-for-notifications.md)。

- `core/usir-matrix` 的 `MatrixReader`（C2 的 `EventReader`）：推送说了是哪个房间的哪一条，它向服务器取回、解密。App 开着、关着都行，手机上的数据库和服务器给 App 留着的消息都不改，所以 App 以后收到时和没有人读过一样。
- 内存：在 Linux 上，另一个进程读完 24 条消息，一共多用 2.9 MB。在 iOS 模拟器上，通知扩展最多用到 21.3 MB（写出名字、内容和未读数以后），App 同时开着、同步着也是，上限大约是 24 MB；数字在 ADR 0023 的“验证”里。
- 测试：`core/usir-matrix/tests/reader.rs` 对着一台小的测试服务器，核对它发哪些请求、不读哪些数据库；`tests/devserver/reader.rs` 在开发服务器上，核对通知和 App 先后读、同时读都不出错。

App 没有打开时，手机也知道推送说的是什么消息了，通知写出是哪个会话（R08-10）。怎样读到见 [ADR 0023](../adr/0023-notification-extension.md)，写什么、为什么见 [ADR 0036](../adr/0036-what-a-notification-says.md)，威胁和剩下的风险见 [wp9-notices](../threat-models/wp9-notices.md)。

- `core/usir-notify`：取回消息，对照房间的规则看发的人可不可信，再定通知里写什么。怎样都有答案，读不到时说停在哪一步。
- 写什么：默认只有会话的名称，私聊是对方的名字，频道下面还有社群的名称。用户在设置里打开以后，才写谁发的和消息的开头。自己发的、看过的、撤回的、拉黑的人发的都不提醒。对方叫你上线时写“叫你上线”，名字用手机上登记的（R07-23）。一段会话一条通知；安卓的锁屏隐藏私密内容时，锁屏上只说有新消息。
- 会话的名称、规则和用户的设置从存档里读，用 `core/usir-store` 的 `SqlArchive::open_to_read`：在旁边只读地打开一份，看完就关，App 开着、在写也不碍事，也不替 App 建文件、升级表。怎样做的、什么时候答“没有”见 [ADR 0014](../adr/0014-local-archive.md)。
- iOS：通知扩展在 `app/ios/NotificationService/`。核心库自成一个框架 `UsirCore`（`app/ios/UsirCore/`，App 的 Xcode 工程里的一个目标），App 和扩展用同一份。
- Android：`app/rust_builder/android/` 的 `Notices.kt`，不经过 Flutter；收推送的代码调用它。
- 测试：`core/usir-notify/src/notice/tests.rs` 是写什么、不写什么；`tests/e2e/wp9/android_notice.sh` 在模拟器上结束 App，再有消息来，核对系统里通知的每一行字，每次手机编译都跑，登录和会话由调试包里的替身（`stand_in.rs`）写进手机。iOS 的扩展在模拟器上手动试过，在自己的进程里问得到核心库；系统收到推送时叫不叫得起它，要有苹果的开发者账号才能测。

桌面图标上有未读数了，有人 @ 你时另外出一条通知，正在看的会话不弹通知（R08-11）。做法和理由见 [ADR 0037](../adr/0037-the-number-on-the-icon.md)。

- 数字是存档里的未读，加上通知说过而存档里还没有的。后一种每条是存档旁边的一个空文件，名字是散列，App 同步、存好以后就删，所以 App 没有打开时数字会涨，在 App 里读过就减。App 和通知的代码用同一个函数算（`core/usir-core/src/online/announced.rs`），不用服务器的计数。
- 频道里有人 @ 你，或者群主和管理员 @ 了所有人：另外一条通知，不被后来的消息顶掉，默认只写“有人 @ 你”。
- App 在前台、那段会话的页面开着时不弹（`usir-ffi` 的 `Core::is_on_screen`），在别的页面上照常弹。
- 通知留到那段会话读完才收走（`PushApi.unreadAmong`），打开 App 不等于读过。不然照通知数数的桌面，图标上的数字会和 App 里的对不上。
- iOS 由扩展和 App 各自写。安卓上，小米、三星这些由桌面照通知自己数；华为、荣耀和 vivo 要告诉桌面，按查到的说明写了，还没有在真机上试过；OPPO 要向厂商申请，先不做，图标上是圆点。
- 测试：核心库的在 `online/announced.rs`、`online/tests/notices.rs` 和 `usir-notify` 的 `notice/tests.rs`；`tests/e2e/wp9/android_notice.sh` 从系统里读出每条通知代表几条；`tests/e2e/wp9/ios_notice.sh` 从 iOS 的桌面读出图标上的数字。

安卓的提醒走哪条路定下来了：先谷歌，再 UnifiedPush，都没有就由 App 自己保持连接，见 [ADR 0027](../adr/0027-push-on-android.md)。三条都在模拟器上试过。谷歌那一路也走加密的网页推送，不用 Firebase，谷歌看不到是哪个房间的哪条消息。国内各牌子的手机要在真机上量。

推送怎样登记也定下来了，App 登记推送的接口有了，也接上了登录（#430）。

- 约定是 [`contracts/events/push/README.md`](../../contracts/events/push/README.md)：安卓和苹果各写什么，手机收到什么。用 UnifiedPush 的手机一律经过项目方的网关；用户的推送服务不在网关的名单上时，登记当场报错，好告诉用户。
- `core/usir-notify/src/webpush.rs`：安卓收推送用的密钥由核心库生成、保管，推送也由它解开，Kotlin 和 Dart 拿不到密钥。
- `core/usir-notify/src/push.rs`：由手机给的推送标识写出登记，一台设备只留一条。谁登录就替谁登记，换手机时等接管完成；退出以后密钥就删掉。服务器连不上就过一阵再试，网络恢复时马上试；登记好以后每天核对一次，因为网关说手机不在了，服务器就会删掉登记。
- 界面和原生代码用 C1 的 `PushApi`，假的在 `app/lib/core_api/mock/mock_push.dart`。真的能登记、取消、看登记到哪一步；App 开着时来的推送要不要显示、点了提醒去哪个会话，等 WP3 的同步和 WP5、WP6 的列表。
- 测试：`core/usir-notify/tests/push.rs` 用假服务器，`tests/devserver.rs` 在开发服务器上从登记一直到推送到达网关的替身。

安卓手机收得到推送了。登录以后，App 向谷歌服务或 UnifiedPush 的分发应用要一个地址，交给服务器登记；推送来了显示一条通知，点了打开 App。App 被系统结束以后也收得到，大多不到两秒，数字在 ADR 0027 的“试验”里。

- 原生的一半在 `app/android/` 的 `org.usir.app.push`。`GooglePush` 和 `UnifiedPush` 要地址，只用系统的广播和一次服务调用，没有用两边的组件。`Arrival` 收推送，不启动 Flutter：核心库解开推送，App 在前台就交给 App，不在就去读那条消息，再由 `MessageNotice` 显示通知。
- App 没有打开时登记也不断（ADR 0027 第 8 条）：分发应用说地址变了，或者一天没有打开过 App，由手机的作业（`Registrar.kt`）请核心库告诉服务器，不启动 Flutter。模拟器上核对过：地址变了、服务器忘了这部手机、服务器一时答不上来，都自己接上；别的 App 冒充分发应用不算数。
- Dart 的一半是 `app/lib/platform/push.dart` 的 `PhonePush`。有账号在用、用户也准许显示通知，才去要地址；退出登录或用户不准了，就撤销。给页面用的有：点了通知要去的房间（`tapped`），为什么收不到（`problem`），手机上有哪几条路、用户选了哪条（`ways`、`choose`）。
- 开 App 时还没有网，要不到地址不算“收不到”（`problem` 不变）；连上账号的服务器以后自己再要一次，还要不到才报 `noService`。
- 国内几家厂商的手机很快结束不在屏幕上的 App，也不让它自己启动，除非用户在厂商自己的设置页里准许。`ways.maker` 说是哪一家：华为（含荣耀）、小米、OPPO（含一加、真我）、vivo、三星，别的是 `null`。`openMakersSettings` 打开那一页，打不开就打开系统里这个 App 的设置，好几家的开关从那里也找得到。只有三星公开了怎样打开，别家的名字是从网上收集的（`Maker.kt`），还没有在真手机上试过。
- 用户不准通知时，`openSettings` 直接打开这个 App 的通知设置。
- 通知里写什么见上面。App 在前台时来的，先问核心库要不要显示（`PushApi.received`）；它现在还答不出，所以只要不是在 App 里已经看过的，都显示。
- 别的 App 也能往这里发假的推送。不是用这个账号登记的公钥加密的，都打不开，丢掉，不显示通知。
- 测试：`tests/e2e/wp9/android_notice.sh` 在 App 结束以后送一条推送来，`android_system.sh` 有几步在 App 开着时送；推送由调试包里的替身照网关的样子加密。`app/test/platform/push_test.dart` 是 Dart 的一半。谷歌和 UnifiedPush 真的送来的，只在模拟器上手动试过，流水线里不连它们。

iPhone 的那一半也写好了，真的从苹果收到一条要等开发者账号，在那之前 `app/lib/main.dart` 的 `openPush` 在 iOS 上不打开它。登录以后，App 向苹果要这台手机的令牌，交给服务器登记；推送来了由系统显示通知，点了打开 App。

- 原生的一半是 `app/ios/Runner/PushChannel.swift`，Dart 的一半和安卓共用 `PhonePush`。苹果的推送服务只有一个，所以 `ways` 是空的，没有可选的。
- 令牌是苹果正式的，还是开发用的（sandbox），看随安装包来的描述文件；从 App Store 装的没有这个文件，用正式的。
- App 在前台时来的，先问核心库要不要显示，五秒没有答案就显示。App 到前台以后，通知栏里的都清掉，和安卓一样。
- 测试：`tests/e2e/wp9/ios_notice.sh` 在模拟器上准许通知，然后在 App 开着、在后台、没有运行时各送一条推送，点它，核对 App 知道是哪个房间。点系统界面的是 `ios_robot/`，一个小的 UI 测试程序，别的 iOS 脚本也能用。模拟的推送叫不起通知扩展，也不经过苹果。

没有谷歌服务、也没有装 UnifiedPush 分发应用的安卓手机，可以由 App 自己保持连接（ADR 0027 的第三条路），用户打开才有。App 没打开时，手机在一个前台服务里连着账号的服务器，来了消息就显示同样的通知；通知栏里一直有一条“保持连接”，这是安卓的规定。

- 问服务器的一半是 `core/usir-matrix/src/watch.rs`，不经过 SDK：不碰 App 的数据库，也拿不走服务器给 App 留着的设备间消息，所以 App 开着、关着都能用。接口是 C2 的 `Watch`。
- 什么时候问、断了怎么办在 `core/usir-notify/src/connection.rs`，不分平台，用假的钟测。手机睡着时等着服务器答，每 270 秒空答一次；失败以后等得一次比一次久，最多五分钟；换了网络马上再连。看到哪一条记在手机上，中断的时候来的消息，连上以后补上提醒。
- 安卓的一半是 `ConnectionService.kt`：前台服务、不让手机睡着的锁、闹钟、网络的变化、开机和更新 App 以后自己接上。登录失效了就停下，那条通知也消失。
- Dart 的一半在 `PhonePush`：`ways` 里多一条 `ownConnection`，只有用户选了才走；系统会让 App 睡着、消息要晚到时，`problem` 是 `heldBack`，`askToWorkAsleep` 打开系统的对话框，请用户准许。它不登记推送，`PushApi.state` 不知道有它。
- 测试：`core/usir-matrix/tests/watch.rs` 对着写好的应答，`tests/devserver/watch.rs` 在开发服务器上核对 App 自己的同步什么也没有少；`core/usir-notify/tests/connection.rs` 是循环；`android_notice.sh` 的后一半在模拟器上试睡着、省电模式、省流量模式、在 Wi-Fi 和移动网络之间来回换、断网、App 被系统结束、开机、更新 App、从最近任务里划掉以后再打开。

从用户注册到朋友发来消息，整条路都用真的走过了（2027-01-02，安卓的模拟器）：用户用的那个 App，两台真的服务器，朋友在另一台服务器上写消息。App 自己保持连接的那一路在安卓 7 和 16 上走，谷歌推送在 16 上，UnifiedPush 在 15 和 16 上，没有谷歌服务的手机也试了。App 关着、手机睡着、App 被系统结束以后都提醒，大多 1 到 3 秒，数字在 ADR 0027 的“试验”里。

- 每晚的测试是 `tests/e2e/wp9/android_friend.sh`，走 App 自己保持连接的那一路：照用户的步骤点，用邮箱注册，进朋友的社群，开私聊，关掉 App，然后核对系统里每条通知是哪个会话的、写了什么、代表几条，点通知打开那段私聊。朋友只有核心库，没有页面（`friend.py`）。另外两路要外面的推送服务，每晚不连，手动走的时候网关也是真的。
- 查出两处缺陷，都改好了。刚用过 App 就关掉，第一条提醒在安卓 16 上晚 8 到 11 秒：App 自己保持连接时，房间太忙会歇着不问，用户自己在 App 里做的事也被算了进去。装了 ntfy 这样的分发应用、没有打开过，登记看起来成了，其实一条也收不到：安卓不让它在后台开始保持连接；现在第一次登记以前，App 先让它到屏幕上一下。

App 的页面要用的手机功能有了，就是和 WP7 商定的 `SystemServices`（见下面），`UsirApp` 也知道手机用的是哪种网络了。Dart 的一半在 `app/lib/platform/` 的 `phone_services.dart` 和 `network.dart`，原生的一半在两个平台的 `SystemChannel`、`Links`、`FileDialogs`、`NetworkChannel`，另有 Android 的 `OwnerDialog.kt` 和 iOS 的 `ScreenCover.swift`。

- 点开的链接：Android 上先由没有界面的 `LinkActivity` 接，再转给唯一的 `MainActivity`。直接交给 `MainActivity` 的话，在浏览器里点一次链接就多开一个，两份核心库同时开同一份数据。iOS 上 `usir://` 和官网的链接都接。官网的域名在编译时从常量写进 App 的权限文件（`app/ios/Flutter/Constants.xcconfig`）；要有正式的域名，安装包又是用苹果的开发者账号签的，系统才会把官网的链接交给 App，所以这一半还没有在手机上试过。在模拟器上用本机的网站试通了（2026-12-30）：`/u`、`/c`、`/oidc` 三种交给 App，App 没有开着时也会打开，官网别的页面留在浏览器里。
- 离开和回来：在安卓上从第一页按返回键，和按主屏幕键一样，App 只退到后台，回来还是原来那一页（`MainActivity`）。不管它的话，页面会被结束，下次要从头启动：安卓 15 和更早是 Flutter 结束的；安卓 16 起由系统自己处理，从通知或链接打开的页面也会被结束。从最近任务里划掉 App、它自己的连接让进程留着时，在同一个进程里再打开也行，前一页要的东西还在等网络时也一样（核心库先关掉前一个，见 [wp3.md](wp3.md)）；`android_notice.sh` 连着试两次，都有一张图片在等，第二次还断着网。这样关掉再打开，模拟器上程序每次多占约 3 MB，不还（正式版连着关 12 次，2026-12-30）：99% 是模拟器自己的 OpenGL 驱动留着的，App、Flutter 和核心库的都还了。真手机用的是别的驱动，有了真手机再量一次。
- 藏起画面：Android 13 起截屏和最近任务分开设。更早的系统只有一个开关，在最近任务里藏起来，也就不能截屏了；安卓 7 上整个 App 不列在最近任务里（原因见下面“有些毛病是系统自己的”）。iOS 不让 App 挡住截屏，只能在最近任务里、有人录屏或投屏时盖住画面；录屏时写明为什么看不到。
- 用谷歌或苹果登录：iOS 上的苹果登录和安卓商店版上的谷歌登录用手机自己的登录窗口（`AppleLogin.swift`，`src/store/` 里的 `GoogleLogin.kt`），别的走网页；窗口给不出令牌时也走网页。官网版里没有谷歌的窗口，它是闭源的。做法和理由见 [ADR 0034](../adr/0034-logging-in-with-the-phones-dialogs.md)。
- 登录网页：iOS 用系统的登录窗口。安卓的浏览器支持 Auth Tab 时，回调直接还给 App（`LoginPage.kt`）；这两种，用户关掉时 App 都知道。安卓别的浏览器用标签页，用户关掉时没有人告诉 App。
- 复制的密码：iOS 不同步到别的设备，五分钟后清掉。Android 标成机密；系统到 13 才在一小时后自己清掉，而有些 App 一打开就读剪贴板，所以用户去过密码管理器再回到 App 时就拿掉，没有离开过就过五分钟。用户后来复制的别的东西不动（`SecretClip.kt`）。
- 存取文件：Android 边读边写，超过上限就停，出错时删掉写了一半的。iOS 由系统复制，同一部手机里复制多大的文件都是一下子的事，也不多占地方。文件名可能是别人起的，存之前去掉里面的“/”这一类字符，写不到别的目录去。
- 选图：用手机自己的选图界面，App 不要相册权限，只看得到用户选的。Android 13 之前的手机没有这个界面时，用系统选文件的界面。头像拿到的是原来的文件。发图片时一次选几张，每张复制一份放进缓存目录：JPEG、PNG、WebP、GIF 原样复制，别的格式（iPhone 的 HEIC）转成 JPEG，Android 9 起才能转；读不出的只报数目。
- 网络：没有网络、Wi-Fi、移动网络这几种变化报给核心库。从一个 Wi-Fi 换到另一个、开关 VPN 时种类没有变，就先报一次“没有网络”再报新的，核心库才知道原来的连接断了（ADR 0028）。旧网络上的连接由 App 先断开，再报：苹果的系统不断开它们，重新问的那一次走进去，要 15 到 21 秒才又收得到、发得出（WP0 在电脑上量的，2027-01-02），断开以后同样的量法是 0.2 秒；安卓的系统过一阵才断开，回到 Wi-Fi 以后旧的连接还接着走流量。App 和自己之间的、连到同一个局域网里别的手机的（面对面换手机）、私聊直连用的 UDP 都不动。
- 扫二维码：Android 直接用系统的相机接口（Camera2），二维码用 ZXing 读，不用谷歌闭源的 ML Kit，直装版和商店版是同一份代码。iOS 用系统自带的识别。画面不保存，也不离开手机，页面拿到的只有码里的文字；用户在屏幕上看不见的码不算。App 到了后台相机就关掉，回来接着扫。手机横过来、倒过来，画面都是正的（2026-12-30 在安卓 7、9、10、16 的模拟器上，四个方向都看过）。
- 录音和放语音：录成单声道的 AAC，一分钟约 240 KB，每十分之一秒告诉页面一次有多响。来电话、App 到了后台、手机快满时录音自己停下，录到的留着。放的时候只在内存里，不写成文件。同一时间只有一个在录或在放，别的 App 先安静，完了再接着响。
- 把图片存进相册：放在相册里自己的一格，App 看不到别的照片。Android 10 起不用权限；更早的 Android 和 iOS 第一次由系统问用户。
- 打开收到的文件：Android 交给能打开它的 App，只让它读这一个文件；没有这样的 App 时告诉页面，安装包一律不交。iOS 用系统的预览，预览不了的给出分享菜单。
- 测试：`tests/e2e/wp9/android_system.sh` 在模拟器上点链接、按返回键一页页退回直到离开 App、看截屏和最近任务、输密码、选图、把图片存进相册、存取文件、打开文件、扫码、录一段再放出来、断网再连上（旧网络上的连接断开，别的不动），每次手机编译都跑，模拟器的相机对着 `pictures.py` 画的二维码。`tests/e2e/wp9/ios_system.sh` 在 iOS 模拟器上试链接、录音、存进相册、剪贴板、手机丢掉一个地址（那里的连接断开，别的不动）和打开文件。`app/test/platform/` 里是 Dart 的一半。

从官网安装的安卓 App 会自己检查和安装更新了（R08-15），页面由 WP7 做。做法和理由见 [ADR 0032](../adr/0032-updates-of-the-website-app.md)，威胁和剩下的风险见 [wp9-updates](../threat-models/wp9-updates.md)。

- 编译时写了 `--dart-define=USIR_WEBSITE=true` 的是官网版；不写的是商店版，里面没有这段代码，也没有安装应用的权限，由 `app/android/check_release.sh` 核对。
- 核心库的 `core/usir-update` 每天看一次官网上签过名的[版本清单](../../contracts/formats/android-release.md)，下载新的安装包，断了接着下，核对过才交出去。官网的构建和它读同一份测试向量。
- Dart 的一半是 `app/lib/platform/updates.dart` 的 `AppUpdates`，给页面用的有：有没有新版本（`newest`），现在就看一次（`look`），下载并安装（`update`），下载了多少（`progress`）。原生的一半是 `app/android/app/src/website/` 里的 `UpdateChannel.kt`，只把 U社 自己的安装包交给系统。
- 仓库里的发布公钥是占位的，它的私钥谁都算得出来，测试用它签清单。换成正式的以后，`android_update.sh` 编那两个版本以前自己换回占位的，收尾时还原。
- 测试：`tests/e2e/wp9/android_update.sh` 在模拟器上从版本 1 更新到版本 2，中途断一次；另外试两个冒充的包，换了包名的 App 不交，换了签名的系统不收。

两个商店的规定对着现在的 App 看过一遍了（R15-32），写在[验证报告 15](../verification/15-app-store-review.md)。要确认的四种做法里，只有“密钥身份只在 App 里注销”照 Google Play 写的过不了。报告里还有最可能被退回的六处，和提交前要准备什么、由谁准备。真的提交要等两个商店的开发者账号。

苹果收安装包时要核对的隐私清单有了，App、通知扩展和核心库各一份 `PrivacyInfo.xcprivacy`：收集哪些数据，苹果列出的那几类函数用了哪些、为什么用。收集哪些照[两个商店的隐私问卷](../stores/privacy.md)写，那里也有问卷里每一项怎样答。`app/ios/check_privacy.py` 核对编好的 App 调用的函数都写明了；核心库升级以后多用了哪一类，它会说出来。

交给苹果的那一份 App 里有什么，每晚由 `app/ios/check_release.py` 核对：只给 iPhone 用；向用户要的权限不多不少，每一样都用中英文写明做什么用；通知扩展和 App 的版本一样；核心库只有一份，只露出 Dart 和 Swift 要用的函数；没有哪个程序被拿掉了 Swift 的名字，苹果的工具拿掉它们时可能弄坏程序，App 在哪台 iPhone 上都打不开（`app/ios/Flutter/Release.xcconfig` 的 `STRIP_SWIFT_SYMBOLS`）。

安卓的发布流水线有了第一稿（`.github/workflows/app-release.yml`）：编译和签名分成两个任务，签名的密钥在 GitHub 的受保护环境里，编译时跑的代码碰不到；官网版的版本清单由项目方在自己的电脑上签。做法和理由见 [ADR 0035](../adr/0035-releases-of-the-app.md)，每一步谁做什么见[发布 App](../../app/release/README.md)。用临时密钥在 GitHub 上试过；真的发一版，要等项目方的密钥，和 `contracts/constants.yaml` 里正式的名字、签名的公钥、安装包的证书指纹。

正式的安装包每晚在模拟器上打开一次：商店版、官网版和测量 App（`tests/e2e/wp9/android_release.sh`）。别的测试开的都是调试版，而且是给电脑的芯片（x86_64）编的；正式版里 R8 删掉、改名了一部分代码，Dart 也提前编成了手机芯片（arm64）的机器码，模拟器能翻译着跑。再用同样的编法跑一遍自检和 HTTPS 测试，看核心库按名字找的 Kotlin 代码、手机的安全存储和证书检查在正式版里真的能用。2026-12-24 第一次打开就查出 arm64 的包打不开，是 Rust 1.98 以前的编译器的错（`core/rust-toolchain.toml`）。

安装包里最占地方的是核心库，到 2026-12-30 六天里大了五分之一。库里七成的代码出自 15 个 crate（Matrix SDK、ruma 和我们自己的几个），做的事都在等网络、等磁盘或等用户，正式版里它们就编得小一点（`core/Cargo.toml` 的 `[profile.release.package]`）；别的照旧编得快，加密、SQLite、图片、备份和直连都不在里面。加载时要填的地址表也换成安卓 6 起认得的短格式（`core/usir-ffi/build.rs`）。给电脑的芯片编的核心库从 93.5 MB 减到 63.2 MB，压缩以后从 35.1 MB 减到 24.3 MB。量过：备份、直连传文件、第一次同步一样快；由恢复口令算密钥、加密解密一条消息、取五千人的名单慢一到两成，本来都不到半秒。默认编小、只挑一些编得快，反而不行：加密的代码是在用它的 crate 里编出来的，备份图片慢了一半。

从谷歌商店装的 App 是谷歌从 `.aab` 里按手机现拼的，[默认只带手机设置的那几种语言](https://developer.android.com/guide/app-bundle/configure-base)。通知的文字在 Kotlin 那边，跟的是 App 里选的语言：手机是英文、App 里选了中文，中文就不在手机上，通知会变成英文。所以 `app/android/app/build.gradle.kts` 让每台手机都带齐两种语言，`check_release.sh --bundle` 核对。

App 离开屏幕以后，iOS 冻住它之前，核心库先写完、停下，不然系统会结束 App。做法和理由见 [ADR 0028](../adr/0028-sync-loop.md) 第 14 条。

- iOS 的 `BackgroundChannel.swift` 在 App 离开屏幕时向系统要后台时间，Dart 的 `app/lib/platform/background.dart` 叫核心库停下（`UsirApp.restInBackground`），停好了再告诉系统。系统说时间快到了还没有停好的，再叫它马上停（`UsirApp.restAtOnce`）。`openCore()` 里已经接上，页面不用管。
- 测试：`tests/e2e/wp9/ios_system.sh` 在 iOS 模拟器上离开 App 两次，每次半分钟多。一次看它自己停好了、告诉了系统；一次 App 装作什么也没做，看系统说时间快到了以后，它是不是马上停好。看的是先后，不是用了多少秒：GitHub 的苹果机器有时很忙，后台的 App 的计时器能晚半分钟，原来的测试就在那时失败（#1324）。测试自己数着 App 有多久一点时间也没有轮到：超过两秒的那一次看不出来，再离开一次；一直轮得到却没有停好，当场就算失败。系统约在第 35 秒结束没有说停好的 App，所以第 30 秒就把它叫回来。机器忙到来不及叫回来的（#1730），`tests/e2e/wp9/ios_fate.py` 从系统的日志里看它听到催促以后还有过多少时间：几乎没有就从头再来，最多三遍；够它停好的，是 App 的错。
- 模拟器从来不为这个结束 App。有了真的 iPhone，要看“设置”里“分析与改进”的崩溃报告有没有 `0xdead10cc`。
- 离开的时候有人说了话，回来马上看得到：`app/integration_test/away_test.dart` 对着真的服务器试，每次离开半分钟多，连着三次，每晚在 iPhone 模拟器上跑（见下一段）。

iPhone 的 App 对着真的服务器也走过了（2027-01-02，模拟器）：注册、三种登录、三个标签页，两台服务器上的两个人在社群里碰头再私聊，和安卓上每晚跑的是同两份测试。以前 iPhone 上只接过 Mock 核心。GitHub 的苹果机器上没有容器，所以 `tests/e2e/wp9/servers.py` 照开发环境的设置，把两台服务器直接起在 Mac 上；别的机器上没有容器时也能用它。每晚由 `tests/e2e/wp9/ios_server.sh` 跑。

任何人都能照着文档从源码编出自己的 App 了（R15-15），步骤在 [docs/building.md](../building.md)：装什么、怎样编、怎样签名装到手机上、怎样改成自己的 App、自己编的 App 少了什么。

- 安卓的一节由 `tests/e2e/wp9/building.sh` 每月照原样跑一遍，在一台什么都没装的 Ubuntu 24.04 里从取源码做到编出安装包，4 核的机器上约 17 分钟（`.github/workflows/building.yml`）。
- 包名只写在 `contracts/constants.yaml` 的 `app_id`，安卓和 iOS 的工程、权限文件、Swift、核心库和手机上的测试脚本都从生成的文件里取，改一处就都改了。

模拟器上的测试在各版安卓上跑（`tools/ci/android-emulator.sh`）：平时是安卓 16，App 是照它编的（Flutter 的 `targetSdkVersion`），系统有些新规矩只对这样的 App、在这一版以上才执行；每晚再跑两版，安卓 7.0，App 支持的最低一版，和安卓 8 到 15 里的一版，八天轮完。各版系统有自己的毛病（见下一段），只在安卓 16 上试看不出来。云备份和换机迁移从安卓 10 起才试，更早的系统镜像里没有测试用的备份接收方。内存页是 16 KB 的安卓 16 上（镜像 `google_apis_ps16k`）整套测试过了一遍，它要的内存多，模拟器给 6 GB 才够，4 GB 时系统会结束 App；平时不用它，由 `app/android/check_release.sh` 核对每个安装包能在那种手机上打开。安卓 17 的模拟器还用不了：2026-12-24 和 12-30 各试了当时最新的系统镜像，它自己的画面程序过十几秒到半分钟就退一次，换哪种画图方式、哪一版模拟器都一样，和装了什么 App 无关。模拟器里的安卓偶尔也自己崩：2027-01-02 在安卓 7 上，打开刚更新的 App 时，画屏幕的系统进程崩了，App 跟着没了。测试脚本从系统的崩溃清单里认得出这种情形，只在这时从头再来一遍。

iOS 的模拟器平时是 Xcode 自带的那一版（2026 年 12 月是 iOS 26.5）。App 支持的最低一版是 iOS 15，苹果的机器少，不每晚试，要试的时候手动触发 `mobile-build`，`ios` 填 `15.5`：Xcode 自己不给 iOS 16 以前的模拟器，这一步用 `xcodes` 从苹果那里取，约十分钟。2026-12-28 在 iOS 15.5（iPhone 8）上把自检、整条注册流程、手机功能、通知和手机上留下什么都走了一遍，全过。动到 `app/ios/` 里新的系统接口，或者换 Flutter、Xcode 的版本以后，再试一次。

有些毛病是系统自己的，只在个别版本、个别厂家的手机上才有。用 AndroidX 的 App 由它绕开，它的发行说明里写着哪一版上怎样错；我们直接用系统的接口，要自己绕。2026-12-25 对着说明看了一遍，又在安卓 7 到 15 的模拟器上逐版试，绕开了这几处：

- 安卓 7：不许拍 App 的画面以后，最近任务里不是空白，而是留着上一次拍到的那张，打开 App 锁以前的内容还看得见。现在 App 藏起来时整个不列在里面。
- 安卓 10：没有指纹硬件的手机上，系统的指纹对话框[转不到输密码](https://developer.android.com/jetpack/androidx/releases/biometric)，根本不出来，`confirmOwner` 总是不成。安卓 11 起才用它，更早的打开系统的锁屏密码页面。
- 安卓 11：App 启动时手机的代理设置正好在变，系统会从此[不让它看网络的变化](https://issuetracker.google.com/issues/175055271)，一问就抛出错误，App 自己的那条连接就一启动便闪退。现在当作有网，连不上时它自己会再试。
- 安卓 9：相机比较旧的手机开着“勿扰”时，打开相机会抛出[没有写在接口文档里的错误](https://developer.android.com/jetpack/androidx/releases/camera)，一扫码就闪退。现在凡是打不开都告诉用户。
- 安卓 16：App 每问一次相机，系统都把 App 的任务过一遍，碰上一个刚结束的就抛出错误（`Unable to find task ID`）。链接是经 `LinkActivity` 打开的，它自己有一个任务，把人带回 App 的那一刻正好结束，所以点链接回到扫码的页面，偶尔会说相机打不开（#1406）。现在马上再问一遍，最多问五遍。安卓 7 上把 App 移出最近任务时，也会碰上刚结束的任务，跳过它。
- 系统管相机的那一部分崩溃以后，有一两秒一个相机也列不出来。以前这时打开扫码的页面会说这台手机没有能用的相机，现在三秒里再看几次，还是没有才这样说。
- 有些厂家的手机上，系统的作业服务会抛出错误，见 ADR 0027；安全硬件忙，或者偶尔出错时，过一会儿再试，见 ADR 0018。
- 录音时手机的声音服务正好崩溃，就当作录音结束。

旧系统上没有的函数，多半只在出了错的时候才用到，模拟器上的测试走不到。安卓自带的检查工具（lint）看得出来：`app/android/lint.sh`，`mobile-build` 编安装包之前跑一遍，商店版和官网版都查，查出来的都算错。2026-12-30 第一次跑就有一处：把文件另存到存储卡、最后写盘失败时，安卓 10 和更旧的手机上 App 会闪退，不会说没有存好。

App 漏关的文件、漏掉的页面和服务，也由安卓自己报告：调试版打开它的 StrictMode（`StrictStandIn.kt`），`android_system.sh` 把手机功能都用过一遍以后，先故意漏一处，确认安卓会说，再看有没有别的（`left_open.py`）。2026-12-30 第一次看，安卓 16 和 10 上都没有。

“关于”里的开源许可页列出了核心库里的第三方代码（R15-02）：三百多个 Rust 组件，SQLCipher、OpenSSL 和 AWS-LC，Rust 的标准库，和安卓那一半用到的库。原来只有 Flutter 和 Dart 的包。

- `app/licenses/notices.py` 按 `core/Cargo.lock` 生成 `app/rust_builder/NOTICES`，编译时 Flutter 自己把它收进许可页，页面不用改。改了核心库的依赖要重新生成，`core / deps` 会核对。
- 一个组件有几种许可可选时用 Apache-2.0，全文只放一份；MPL-2.0 的写明源码在哪里。没有带许可全文的组件用标准的文本，加上它写的作者。
- 商店版里谷歌的闭源组件自己也用了开源代码，许可放在谷歌的包里。`app/android/app/build.gradle.kts` 编译时取出来，`app/lib/platform/notices_of_google.dart` 交给许可页。官网版没有这些组件，也没有这一份。
- 测试：`tools/tests/test_notices.py`、`app/test/platform/notices_of_google_test.dart`；`app/android/check_release.sh` 看编好的安装包里有没有。

私聊和社群可以设成免打扰了（R08-10、R08-11），核心库的一半由 WP3 审，页面 WP8 早先做好了。做法和理由见 [ADR 0039](../adr/0039-muted-conversations.md)。

- 每个免打扰的房间在账号的推送规则里有一条，写法见 [C6 推送的约定](../../contracts/events/push/README.md#免打扰)。服务器照它不推送，手机不会被叫醒。不加密的社群里 @ 自己的照样推，用户可以关掉；加密的社群里服务器看不到谁被提到，没有这个选择。
- 没有网时改了也马上算数，连上以后写到服务器。社群的频道跟着社群走，退出、被移出、解散和删除以后规则收走。
- 免打扰的会话不算进图标上的数字；服务器还不知道的时候推送来了，也不显示。
- 代码在 `core/usir-core/src/online/quiet.rs`。测试在它旁边的 `quiet/rooms.rs` 和 `tests/quiet.rs`；`core/usir-core/tests/devserver/quiet.rs` 对着真的服务器看推送网关收到了哪几条。

提交两个商店要的材料写好了第一稿，在 [docs/stores/](../stores/README.md)：商店页面上的文字（中英文）、年龄分级、出口合规、前台服务的申报、给审核的说明。账号到了照着抄。还差要官方服务器才做得了的：审核用的账号、前台服务的视频。

- 测试：`app/test/stores/listing_test.dart` 核对每一段放不放得下、有没有商店不许写的词，说到的页面和按钮跟 App 里是不是一样的叫法。App 的文字改了，这里会失败。
- 截图由流水线 store-pictures 在两个模拟器上截，中英文各六张，提交之前手动触发一次；`app/test/stores/pictures_test.dart` 看着这些页面都打得开。谷歌另外要的图标和宣传图在 `docs/stores/google/`，由测试画。
- 安装包里的权限逐个写在 `app/android/check_release.sh` 里，多一个少一个都停下，因为每一个都要跟商店说得清。
- iOS 只编 iPhone 版。

## 下一步

- 图标上的数字在各家的真机上看：华为、荣耀、vivo、小米、三星、OPPO。由测试者用测量 App 看，见验证报告 12。
- 把测量 App 发到测试者手里（流水线 `measuring-app.yml` 试过了，步骤见[发布 App](../../app/release/README.md#给测试者的测量-app)，等测试的签名密钥和测试服务器）：在国内的安卓手机上量提醒的三条路，数据写进验证报告 12；量直连，数据给 WP5 写进验证报告 02。
- 相机和录音在真机上试：iPhone 的模拟器没有相机，模拟器的麦克风里只有静音。
- iOS 的测试版和发布进流水线，等苹果开发者账号；`contracts/constants.yaml` 里也还差苹果的 Team ID。
- 提交商店要的几样（报告 15）：`Info.plist` 里的 `ITSAppUsesNonExemptEncryption`，等项目方定要不要在法国上架；安卓前台服务的视频，等测试服务器。

开启之前积下的约定变更看过了，现在的代码都不用改。做到相应的部分时照办：

- 链接（C7 `links.md`，#194、#452）：App 登记官网域名下 `/u`、`/c`、`/oidc` 的整段路径，不用前缀，以及 `usir://` 的 `u`、`c`、`m`、`oidc` 四种。点开的链接原样交给 `open_link`，入口是“点开的链接”。
- 备份文件和密钥文件（C7 `backup.md`，#558）经系统的文件选择器存取：注册时要读回刚存下的密钥文件来核对，导入要从头到尾读两遍，所以选来的文件要能重新打开、边读边处理；解密后的内容不写到磁盘上；默认的文件名不带账号 ID。
- 安卓的版本清单是签名对象，照 C7 `signing.md` 的规则核对，嵌套最多 128 层（#263）。
- 服务器名只认小写（#471）。
- 密钥身份和身份核对的几条（#173、#417、#584）WP9 不实现，不受影响。
- 系统交给 App 的链接，调用 `open_link` 时入口填 `Opened`；当面核对和迁移的页面只用相机，从图片里认出来的码按 `Scan` 交（#608、#629）。
- 没有设 App 锁的，要先过锁的操作用手机自己的解锁来验证（#629），见下面和 WP7 商定的 `confirmOwner`。

App 的页面要用的手机功能，接口是 `app/lib/shell/system_services.dart` 的 `SystemServices`（WP7 定义），由 WP9 在 `app/lib/platform/` 里实现，2026-12-23 商定，都照做了：

- `hideScreen`：不让截屏，也不让多任务界面里看到内容。进出的次数由 WP7 的页面数，这里不数。
- 文件：选来的文件边读边复制，超过上限就停；另存只有完整写完才算成功，出错时删掉写了一半的。
- 用谷歌或苹果登录：没有组件可用和别的错误都改走网页，只有用户自己关掉的不改。客户端的编号是 App 的常量，每台服务器都一样。
- 打开登录网页；点开的链接在页面开始听之前先存着，App 恢复时系统重复给的那一次不要。
- `confirmOwner`：用手机的解锁方式确认是机主，手机没有设锁屏的说明没有。
- 复制密码和恢复密钥时标成机密：Android 的浮窗不显示内容，iOS 不同步到别的设备，过一阵自动清掉。
- 网络变化由 WP9 直接告诉核心库（`UsirApp.setNetwork`），不经过页面。

## 已经达到的验收标准

凭自动测试就能判定的四条：

- 默认情况下通知只显示会话的名称，用户在设置里打开之后才显示发送人和内容预览：`core/usir-notify/src/notice/tests.rs`，`src/entry.rs` 的 `a_notice_says_as_much_as_the_user_wants`；`tests/e2e/wp9/android_notice.sh` 从系统里读出通知的每一行字；设置的页面在 `app/test/features/me/notifications_page_test.dart`。
- 官网版在版本清单验签失败或安装包哈希不符时拒绝安装，更换发布密钥的清单通过测试向量，商店版里没有更新代码、也不申请安装权限：`core/usir-update` 的 `only_the_project_can_offer_an_update`、`takes_no_other_package`、`a_new_release_key_takes_the_place_of_the_old_one`，测试向量 `contracts/testvectors/android-release/`，模拟器上的 `tests/e2e/wp9/android_update.sh`，编好的两种安装包由 `app/android/check_release.sh` 核对。
- 官网版的依赖里没有闭源组件，商店版的闭源组件限于名单里列出的谷歌组件：CI 的 `licenses / the app's dependencies`（`tools/ci/app_licenses.py`，名单在 `app/licenses/gradle.yaml`）。
- 免打扰的会话不产生推送；不加密的社群里选了有人 @ 自己时仍然提醒之后，只有提到自己的消息产生推送：`core/usir-core/tests/devserver/quiet.rs` 对着真的服务器看推送网关收到了哪几条，手机这一半在 `core/usir-core/src/online/tests/quiet.rs`。

做好了，模拟器或者替身上试过，还差真手机、账号或网站的：

| 验收标准 | 现在 | 还差 |
| --- | --- | --- |
| App 在后台或被系统结束后仍能收到提醒；网关收到的内容里没有正文和未读数 | 安卓的三条路在模拟器上都收得到；从登记到网关的替身，`core/usir-notify/tests/devserver.rs` 核对送出去的内容 | 苹果的开发者账号；国内各牌子的安卓手机 |
| iOS 通知扩展的内存低于上限；失败时退回通用提醒；App 和扩展同时读写不损坏 | 模拟器上最多 21.3 MB，上限约 24 MB；后两样有测试（ADR 0023） | 真的 iPhone 上量一次 |
| 数据库密钥只在安全硬件里，不经过 Dart，不出现在日志和备份里 | 核心库直接交给手机系统存取，C1 里没有它；安卓的备份在模拟器上核对过；测量 App 的第一页和交出来的结果里写着密钥是不是在安全硬件里（`key_in_hardware`） | 测试者各自的安卓手机上交出来的结果；用电脑备份一次 iPhone |
| 图标上的未读数和 App 里的一致 | 数得对，两个平台的模拟器上核对过（ADR 0037）；测量 App 请测试者看一眼桌面，答案写进交出来的结果（`icon_shows`） | 华为、荣耀、vivo、小米、三星的手机上交出来的结果 |
| 没有谷歌服务的安卓用 UnifiedPush，或者 App 自己保持连接，说明局限 | 在模拟器上试过，页面上写明了 | 测试服务器上的转发网关；国内的手机 |
| 安卓和 iOS 的云备份都不包含 App 的数据 | 安卓：`tests/e2e/wp9/android_backup.sh`，云备份和换机都试 | 真的 iPhone |
| 两种链接在 App 已安装时直接打开对应的页面 | `usir://` 在两个平台上，官网的链接在安卓上和 iPhone 的模拟器上（本机的网站）试过 | 正式的域名和苹果账号 |
| Apple 和 Google 登录用手机的组件，没有时走网页，登录后回到 App | 网页的走得完；组件接好了（ADR 0034） | 两家的客户端编号 |
| 测量 App 发到测试者手里，数据可以导出 | 五样都做好了，每晚编出安卓的安装包 | 测试服务器和测试者；iPhone 的要账号 |
| CI 产出签好名的安装包；第三方照文档编得出 App | 文档由 `tests/e2e/wp9/building.sh` 每月照做一遍；安卓的发布流水线用临时的密钥试过（ADR 0035） | 正式的签名密钥；iOS 的要账号 |
| 两个商店审核的材料齐全，审核的结论写进报告 | 材料写好了第一稿（`docs/stores/`） | 两个商店的账号，官方服务器，审核 |

## 只能在真手机上核对的

到 2027-01-02，下面这些一样都没有在真手机上验过。有了手机，照右边一栏做：

| 要核对的 | 模拟器上看过的 | 在真手机上 |
| --- | --- | --- |
| 安卓：数据库的密钥在安全硬件里 | 密钥由系统的安全存储保管；模拟器没有安全硬件 | 看测量 App 的第一页，交出来的结果里也有（`key_in_hardware`） |
| 安卓：华为、荣耀、小米、OPPO、vivo、三星这些手机，App 关着时收不收得到提醒，晚多久 | 原样的系统上三条路都收得到：自己保持连接在安卓 7 到 16 上，谷歌推送和 UnifiedPush 在 15 和 16 上 | 测量 App 的“消息提醒”，每条路量一天，写进验证报告 12 |
| 安卓：图标上的数字，各家的桌面显示不显示 | 交给系统的数是对的（ADR 0037） | 测量 App 里“图标上的数字”，看一眼桌面，不到一分钟 |
| 安卓：各家自己的换机工具不带走 App 的数据 | 安卓自带的云备份和换机不带走 | 用厂商的工具换一次机 |
| iPhone：真的从苹果收到推送，收到时 App 关着也提醒（要开发者账号） | 系统里送来的推送，App 开着、在后台、没有运行时都提醒 | 两部手机互发一条 |
| iPhone：通知扩展的内存低于上限 | 最多 21.3 MB，上限约 24 MB（ADR 0023） | 收一条推送时用 Xcode 看一眼 |
| iPhone：iCloud 和电脑上的备份里没有 App 的数据；卸载再装，原来的密钥不在了 | 放数据的目录都标了不备份；卸载再装，密钥不在了 | 用电脑备份一次，翻一遍备份；卸载再装一次 |
| 两个平台：开着 App 换网络，马上又收得到、发得出 | 安卓的模拟器关掉、打开 Wi-Fi，朋友的消息都在 2 秒左右到，App 不再走流量；iPhone 的模拟器和电脑用同一个网络，换不了；每晚给 Mac 多加一个地址、让服务器在那里，再拿走它，就像手机丢了一个网络：App 自己断开旧连接，朋友的消息 1 秒左右到 | 关掉 Wi-Fi，再打开，再走到 Wi-Fi 快收不到的地方，各看几秒里又收得到消息 |
| 两个平台：相机扫码、录音 | 安卓的模拟器对着一张画好的二维码扫得出；iPhone 的模拟器没有相机，模拟器的麦克风里只有静音 | 扫一次码，录一段音听一遍 |
| 两个平台：反复关掉、打开 App，内存不涨 | 每次多 3 MB，99% 是模拟器自己的图形驱动留着的 | 来回十次，用系统的工具看一眼 |

## 正在等什么

现在什么也不等。苹果和谷歌的开发者账号、签名密钥、测试者和真手机，等项目做出来再说；到位之前用推送的替身，别的工作不受影响。以后要用账号的：测量 App 经 TestFlight 发给测试者、iPhone 上推送的实测、向苹果申请通知过滤权限。安卓的推送不用账号，Firebase 项目不用建了（ADR 0027）。

## 需要的真实凭据

暂时没有放进来的。以后要用、由项目方放进 GitHub 受保护环境的：

- 苹果开发者账号的 Team ID 和签名用的证书、描述文件（iOS 的测试版和发布）。账号里还要登记 App 组 `group.org.usir.app`，发布之后不能再改名；App 的编号要打开推送（Push Notifications）和“通过 Apple 登录”（Sign in with Apple）；
- 谷歌的网页客户端编号（`contracts/constants.yaml` 的 `google_web_client_id`），和同一个项目里登记的安卓客户端：写上包名和安装包签名证书的 SHA-1。App 里只写前一个，没有登记后一个，谷歌的登录窗口打不开；
- Android 安装包的签名密钥，和上传到 Google Play 的密钥（[发布 App](../../app/release/README.md)的“第一次”）。给版本清单签名的发布密钥不放进 GitHub，只在项目方自己的电脑上；
- 测量 App 的签名密钥，和正式的分开，放进环境 `app-testing`（把测量 App 发给测试者之前，约十分钟，[怎样做](../../app/release/README.md#给测试者的测量-app)）。没有它，每次编出来的签名都不一样，测试者装新的一版要先卸载旧的。

推送网关用的服务器密钥（苹果的推送密钥，和网关自己的 VAPID 密钥）只留在官方服务器上，见 [wp1.md](wp1.md)。

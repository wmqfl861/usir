# WP9 消息提醒、平台集成与发布

- 阶段：第一阶段（到 G1）
- 更新时间：2026-12-23

## 做到哪一步

2026-12-23 开启。

Android 上核心库连得上 HTTPS 服务器了，由系统校验证书（#74）。

- 新的 crate `core/usir-platform`：手机系统直接给核心库的东西，不经过 Dart，这样通知的后台服务和通知扩展与 App 用同一份。
- Kotlin 这一边在 `app/rust_builder/android/`：`CoreLibrary` 加载核心库、交给它应用的 `Context`，插件在 Dart 代码运行之前调用；`CertificateVerifier` 用系统的信任管理器校验证书。没有用 `rustls-platform-verifier` 自带的组件，因为它连不上放吊销列表的主机时会拒绝好的证书，还信任用户自己装的 CA。做法、理由和剩下的风险见 [ADR 0016](../adr/0016-android-certificate-checks.md)。
- App 的发布包原来没有 `INTERNET` 权限（只有调试包有），已补上。网络安全配置写明只信任系统自带的 CA；Android 7 上另外带一份 Let's Encrypt 的根证书，那时的系统还没有它，而服务器的证书几乎都来自 Let's Encrypt。
- 自检（`runSelfcheck`）可以带一台服务器的地址，多做一次 HTTPS 请求；不带时照旧不联网。
- 测试：
  - `tests/e2e/wp9/android_https.sh` 在模拟器上跑 `app/integration_test/https_test.dart`：一台证书没有问题的服务器，六台证书各错一处的（名字不对、过期、自签、CA 只装在用户的证书库里、缺中间证书、只能给客户端用）。每次合并到主干后由手机编译流水线运行。
  - `app/android/check_release.sh` 核对两个发布包里权限、JNI 要用的类和函数都在，也由手机编译流水线运行。
  - `usir-platform` 的测试在 `rustls-platform-verifier` 换版本时失败，提醒对照接口。

App 的数据和密钥有了地方放（R11-17、R11-18），做法、理由和剩下的风险见 [ADR 0018](../adr/0018-on-device-storage.md)。

- 数据目录由原生代码定，Dart 用 `app/lib/platform/data_directory.dart` 问。Android 上是系统从不备份的目录，清单另外关掉云备份和换机迁移；iOS 上是 App 组的共享容器，通知扩展以后读同一份，标上不备份。
- `usir_platform::secret_store()` 是 `SecretStore` 的原生实现：Android 的密钥用 Keystore 里导不出来的密钥加密后存成文件，iOS 的在钥匙串里。手机重启后从第一次解锁起读得到，卸载就没有了。
- 测试：自检（`runSelfcheck`）多一步，在模拟器上存、换、删一个秘密；`tests/e2e/wp9/android_backup.sh` 在 Android 模拟器上各做一次云备份和换机迁移，核对 App 的文件一个也不在里面。两样都在手机编译流水线里。

## 下一步

1. `usir-notify` 经 UniFFI 接进 Swift 和 Kotlin，通知扩展的外壳；实测扩展取回并解密一条消息的内存，以及主程序和扩展同时读写存储。iOS 进后台时向系统要几秒，等核心库把数据写完再挂起，否则系统会结束 App（ADR 0018 的“影响”）。
2. 推送的约定（C6）和 `PushApi` 的签名，登记推送的附加字段（#430）。
3. 测量 App：推送到达、直连、从大陆连接、本地存档四页，结果写成和 `tests/e2e/wp1/mainland_probe.py` 一样的 JSON 行（#133），存档一页照 `core/usir-store/examples/archive_bench.rs` 的步骤。
4. 三种提醒通道的原型，选定国内安卓手机的路线。

开启之前积下的约定变更看过了，现在的代码都不用改。做到相应的部分时照办：

- 链接（C7 `links.md`，#194、#452）：App 登记官网域名下 `/u`、`/c`、`/oidc` 的整段路径，不用前缀，以及 `usir://` 的 `u`、`c`、`m`、`oidc` 四种。点开的链接原样交给 `open_link`，入口是“点开的链接”。
- 备份文件和密钥文件（C7 `backup.md`，#558）经系统的文件选择器存取：注册时要读回刚存下的密钥文件来核对，导入要从头到尾读两遍，所以选来的文件要能重新打开、边读边处理；解密后的内容不写到磁盘上；默认的文件名不带账号 ID。
- 安卓的版本清单是签名对象，照 C7 `signing.md` 的规则核对，嵌套最多 128 层（#263）。
- 服务器名只认小写（#471）。
- 密钥身份和身份核对的几条（#173、#417、#584）WP9 不实现，不受影响。

## 已经达到的验收标准

还没有。

## 没有解决的问题

- 要在真机上才能核对的，等有了测试用的手机一起走查：Android 上那把密钥确实在安全硬件里；各厂商手机的换机工具不带走 App 的数据；用电脑备份一次 iPhone，备份里没有 App 的数据；iPhone 卸载再装，原来的密钥不在了；Android 7 的手机连得上用 Let's Encrypt 证书的服务器。
- 插件要用 NDK 28.2，每次手机编译都另外从 dl.google.com 下载（#399）。安装包没有问题，不急。
- Android 7 的模拟器上，HTTPS 测试有时卡住（#635）。怀疑是加密库在没有 `getrandom` 的旧内核上等随机数，还没有证实。Android 15 上没有遇到过。

## 正在等什么

- 苹果开发者账号和 Firebase 项目，G1 之前要到位：测量 App 经 TestFlight 发给测试者、推送的实测、向苹果申请通知过滤权限都要用。到位之前用推送的替身，别的工作不受影响。

## 需要的真实凭据

暂时没有放进来的。以后要用、由项目方放进 GitHub 受保护环境的：

- 苹果开发者账号的 Team ID 和签名用的证书、描述文件（iOS 的测试版和发布）。账号里还要登记 App 组 `group.org.usir.app`，发布之后不能再改名；
- Firebase 项目的客户端配置（Android 商店版的推送）；
- Android 安装包的签名密钥，以及给版本清单签名的发布密钥。

推送网关用的两份服务器密钥（Firebase 的服务账号、苹果的推送密钥）只留在官方服务器上，见 [wp1.md](wp1.md)。

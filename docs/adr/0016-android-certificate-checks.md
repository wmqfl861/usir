# 0016 Android 上由系统校验服务器的证书，Java 那一半自己写，不查吊销

- 状态：提议
- 日期：2026-12-23
- 提出方：wp9
- 影响的工作包：wp1、wp3、wp0

## 背景

核心库用 reqwest 连服务器，reqwest 用 crate `rustls-platform-verifier` 校验证书。Android 的信任库和校验规则只有 Java 代码用得到，所以这个 crate 在 Android 上分两半：Rust 这一半经 JNI 调一个 Java 类 `org.rustls.platformverifier.CertificateVerifier`。在那之前要先把应用的 `Context` 交给它，否则第一次校验时直接崩溃（#74）。

- App 里是 Dart 直接打开 `libusir_ffi.so`，没有 Java 代码经手。通知的后台服务以后不经过 Flutter 也要用核心库。
- 服务器的证书绝大多数来自 Let's Encrypt：一键安装脚本只向它申请。它从 2025 年起[不再提供 OCSP](https://letsencrypt.org/2024/12/05/ending-ocsp.html)，证书里只写吊销列表（CRL）的地址。
- crate 的作者给 Java 这一半发布了现成的组件（ADR 0006 的“影响”里原来打算用它）。读了它的源码（crate 是 0.7.1），有四个问题：
  1. 证书来自公开的 CA 时，它每次都在线查有没有被吊销，拿不到吊销列表、证书里又没有 OCSP 地址，就把好的证书当成“已吊销”拒绝。按它的参数在 Java 21 上重做，只写了 CRL 地址而地址连不上的证书、什么地址都没写的证书，都被拒绝，只有写了 OCSP 地址的通过。上游有同样的报告，还没有解决（[#221](https://github.com/rustls/rustls-platform-verifier/issues/221)）。用户的网络连不上 Let's Encrypt 放列表的主机，App 就连不上任何一台 U社 服务器。
  2. 查吊销用的是明文的 HTTP，为此它还给这些主机在 App 里开了明文的例外。沿途的人看得到手机在查哪一家的哪一份列表。
  3. 它信任用户自己装进手机的 CA。Android 7 起应用默认不信任它们：装进去的可能是公司的检查设备，也可能是骗用户装的。
  4. 它没有带 R8 的保留规则，发布包里的类会被改名；它的 Maven 仓库是一个 GitHub 分支，内容可以被换掉。

## 决定

1. **初始化。** Kotlin 先加载核心库，再由 Dart 打开。`org.usir.core.CoreLibrary.load(context)` 加载 `libusir_ffi.so`，再经 JNI 调 `core/usir-platform` 的 `setUp`，把应用的 `Context` 交给 `rustls-platform-verifier`，一个进程只做一次。插件 `app/rust_builder/` 在 Flutter 引擎启动、Dart 代码运行之前调用它；不经过 Flutter 使用核心库的原生代码自己先调用它。
2. **没有初始化时** `UsirApp::open` 和自检返回错误，不崩溃。只对 Android 有效，别的平台没有这一步。
3. **Java 那一半自己写**，在 `app/rust_builder/android/src/main/kotlin/org/rustls/platformverifier/`，不用现成的组件，也没有抄它的代码。照 crate 要的名字、签名和状态码：
   - 解析证书链，解析不了就拒绝；
   - 服务器的证书过期或者还没生效就拒绝；
   - 证书写了用途、其中没有“服务器”就拒绝；
   - 其余的交给系统给这个应用的信任管理器（`X509TrustManagerExtensions`），它不认就拒绝。

   都通过之后，由 rustls 核对证书里的名字是不是要连的服务器。拒绝的原因写进日志，只有种类，没有证书的内容。crate 自己也用 `log` 记错误，名字不对时里面有服务器的名字，见“影响”。
4. **信任哪些 CA** 写在 App 的网络安全配置里（`app/android/app/src/main/res/` 的 `xml-v26/` 和 `xml/network_security_config.xml`）：只信任系统自带的，不信任用户装的。调试包也一样，这样测试看到的就是用户用到的。只在 Android 7 上另外多认一份，就是 Let's Encrypt 的根证书 ISRG Root X1，随 App 带着：系统从 7.1.1 起[才有它](https://letsencrypt.org/docs/certificate-compatibility)，而 App 最低支持 7.0，没有它就连不上用安装脚本装的任何一台服务器。
5. **不查吊销**，服务器随握手附上的 OCSP 回答也不看。
6. **发布包**：保留规则随插件走（`consumer-rules.pro`）。`app/android/check_release.sh` 在 mobile-build 里核对两个发布包都有 `INTERNET` 权限、JNI 要用的类和成员，以及核心库的 `setUp` 函数。少了哪一样，编译照样成功，装上以后才连不上。
7. **旧内核上的随机数。** 有些 Android 7 的手机，内核比 3.17 旧，没有 `getrandom`。在那里，HTTPS 用的加密库 AWS-LC 第一次要随机数之前，要等内核记的余量到 256 位。可是每启动一个程序、每读一次 `/dev/urandom`，余量就少一些，所以第一次连服务器可能卡上几分钟（#635）。核心库改成 `/dev/random` 读得出来，也就是余量到 64 位，就算够（`core/usir-platform/src/android/entropy.rs`）。随机数仍由内核给出；有 `getrandom` 的手机不受影响。

## 理由

- **为什么不查吊销。** 在线查吊销防不住中间人：能冒充服务器的人就在路上，把查询也拦下就行，而查不到时只能放行，否则 CA 的主机一出故障、一被屏蔽，App 就全断了。服务器随握手附上的回答也一样，冒充的人不附就是了；Let's Encrypt 现在也没有这种回答。Android 自己的网络库默认同样不查，浏览器改用随更新下发的列表。查一次还要多一次往返，并且让沿途的人看到。
- **为什么用系统的信任库，不自带一整份根证书。** 系统的信任库随系统更新，CA 出了事由它撤掉；自带的只能等用户升级 App，而官网下载的安装包升级得最慢。iOS 上用的也是系统的。Android 7 上多带的那一份，后来的系统本来就信任它。
- **为什么不改用上游的组件再补救。** 吊销检查和信任库在它里面都没有开关。自己写的约 130 行，和 App 一起从源码编译，不多一个依赖。
- **为什么旧内核上到 64 位就算够。** 这个余量只用来判断内核的随机数池开机以后有没有填过。填过以后，`/dev/urandom` 给出的就猜不到，余量被别的程序读掉多少都一样。getrandom 库和 libsodium 在这种内核上看的也是 `/dev/random` 读不读得出来。核心库和 SDK 的密钥都由 getrandom 库取随机数，所以 HTTPS 的门槛不比它们低。Android 开机时还会把[硬件的随机数](https://android.googlesource.com/platform/system/core/+/7a7fd14/init/security.cpp)和上次关机前存下的种子混进池子，App 在这之后才运行。
- **为什么不在第一次校验证书时才初始化。** 初始化要 `Context`，那一刻在 Rust 的工作线程里，拿不到。

验证：`tests/e2e/wp9/android_https.sh` 在模拟器上经核心库连七台测试用的服务器。证书没有问题的那台（和 Let's Encrypt 的一样，只写了 CRL 地址，而且连不上）答了请求；名字不对、过期、自签、CA 只装在用户的证书库里、缺中间证书、只能给客户端用的六台都被拒绝，一个请求也没有收到。它在 mobile-build 里，每次合并到主干后都跑（Android 16）；编了安装包的那几次，再按给手机的正式版（arm64、R8）编一遍跑。

Android 7.0 每晚测一遍（`e2e-nightly` 的 `older-android`）：自检，打开 App，通知，和上面的测试。2026-12-23 先在两种版本的模拟器上手动试过：带着 ISRG Root X1，上面的测试都通过，Let's Encrypt 的真服务器也连得上；去掉它，那台服务器就以“不认识的签发者”被拒绝，别的 CA 签的照样连得上。原来那里的测试有时会卡住，就是第 7 条说的那一等（#635）。改好以后同一天又在四台上试过：跑成的四遍测试都通过，那时内核记的余量在 129 到 187 位之间，不到 256 位；自检在其中三台上跑过，也都通过，密钥由那里的旧版 Keystore 保管。没有跑成的几遍是 App 装不上：有的停在安装，有的报存储不够，多半是模拟器的存储太小。

### 剩下的风险

- 没有 `getrandom` 的旧手机上，要是随机数池真的还没有填好，第 7 条比 AWS-LC 原来的判断放行得早。App 要等系统启动完才运行，那时池子早已填过。
- 服务器的私钥泄露、证书被吊销以后，拿着私钥又能拦下连接的人，在证书到期之前仍然能冒充那台服务器。Let's Encrypt 的证书现在是 90 天，[2027 年 2 月 10 日起默认 64 天，2028 年起 45 天](https://letsencrypt.org/2026/10/07/64-day-certs.html)；所有公开的证书最长 200 天，2027 年 3 月 15 日起签发的 100 天，2029 年 3 月 15 日起 47 天（[CA/B 论坛的时间表](https://www.digicert.com/faq/tls-ssl-certificate-validity)）。连接被他拦下的那些手机，他看得到的和攻破了那台服务器差不多：登录令牌、和谁往来、不加密的内容；端到端加密的内容看不到。运营者发现私钥泄露，除了换证书，还要让所有设备重新登录、换掉服务器的密钥（`bin/logout-all`、`install.sh --new-secrets`）。
- 劫持了域名解析或者路由的人，能从公开的 CA 另外领到一张名字对得上的证书，查不查吊销都防不住。App 能做的是要求证书透明度，也就是只认登记在公开日志里的证书，这样冒领的会被发现。[Android 16 起](https://developer.android.com/training/articles/security-config)才有这个设置，现在没有打开，见“影响”。
- 信任库的新旧取决于手机。不再更新的手机上，出了事的 CA 仍然被信任，新的 CA 则不认识。Let's Encrypt 默认的证书链现在都接到 ISRG Root X1，它[受信任到 2030 年 6 月 4 日](https://letsencrypt.org/certificates/)，默认的链在那之前一定会换到新的根证书 Root YR 和 Root YE。那时已经不再更新的手机都不认识它们，不只是 Android 7，所以 App 要在那之前带上这两份。

## 影响

- WP1：App 只连证书由公开的 CA 签发、名字对得上、连同中间证书一起送出的服务器。安装脚本的 `--tls internal` 和自建的 CA，App 一律连不上，在手机上装了那个 CA 也不行。
- WP3：升级 matrix-sdk 或 reqwest 带来新的 `rustls-platform-verifier` 时，`usir-platform` 的测试会失败。先对照它的 `src/verification/android.rs` 和 `src/android.rs`，再改测试和 Kotlin 里的版本号：
  - 类名 `org.rustls.platformverifier.CertificateVerifier` 和 `VerificationResult`；
  - 方法 `verifyCertificateChain` 的参数和返回值，结果的两个字段 `code` 和 `message`；
  - 状态码的含义，以及哪几种一定要带 `message`（0.7.1 是 3 和 4）；
  - 状态码是 0 之后，服务器的名字仍然由它核对；
  - `init_with_env` 仍然只要 `Context`。
- WP3：升级 `aws-lc-rs` 时，看 AWS-LC 的 `crypto/rand_extra/urandom.c` 是不是还用 `RNDGETENTCNT` 问余量、问到了才往下走。不是了，第 7 条就不起作用，要跟着改或者去掉。
- WP3：网络安全配置里的明文开关只管 Java 的网络库，管不到核心库。核心库只连 `https` 的服务器，要由登录时核对地址的那一步保证。
- WP3：核心库以后装日志时，去掉 `rustls_platform_verifier` 这一路，或者只记种类。
- WP9：通知的后台服务在用核心库之前先调 `CoreLibrary.load`。
- WP9：targetSdk 升到 37 以后，Android 17 起默认要求证书透明度，那时给 Android 16 也打开（`xml-v36/`）。测试里好的那台服务器会因此被拒绝：它的 CA 是自己的，证书没有登记，要先改测试。
- 用自己的 CA 解开 HTTPS 来检查的公司或学校网络里，App 连不上，和别的 Android 应用一样。
- iOS 不受影响：`rustls-platform-verifier` 直接调系统的 Security 框架，不用初始化。查不查吊销、认不认用户装的 CA 都照系统的规则。和 Android 不同的是，用户装了描述文件、又在设置里[为那个 CA 打开完全信任](https://support.apple.com/zh-cn/102390)的，iOS 上会认。

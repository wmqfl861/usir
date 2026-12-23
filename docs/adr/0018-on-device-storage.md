# 0018 手机上的数据和密钥放在哪里：不进系统的备份，密钥只有这台手机能用，卸载就没有了

- 状态：提议
- 日期：2026-12-23
- 提出方：wp9
- 影响的工作包：wp3、wp4、wp7

## 背景

- 聊天记录和密钥只在手机上有，不能在用户不知情时离开手机（需求追踪表的 R11-16 到 R11-18）。Android 默认把应用的数据备份到用户的 Google 云端硬盘；应用关掉备份以后，有些厂商的手机在换机时[照样把数据搬到新手机](https://developer.android.com/identity/data/autobackup)。iPhone 在 iCloud 和电脑上的备份默认也带着应用的文件。
- 存档是一个加密的文件（ADR 0014），密钥经 C2 的 `SecretStore` 存取。两样要分开保管，光拷走文件打不开。
- 通知要在手机锁着时读存档。所以手机重启之后，从用户第一次解锁起，密钥就要读得到。
- 通知的后台服务（Android）和通知扩展（iOS）都不经过 Flutter。通知扩展还是另一个进程，有自己的沙盒，和 App 共用的只有 App 组。
- App 告诉用户，卸载以后没有备份就找不回账号和聊天记录（R04-14）。

## 决定

1. **数据目录由原生代码定**，Dart 向它要（`app/lib/platform/data_directory.dart`）。这样不经过 Flutter 的代码用的是同一个。
   - Android：`noBackupFilesDir` 下的 `core`。系统从不备份 `noBackupFilesDir`。
   - iOS：App 组 `group.org.usir.app` 的共享容器里的 `core`。每次启动都标上“不备份”，再读回来核对，没标上就不打开。
2. **Android 的清单**写明不备份（`allowBackup="false"`），另用 `dataExtractionRules` 把全部目录排除在云备份和换机迁移之外。放在别处的文件，例如以后加的插件自己存的，也就不会离开手机。
3. **密钥**由核心库直接存取（`core/usir-platform` 的 `secret_store()`），不经过 Dart：
   - Android：一个秘密一个文件，在 `noBackupFilesDir` 下的 `secrets`，用 AES-256-GCM 加密。加密用的那一把由 Android Keystore 在手机的安全硬件里生成，导不出来。文件名是秘密名字的 SHA-256；名字也绑进密文，两个文件互换就解不开。先写新文件，落盘之后再改名顶替旧的，断电时留下的不是新的就是旧的。
   - iOS：钥匙串里的通用密码，服务名是 `org.usir.core`，访问组用 App 组的名字，属性是 `AfterFirstUnlockThisDeviceOnly`，不进 iCloud 钥匙串。
4. **只有一级**：重启之后从第一次解锁起就读得到，再锁上也读得到，不另外要求指纹或密码。
5. **读不出来不等于没有。** 文件坏了、安全硬件里的那一把不在了、钥匙串暂时读不了，都答错误，只有确实没有时才答“没有”。否则核心库会另造一把，原来的就再也用不上了。
6. **卸载就没有了。** Android 卸载时文件一起删掉。iOS 删掉文件，钥匙串里的却[留给下一次安装](https://developer.apple.com/forums/thread/36442)，所以新安装的 App 先删掉上一次留下的秘密，免得前一位机主的密钥身份出现在新装的 App 里。怎样算新安装，看的是创建数据目录时它原来有没有，不先去查：查错一次就会删掉正在用的密钥。

## 理由

- **为什么 Android 上自己加密文件，不用现成的库。** Jetpack 的 `security-crypto` 已经[全部标为弃用](https://developer.android.com/jetpack/androidx/releases/security)，官方要应用直接用 Android Keystore。Flutter 的插件只有 Dart 用得到。自己写的约 130 行，加密由系统做。
- **为什么不要求单独的安全芯片（StrongBox）。** 不是每台手机都有，而且慢，官方也说[多数应用用不着](https://developer.android.com/privacy-and-security/keystore)。
- **为什么不要求指纹、密码，或者手机正解锁着。** 那样锁屏时来的消息就显示不出来。打开 App 时要密码是另一层，见 R11-19 的 App 锁。
- **为什么钥匙串用 App 组的名字，不另设一个钥匙串组。** 通知扩展本来就要这个 App 组才读得到存档，iOS 允许[拿它当钥匙串的访问组](https://developer.apple.com/documentation/security/sharing-access-to-keychain-items-among-a-collection-of-apps)；钥匙串组的名字前面还要带开发者账号的编号，得写进代码。
- **为什么换机迁移也不带上。** 密钥出不了旧手机的安全硬件，搬过去的存档打不开，新手机只会报错。换手机用 App 自己的迁移和备份文件。

验证：

- `app/integration_test/selfcheck_test.dart` 在 Android 和 iOS 的模拟器上经核心库存、换、删一个秘密，每次读回来核对。
- `tests/e2e/wp9/android_backup.sh` 在 Android 模拟器上往四个默认会备份的目录里各放一个文件，再让系统做一次云备份和一次换机迁移，两边都没有这些文件。
- 两样都在 mobile-build 里，每次合并到主干后都跑。
- 2026-12-23 在 Android 15 的模拟器上去掉清单里的设置对照过：只写 `allowBackup="false"` 时，云备份不做，换机迁移照样把四个文件带走；两样都不写时，云备份也带走。所以第 2 条的两样都要有。
- 同一天在 iOS 模拟器上留下一个秘密，删掉 App 再装：新装的 App 里已经没有它；去掉第 6 条的那一步，它就还在。

### 剩下的风险

- 安全硬件只保证密钥拷不走。在这台手机上拿到 App 权限的人，例如 root 过的手机上的恶意程序，仍然能让它解密。
- 手机重启后解锁过一次，之后被人拿走，又被取证工具攻破了系统：第 4 条的一级挡不住，读得到全部密钥。关着机的、重启之后没有解锁过的，读不到。
- 没有安全硬件的旧 Android 手机，由系统的软件保管这一把，攻破系统的人拷得走。
- 有人报告过，个别 iPhone 卸载 App 之后[共享容器还在](https://developer.apple.com/forums/thread/720458)，苹果没有答复。碰到时聊天记录和密钥一起留着，重装以后还看得到。

## 影响

- WP3：
  - 打开存档和 SDK 的数据库时用 `usir_platform::secret_store()`。
  - 退出登录、清空存档时，只清空数据目录里的内容，不删掉 `core` 这个目录本身。iOS 上 App 看这个目录原来有没有，来判断是不是新安装：目录没了，下次启动就会删掉全部秘密，密钥身份的种子也在内。
  - iOS 的数据库从此在共享容器里。App 被挂起时还锁着里面的文件，[系统会结束它](https://developer.apple.com/documentation/xcode/sigkill)。文件头留明文（ADR 0014）只解决平时占着的那种锁；正写到一半的，要在进后台时写完并停下同步。WP9 做通知扩展时，把“快要被挂起了”加进 C2 的 `AppLifecycle`，并向系统要几秒后台时间，等核心库做完。
- WP4：密钥身份的种子和别的秘密同一级。它只在用户用着 App 时才需要，可以放进更严的一级，只有手机解锁着时才读得到，上面第二条风险就轻一些。这要给 `SecretStore` 加一个参数，由 WP4 和安全评审定，不在这份记录里。
- WP7：数据目录用 `coreDataDirectory()`。App 自己存的设置也不进备份，换手机时不会跟着走。
- 苹果开发者账号到位以后，要在账号里登记 App 组 `group.org.usir.app`，App 和通知扩展各勾选一次。发布之后不能再改名，改了就找不到原来的数据。
- 还没有发布过，不搬旧位置的数据。在这之前装的开发版要重新装。

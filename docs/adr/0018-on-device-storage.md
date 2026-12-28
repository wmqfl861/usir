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
   - Android：一个秘密一个文件，在 `noBackupFilesDir` 下的 `secrets`，用 AES-256-GCM 加密。加密用的钥匙由 Android Keystore 在手机的安全硬件里生成，导不出来；第 4 条的两级各有一把，文件的第一个字节写明是哪一把。文件名是秘密名字的 SHA-256；名字也绑进密文，两个文件互换就解不开。先写新文件，落盘之后再改名顶替旧的，断电时留下的不是新的就是旧的。
   - iOS：钥匙串里的通用密码，服务名是 `org.usir.core`，访问组用 App 组的名字，不进 iCloud 钥匙串。
4. **两级**，存的时候定（`SecretAccess`），都不另外要求指纹或密码：
   - 平常的一级：重启之后从第一次解锁起就读得到，再锁上也读得到。通知要用的都在这一级。iOS 上的属性是 `AfterFirstUnlockThisDeviceOnly`。
   - 更严的一级：只有手机解锁着时才读得到，也才存得进；锁着时答 `USIR_SECRET_STORE_LOCKED`，等用户解锁了再来。给只在用户用着 App 时才需要的东西，例如密钥身份的种子。iOS 上的属性是 `WhenUnlockedThisDeviceOnly`。Android 上，App 自己先看手机锁着没有；从 Android 15 起，那把钥匙还设成[手机锁着时系统不让用](https://developer.android.com/reference/android/security/keystore/KeyGenParameterSpec.Builder#setUnlockedDeviceRequired(boolean))。
   - 没有设锁屏密码的手机，一直算解锁着。
5. **读不出来不等于没有。** 文件坏了、安全硬件里的那一把不在了、钥匙串暂时读不了，都答错误，只有确实没有时才答“没有”。否则核心库会另造一把，原来的就再也用不上了。
   - 能断定以后谁也读不出来的，答 `USIR_SECRET_STORE_LOST`：文件不完整，密文和钥匙对不上，系统说那把钥匙坏了或者永远用不了了，那把钥匙不见了。拿到这个答案，用这个秘密的一方可以当它没有；会让用户失去东西的，先问过用户。之后存新的秘密，会另造一把钥匙。
   - Android 12 之前，系统问不到安全硬件时，也说“没有这把钥匙”。所以那里要先造得出、也找得到另一把，才算原来的那把真的不见了。
   - Android 12 和 12L 上，钥匙坏了时系统不说是坏了（Android 13 起才说），那里就一直答内部错误，App 不会当成没有。这样的手机要重新登录或者重装才好得了；反过来把读得出来的当成没有，丢的更多。
   - 其余的错误都可能过一会儿就好，一律答内部错误。iOS 上的错误，除了手机锁着，都是这一种。Android 上先再试三次，一共不到半秒：别的 App 占着安全硬件时，系统[要 App 等一下再来](https://developer.android.com/reference/android/security/keystore/BackendBusyException)，有些手机的 Keystore [本来就不稳当](https://github.com/google/tink/issues/504)。
   - iOS 上没有 `USIR_SECRET_STORE_LOST`：钥匙串里的一项坏了，系统不说坏了，说的是没有这一项，再存就顶掉坏的。2026-12-24 在 iOS 18.5 的模拟器上，把钥匙串数据库里的 20 项改坏 19 项，每项坏在不同的地方，读、改、存、删都试过：16 项答“没有”，3 项坏得不碍事，照样读得出来，没有别的答案。
6. **卸载就没有了。** Android 卸载时文件一起删掉。iOS 删掉文件，钥匙串里的却[留给下一次安装](https://developer.apple.com/forums/thread/36442)，所以新安装的 App 先删掉上一次留下的秘密，免得前一位机主的密钥身份出现在新装的 App 里。
   - **怎样算新安装**：App 自己的容器里有一个空目录 `Library/Application Support/installed`，它和数据目录不在同一个容器里，删掉 App 时一起没有。它不在，就是新安装：先删掉共享容器里留下的数据目录和钥匙串里的秘密，最后才建它；中间哪一步没做成，都不打开，下次从头再来。文件系统答不上来它在不在时也不打开：当错一次，用户的账号就没有了。
   - **它在，数据目录却不在**，是系统弄丢了共享容器：有人报告过，[iOS 26 上更新 App 以后共享容器是新的，App 自己的容器还是原来的](https://developer.apple.com/forums/thread/821222)，苹果的工程师建议的就是在两个容器里各放一样东西来认。这时聊天记录没有了，钥匙串里的秘密不删：密钥身份还在，第一页会问用户要不要接着用它（`AuthApi::unregistered_key_identity`），聊天记录从备份找回。
   - 这个目录进系统的备份。在同一台手机上从备份恢复以后，钥匙串里的秘密也跟着回来（到了别的手机上就没有），用户可以接着用自己的密钥身份。

## 理由

- **为什么 Android 上自己加密文件，不用现成的库。** Jetpack 的 `security-crypto` 已经[全部标为弃用](https://developer.android.com/jetpack/androidx/releases/security)，官方要应用直接用 Android Keystore。Flutter 的插件只有 Dart 用得到。自己写的约 130 行，加密由系统做。
- **为什么不要求单独的安全芯片（StrongBox）。** 不是每台手机都有，而且慢，官方也说[多数应用用不着](https://developer.android.com/privacy-and-security/keystore)。
- **为什么平常的一级不要求手机正解锁着。** 那样锁屏时来的消息就显示不出来。
- **为什么不要求指纹或密码。** 打开 App 时要密码是另一层，见 R11-19 的 App 锁。
- **为什么 Android 15 之前不让系统拦着。** 那里的这个设置有错，Android 的说明自己也写着只在 Android 15 以后用：Android 12 到 14 上，用户去掉锁屏密码时，这样的钥匙会全部被删掉，密钥身份的种子就跟着没有了。
- **为什么钥匙串用 App 组的名字，不另设一个钥匙串组。** 通知扩展本来就要这个 App 组才读得到存档，iOS 允许[拿它当钥匙串的访问组](https://developer.apple.com/documentation/security/sharing-access-to-keychain-items-among-a-collection-of-apps)；钥匙串组的名字前面还要带开发者账号的编号，得写进代码。
- **为什么换机迁移也不带上。** 密钥出不了旧手机的安全硬件，搬过去的存档打不开，新手机只会报错。换手机用 App 自己的迁移和备份文件。

验证：

- `app/integration_test/selfcheck_test.dart` 在 Android 和 iOS 的模拟器上做自检：经核心库存、换、删一个秘密，在两级之间来回换，每次读回来核对。自检还在两级各留一个不怕人知道的秘密，下次自检先看它们还在不在、对不对，这样在测试者的手机上能看出系统升级、换锁屏密码以后有没有丢。
- 各种 Android 手机上钥匙是不是真的由安全硬件保管，问系统（`KeyInfo.isInsideSecureHardware`）：测量 App 的第一页写着，测试者交出来的每个结果文件的第一行也写着（`key_in_hardware`），收齐以后用 `grep -h '"step":"phone"' *.jsonl` 一起看。iPhone 的系统不说。
- `tests/e2e/wp9/android_backup.sh` 在 Android 模拟器上往四个默认会备份的目录里各放一个文件，再让系统做一次云备份和一次换机迁移，两边都没有这些文件。
- 两样都在 mobile-build 里，每次合并到主干后都跑。
- 2026-12-23 在 Android 15 的模拟器上去掉清单里的设置对照过：只写 `allowBackup="false"` 时，云备份不做，换机迁移照样把四个文件带走；两样都不写时，云备份也带走。所以第 2 条的两样都要有。
- 同一天在 iOS 模拟器上留下一个秘密，删掉 App 再装：新装的 App 里已经没有它；去掉第 6 条的那一步，它就还在。
- `tests/e2e/wp9/ios_storage.sh` 在 iOS 模拟器上走第 6 条的四种情形：再打开一次，密钥身份还在；共享容器里的目录没了，它也还在；删掉 App 再装，没有了；连同留下的数据目录再装，两样都没有。每晚跑。

### 剩下的风险

- 安全硬件只保证密钥拷不走。在这台手机上拿到 App 权限的人，例如 root 过的手机上的恶意程序，仍然能让它解密。
- 手机重启后解锁过一次，之后被人拿走，又被取证工具攻破了系统：平常的一级挡不住，更严的一级在 iOS 和 Android 15 以后挡得住。Android 15 之前，更严的一级只是 App 自己守的规矩，攻破系统的人绕得过去；从 Android 14 升上来的手机，已经造好的钥匙还是原来那样，下一次换钥匙时才变。关着机的、重启之后没有解锁过的，两级都读不到。
- 没有安全硬件的旧 Android 手机，由系统的软件保管这一把，攻破系统的人拷得走。
- 有人报告过，个别 iPhone 卸载 App 之后[共享容器还在](https://developer.apple.com/forums/thread/720458)，苹果没有答复。碰到时，聊天记录和密钥要到重装以后第一次打开才删掉。反过来，要是系统弄丢的是 App 自己的容器、共享容器却还在，也会当成新安装，聊天记录和密钥一起删掉；没有见过这样的报告。
- 系统弄丢共享容器以后，原来那次登录的令牌和两个数据库的密钥还留在钥匙串里，到下次新安装才删。没有东西再用得到它们：数据库已经没有了；用户重新登录、接管做完以后，服务器把原来的那次登录退出，令牌也就没用了。不当场删，是因为容器万一又回来，聊天记录还打得开。

## 影响

- WP3：
  - 打开存档和 SDK 的数据库时用 `usir_platform::secret_store()`。
  - 退出登录、清空存档时，只清空数据目录里的内容，不删掉 `core` 这个目录本身：通知扩展随时会来读。
  - iOS 的数据库从此在共享容器里。App 被挂起时还锁着里面的文件，[系统会结束它](https://developer.apple.com/documentation/xcode/sigkill)。文件头留明文（ADR 0014）只解决平时占着的那种锁；正写到一半的，由 App 向系统要一段后台时间，等核心库写完、停下（ADR 0028 第 14 条）。
  - 存档的密钥答 `USIR_SECRET_STORE_LOST` 时，和“存档还在，密钥没有了”一样处理。
- WP4：密钥身份的种子只在用户用着 App 时才需要，可以放进更严的一级，上面第二条风险就轻一些。什么时候搬过去由 WP4 定：已经存着的，用 `put_with_access` 再存一次就换了级；锁着时要用到它的地方，要能等到用户解锁。种子答 `USIR_SECRET_STORE_LOST` 时，和“存着的读不出来”一样处理。2026-12-24 搬了：种子单独一个秘密 `identity.seed`，在更严的一级；锁着时也要用的账号 ID、当前公钥和更换链留在 `identity.key`（`core/usir-security/src/own.rs`）。开发版里原来的写法不搬，这样的手机会说密钥读不出来，要重新装。
- WP7：数据目录用 `coreDataDirectory()`。App 自己存的设置也不进备份，换手机时不会跟着走。
- 苹果开发者账号到位以后，要在账号里登记 App 组 `group.org.usir.app`，App 和通知扩展各勾选一次。发布之后不能再改名，改了就找不到原来的数据。
- 还没有发布过，不搬旧位置的数据。在这之前装的开发版要重新装。

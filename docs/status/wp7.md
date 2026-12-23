# WP7 App 框架、账号与设置界面

- 阶段：第一阶段（到 G1）。界面底座（#593）、登录和设置的接口（#632）已经合并，WP8 已经开工；正在做注册登录和“我的”页对着 Mock 核心的主要界面
- 更新时间：2026-12-23

## 做到哪一步

- 界面底座，为什么这样做见 [ADR 0017](../adr/0017-app-ui-foundation.md)，怎样写一个页面见 `app/README.md`：
  - 设计规范 `app/lib/design/`：颜色、间距、浅色和深色主题，行、按钮、提示、对话框、占位、头像等组件。样子看 `app/test/design/goldens/`。
  - 共用的文案和出错说明 `app/lib/features/common/`：存档打不开、读不全、版本太新、空间不足这几种，写明是什么原因、记录有没有动过，不会显示成“没有消息”（#522）。
  - 外壳 `app/lib/shell/`：三个底部页面，订阅核心库的流，执行用户的操作，跳转。核心库打不开时说明原因，可以重试。
  - 截图比对 `app/test/support/page_goldens.dart`：一张图里中英文 × 浅色深色，顺带检查点按的大小、读屏的名称、对比度，以及小屏幕加两倍字号时有没有溢出。
  - 源码检查 `app/test/checks/`：界面代码里没有写死的文字，不访问网络，直接依赖的软件包逐个写明理由。
  - 场景数据 `app/lib/core_api/demo/`：每种状态的私聊和社群、每种通知、两页多的目录。`flutter run -t lib/main_mock.dart` 用它启动 App。
- C1 的登录和设置：`AuthApi`（密钥身份之外的部分）、`SettingsApi`，和 `UsirApp` 的 `connection`、`picture`、会话结束的原因（`SessionState::reason`）的签名、答 `Unsupported` 的桩和 Mock。真实的部分由 WP3 实现。密钥身份、`SecurityApi` 和 `BackupApi` 是 WP4 的（#601）。
  - Mock 里登录、设置、账号安全和备份共用一台 `MockPhone`；它连得到的服务器是 `MockServer`，验证码都是 `246810`，Google 和 Apple 的令牌就是那个账号的邮箱。
- 首次启动的第一段，对着 Mock 核心：`app/lib/features/account/`。
  - 欢迎页：选官方服务器或者填自建服务器的名称，自建的先显示谁在运营、怎样注册、消息保留多久；服务器公告不登录就能看。
  - 用邮箱或手机号注册和登录：两种是同一条路，登录之后说明是不是新账号；服务器要邀请码时在填地址的那一步问；大陆手机号有实名提示；验证码、重新发送、登录保护口令；人机检查在用户打字时就开始算。
  - 账号还在另一台手机上时的接管页，和存档打不开的几种原因。打不开时可以从头再来，但是版本太新的除外：更新 App 就能打开，删掉就真的没有了。密钥身份的密钥还在手机上的，先给用它登录这条路，从头再来会连它一起删掉。
  - 密钥身份，在 `app/lib/features/keys/`：三点风险逐条打勾才能生成密钥，抄下 12 个词，填对三个位置的词才能注册；填错了回去再看一遍，下次问别的位置。中途退出的，下次打开时第一页提醒接着做，或者丢掉。用 12 个词登录时边输入边检查；没有账号的词绝不注册，页面写明不要输入钱包的助记词。显示和输入这些词的页面用 `SecretScreen` 挡住截屏。
  - 密钥文件，也在 `app/lib/features/keys/`：不想抄词的，把密钥存成一个加密的文件，密码自己设（至少 12 个字符）或者让 App 生成；存好以后把文件选回来，再输一遍密码打开它，核对过才能注册。登录时选文件、输密码，先显示是哪个账号，用户确认是自己的才登录。文件和密码谁拿到谁就能登录，页面上写明了（#557）。
  - 用 Google 或 Apple 账号注册和登录：手机有登录组件就用组件，没有就在浏览器里登录，两样都没有时请用户换一种方式。去之前先写明服务器留下什么、Google 或 Apple 会知道什么。从浏览器回来的答复可能被看得到它的人换成别人的账号，所以先显示是哪个账号，用户说是自己的才登录；Apple 的答复里没有账号，写明登录以后要看一眼（威胁模型 [wp4-links.md](../threat-models/wp4-links.md) 的 T9）。
  - 注册之后引导保存恢复密钥，在 `app/lib/features/recovery/`：先写明手机丢了又没有恢复密钥和备份文件时聊天记录找不回来，再让用户选 App 生成的恢复密钥，或者自己想的恢复密码（至少 12 个字符）。恢复密钥要把最后 4 个字符输回来才能继续。可以先跳过，跳过之前再说一次后果。两页也给以后在“我的”里更换时用。密钥身份的 12 个词和密钥文件就是它的恢复办法，不经过这一步。
  - 第一个页面由 `app/lib/shell/session_gate.dart` 按会话的状态决定，会话变了就换，上面开着的页面一起关掉。
- “我的”页的第一部分，在 `app/lib/features/me/`：
  - 个人资料：名字（最多 64 个字，可以不填）和账号 ID。密钥身份一开始没有名字，页面写明起了名字谁看得到。
  - 我的二维码：二维码和可以复制的链接。别人靠当面扫它来核对账号，所以密钥可能泄露、加密身份在别处被换过、正在更换密钥时，二维码马上收起来，写明原因；链接照常可以复制，点开链接不算核对。
  - 私聊和隐私：“绝不使用服务器”和“隐藏 IP”的默认值，旁边写明哪些事仍然经过服务器；允许别人叫我上线；同社群的人可以找我私聊；拉黑名单。
  - 通知里显示什么，App 的语言，服务器的保留期和额度，服务器公告，使用规则和隐私说明，版本和开源许可。
- 扫码和链接的去处：
  - 扫码组件 `app/lib/features/scan/code_scanner.dart`，各个要扫码的页面共用：只用相机，不从图片里读，只给出码里的文字，画面不保存。没有相机、没有给权限、相机被别的 App 占着，各有说明和能做的事。同一个码不会连着给出；上面盖着对话框时停下，盖着别的页面时关掉相机。
  - “扫一扫”页，从“我的二维码”进入，也可以粘贴链接。它是普通的扫码，不算当面核对。
  - 扫到的、粘贴的和在别的 App 里点开的链接都走 `app/lib/shell/follow_link.dart`：人的链接打开 WP8 的 `PersonPage`，社群的链接打开它的预览页；网页地址先单独写出域名，用户确认了才用浏览器打开；迁移用的二维码只提示去旧手机的迁移页面里扫。没有登录时点开的链接先留着，欢迎页上写明，登录以后接着打开。
- App 锁，`app/lib/shell/app_lock.dart`，开关在“我的”页：
  - 用的是手机自己的解锁验证：指纹、面容或者锁屏密码。冷启动和每次从后台回来都要验证，没通过之前看不到任何内容，对话框、读屏和最近任务里也没有。下面的页面原样留着，打到一半的字还在。锁住时点开的链接、按返回键都不会动到下面的页面。
  - 打开和关掉它都要先验证。手机没有锁屏密码时打不开，请用户先去设一个；后来把锁屏密码去掉的，直接放行，并且写明 App 锁现在不起作用：去掉锁屏密码本来就要先输入它。
  - 它挡的是拿着手机看 App 的人，不是加密：存档照常打开，消息照常收。
  - 换恢复密钥、导出备份这类操作，不管开没开 App 锁，都先用同一个验证（`confirmOwner`）确认是机主本人。
- “账号与备份”页，从“我的”进入，`app/lib/features/security/account_and_backup_page.dart`：
  - 用什么登录。邮箱和手机号的账号可以设登录保护口令，在 `login_guard_page.dart`：设置、更改和关掉都先确认是机主本人；更改和关掉要再收一次验证码，不问原来的口令，所以忘了口令也走这里。设之前写明其他设备会退出，手机丢了又忘了口令只能找服务器的运营者。有人输对了验证码、输错了口令时，写明次数和时间，请用户去换邮箱的密码或者问运营商。
  - 常规账号的恢复密钥或恢复密码：有没有设，换一个新的，或者从一种改成另一种；没有的时候写明手机丢了会怎样，“我的”那一行也标出来。手机上还没有这个账号的加密密钥时不能换，写明先把它带过来。
  - 密钥身份的备份，在 `app/lib/features/keys/`：核对手里的 12 个词或者密钥文件还是不是这个账号的，更换密钥之前做的那份会说明已经作废；也可以再存一份密钥文件。
- “登录设备”页，从“我的”进入，`app/lib/features/security/devices_page.dart`：
  - 这台手机，和登录着这个账号的其他设备：名字，最近什么时候在线，是不是正在登录，有没有验证过。写明名字是设备自己报的，不能当真；名字里的换行、改变文字方向的字符和看不见的字符去掉（`nameLine`），冒充不了旁边的字。新手机开始登录时，名单自己更新。
  - 没有验证过的设备标成警告，点开写明两种情况：是自己的新手机就去那台手机上继续；不是的话先移除它，再换密码、设登录保护口令，密钥身份则是更换密钥。
  - 移除之前写明它上面已有的聊天记录还留在那里，密钥身份的手机上还留着密钥。密钥身份确认一次就移除，其他账号要再验证一次身份。
- 需要再验证一次身份的操作共用 `verifyAgain`，`app/lib/features/account/reauth.dart`：先说明要确认什么，再发验证码，或者去 Google、Apple 登录一次；登录的不是这个账号用的那一个时不算，写明该用哪一个。
- 页面要用到手机的地方（现在有打开浏览器、挡住截屏、手机的解锁验证、复制密码、选文件和存文件、相机、Google 和 Apple 的登录组件、点开的链接）都经过 `app/lib/shell/system_services.dart` 的 `SystemServices`，由 WP9 在 `app/lib/platform/` 里实现，测试用 `FakeSystem`。
- 发布版的日志里，没有接住的错误只写类型和代码位置，不写错误的文字。
- 需求追踪表里 WP7 牵头的 14 行都写了测试或计划。

## 下一步

- 换手机时把聊天记录带过来的几种办法：旧手机当面传，备份文件，从服务器恢复。
- “我的”页的其余部分：退出和注销，备份文件，存储空间，头像；启动后的公告、只读和离线的提示。
- 面对面迁移的六位数字和更换密钥这几页。当面核对、联系人的身份页和警告由 WP8 写（2026-12-23 商定）。

## 已经达到的验收标准

- 界面上没有写死的文字，中英文齐全，由 CI 检查：`app/test/checks/source_rules_test.dart` 的 `has no texts in the code`，`tools/ci/app_checks.py` 的 l10n 一项。
- 界面代码不直接访问网络，由 CI 检查依赖和调用：同一个文件的 `does not use the network` 和 `is built from packages that do not use the network`。
- 同一组场景对着 Mock 核心和真实的核心库跑，写在 `app/test/scenarios/`：第一次启动停在欢迎页，两边都跑；邮箱注册、密钥身份注册（包含备份和校验）后进入三个底部页面，先只对着 Mock 核心，等 WP3 和 WP4 实现之后两边都跑。
- 选择密钥身份时三点风险提示齐全，用户没有确认就不能继续；没有完成备份校验就不能开始使用：`app/test/features/keys/key_sign_up_test.dart`。
- 常规账号建立加密身份时出现没有备份和恢复密钥就无法恢复的提示；恢复密码和密钥文件的密码少于 12 个字符时不能继续：`app/test/features/recovery/recovery_page_test.dart`、`app/test/features/keys/key_file_test.dart`。备份文件的导出用同一组输入框，写到时补测试。
- 用大陆手机号注册时出现实名提示：`app/test/features/account/address_page_test.dart`。
- 没有登录组件时，Google 和 Apple 登录走网页流程；网页流程不可用时提示改用其他方式：`app/test/features/account/service_page_test.dart`，对着 Mock 核心和 `FakeSystem`。真机上的组件和网页随 WP9 的实现再测。
- 在新设备上登录要输入登录保护口令，不对时不能继续；忘了口令时说明两种办法：`app/test/features/account/code_page_test.dart`。
- 在已登录的设备上收一次验证码就能更改或关掉登录保护口令，不用输入原来的：`app/test/features/security/login_guard_page_test.dart`。
- 恢复密钥可以更换，密钥身份的备份可以随时核对，核对不过时说明是哪一种不对：`app/test/features/recovery/recovery_page_test.dart`、`app/test/features/keys/account_backup_test.dart`。
- “我的”里可以关闭“叫对方上线”；“绝不使用服务器”旁边写明登录、建立连接和“叫对方上线”的提醒仍然经过服务器，直连打不通时经中继；没有中继时不能开启“隐藏 IP”，写明原因：`app/test/features/me/settings_pages_test.dart`。
- 可以查看登录着账号的设备，把其中一台移除：`app/test/features/security/devices_page_test.dart`，对着 Mock 核心；再验证一次身份的两种办法见 `app/test/features/account/code_reauth_page_test.dart` 和 `service_reauth_page_test.dart`。
- “我的”里有自己的二维码和可以复制的链接：`app/test/features/me/own_code_page_test.dart`；画出来的二维码和编码一致：`app/test/design/qr_code_test.dart`。
- 开启 App 锁后，冷启动和从后台返回都要求验证，没通过之前看不到内容：`app/test/shell/app_lock_test.dart`、`app/test/features/security/app_lock_switch_test.dart`，对着 `FakeSystem`。指纹、面容和锁屏密码在两个平台的真机上走查，随 WP9 的实现再做。
- 服务器的保留期在注册之前和“我的”里都看得到：`app/test/features/account/server_page_test.dart`、`app/test/features/me/own_server_page_test.dart`。

## 没有解决的问题

- 错误带的参数（#404，核心库从 #653 起有了）还有一处没有用上：名下有几个社群（`USIR_AUTH_OWNS_COMMUNITIES` 的 `count`），写注销账号那一页时用上。
- 用 Apple 账号注册的人注销以后，要告诉他自己到 iPhone 的“设置”里去掉对 U社 的授权：服务器只核对 Apple 的身份令牌，不存 Apple 的令牌，不能替他撤销（[Apple 的说明](https://developer.apple.com/documentation/technotes/tn3194-handling-account-deletions-and-revoking-tokens-for-sign-in-with-apple)）。写注销账号那一页时放在“已经注销”的那一屏。
- 登录做到一半 App 被系统关掉，回来要从头开始：核心库不记得正在进行的登录。验证码 10 分钟有效，用户要重新收一条。以后有需要再加。
- Google 和 Apple 的登录按钮还是自己的样子，提交应用商店审核之前要按两家的品牌规范改标志、颜色和字样。
- “关于”页写明 App 是开源的，还没有源代码的链接：正式的地址定下来以后加一个常量（`contracts/constants.yaml`，由 WP0 定）。
- App 锁打开时，最近任务里不显示内容。安卓 7 到 12 没有单独的开关，只能借“禁止截屏”；WP9 实测之后，有的版本可能要在 App 锁打开时一直禁止截屏，到时候在开关旁边写明。
- 核心库还不知道网络的种类：`UsirApp.setNetwork` 没有人调用，要和 WP9 定由谁监听系统的网络变化。

## 正在等什么

- WP3 实现登录和设置的接口（C1）。界面先对着 Mock 写，不用等。
- WP9 实现 `SystemServices` 里的手机功能，相机（接口在 `app/lib/shell/code_camera.dart`）和解锁验证也在内。没有实现时，页面写明这部手机做不到，给出别的办法。

## 需要的真实凭据

无。

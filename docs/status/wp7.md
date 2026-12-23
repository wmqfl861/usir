# WP7 App 框架、账号与设置界面

- 阶段：第一阶段（到 G1）。界面底座已经合并（#593），WP8 已经开工；接着做注册登录和“我的”页对着 Mock 核心的主要界面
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
- 发布版的日志里，没有接住的错误只写类型和代码位置，不写错误的文字。
- 需求追踪表里 WP7 牵头的 14 行都写了测试或计划。

## 下一步

- 注册登录：选服务器和注册方式，等待人机验证，验证码，密钥身份的风险提示、备份和校验，加密身份的引导，都先对着 Mock 核心。
- “我的”页的主要界面。
- 通用的扫码组件，给 WP8 复用。
- 当面核对、面对面迁移的六位数字、联系人的警告和更换密钥这几页，等 WP4 按 #601 的安全评审改完签名再写。

## 已经达到的验收标准

- 界面上没有写死的文字，中英文齐全，由 CI 检查：`app/test/checks/source_rules_test.dart` 的 `has no texts in the code`，`tools/ci/app_checks.py` 的 l10n 一项。
- 界面代码不直接访问网络，由 CI 检查依赖和调用：同一个文件的 `does not use the network` 和 `is built from packages that do not use the network`。
- 同一组场景对着 Mock 核心和真实的核心库跑：目前有“启动并切换三个底部页面”（`app/test/scenarios/three_tabs.dart`），新的场景照此加。

## 没有解决的问题

- 启动时存档打不开：接口已经定为 `UsirApp::open` 照常成功、会话是 `ArchiveUnavailable` 并带原因，界面还停在 `open` 失败的说明页，没有通往“从头再来”的入口，跟着登录的界面一起做。
- `UsirError` 不带错误码的参数（#404），界面要用的有：验证码还能试几次（`USIR_AUTH_CODE_INVALID` 的 `attempts_left`）、名下有几个社群（`USIR_AUTH_OWNS_COMMUNITIES` 的 `count`）。
- 登录做到一半 App 被系统关掉，回来要从头开始：核心库不记得正在进行的登录。验证码 10 分钟有效，用户要重新收一条。以后有需要再加。
- 核心库还不知道网络的种类：`UsirApp.setNetwork` 没有人调用，要和 WP9 定由谁监听系统的网络变化。

## 正在等什么

- WP3 审阅登录和设置的接口，然后实现。界面先对着 Mock 写，不用等。

## 需要的真实凭据

无。

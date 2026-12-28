# 15 应用商店审核

- 负责方：wp9（配合：wp1、wp4、wp7、wp10）
- 状态：进行中
- 结论：还没有，要用早期版本提交过才有。对着两个商店的规定看，多数做法对得上；密钥身份只能在 App 里注销这一条，照 Google Play 写的过不了，需求里的备选也过不了
- 日期：2026-12-24

## 要回答的问题和通过标准

需求文档验证表的这一项（R15-32）：用早期版本提交两个平台的审核，确认加密通讯、匿名注册、第三方登录和密钥身份只在 App 内注销的做法能通过。不通过时按审核意见调整；密钥身份的做法通不过时，改为在网页发起注销申请并显示二维码，用户用 App 扫码后签名确认，助记词仍然不进网页。

## 做法

1. 提交之前先对着两个商店写出来的规定看一遍：App 现在的样子哪里对不上，还要准备什么。就是下面几节，2026-12-24 查的。规定常改，提交之前再查一遍。
2. G2 以后用早期版本提交（开发计划的第三阶段），要有两个商店的开发者账号和公网测试环境。苹果先发给 TestFlight 的外部测试者，第一个版本也要[过一次审核](https://developer.apple.com/help/app-store-connect/test-a-beta-version/testflight-overview/)，用的是同一套规定。谷歌先发封闭测试；内部测试[不一定审](https://support.google.com/googleplay/android-developer/answer/9845334)，不能当作通过。
3. 每次提交的日期、版本、审核的意见和我们改了什么，写进“数据”。

## 要确认的四种做法

| 做法 | 苹果 | 谷歌 |
| --- | --- | --- |
| 端到端加密 | 没有不许。要答[出口合规](https://developer.apple.com/documentation/security/complying-with-encryption-export-regulations)：用的是标准算法，但不是系统自带的，在法国上架要[交法国的加密申报](https://developer.apple.com/help/app-store-connect/reference/app-information/export-compliance-documentation-for-encryption/) | 没有专门的规定 |
| 匿名注册（密钥身份） | 没有不许。[1.2 条](https://developer.apple.com/app-store/review/guidelines/#user-generated-content)不收“主要用来随机或匿名聊天”的 App，见下面第 2 点 | 没有不许。匿名聊天的 App 要守[儿童安全标准](https://support.google.com/googleplay/android-developer/answer/14747720)，见下面第 3 点 |
| 第三方登录 | [4.8 条](https://developer.apple.com/app-store/review/guidelines/#login-services)：能用谷歌账号登录的，也要能用一种只要姓名和邮箱、邮箱能不给的。用 Apple 登录就是，iOS 上两种都有 | 没有规定 |
| 密钥身份只在 App 里注销 | [5.1.1(v)](https://developer.apple.com/help/app-review/guideline-reference/5-1-1-account-deletion/) 要的正是在 App 里能注销，对得上 | [对不上](https://support.google.com/googleplay/android-developer/answer/13327111)，见下面第 1 点 |

## 最可能被退回的几处

1. **密钥身份在网页上注销不了（谷歌）。** 谷歌要求网页能让用户提出删除，“不把用户送回 App”，因为他可能已经卸载了。我们的网页对密钥身份只写怎样在 App 里注销。需求里的备选（网页显示二维码，用 App 扫了再签名）一样要用到 App，照字面也过不了。
   - 先照现在的做法提交，在说明里写清楚：密钥身份没有邮箱和手机号，网页认不出是谁；卸载了的人装回来，用 12 个词就能注销。
   - 不收的话，建议不用原来的备选，改用**注销码**：App 从种子另外算出一段只能用来注销这个账号的码，和 12 个词一起给用户抄下；官网的注销页收它，不收 12 个词。它登录不了，也看不到任何东西，最坏是账号被拿到码的人注销，所以注销前留几天，App 里看得到、撤得回。要改的是 WP4（怎样算）、WP1（服务器的接口）、WP7（App 里的几页）和 WP10（网页）。这改了需求，到时候先问项目方。
2. **被当成“匿名聊天”（苹果）。** 这一条防的是和陌生人随机配对。App 里没有配对，私聊要对方同意才开始，社群有群主和管理员。条文要的四样都有：不良内容的过滤、举报并及时处理、拉黑、公开的联系方式。过滤现在只有目录里的关键词（R10-08），频道里的消息靠管理员删除和举报；审核问起来，照这样说明。
3. **没有公布儿童安全标准（谷歌）。** 归在“社交”一类的 App，和匿名聊天的 App，都要在网上公布怎样防止对儿童的性剥削，App 里要能反映这类问题（举报的理由里有“伤害未成年人”），还要指定一个联系人。要项目方写正文，放在官网上。
4. **省电的例外（谷歌）。** App 自己保持连接时，请用户把它移出电池优化。谷歌[只许](https://developer.android.com/training/monitoring-device-state/doze-standby)用不了它的推送的聊天 App 直接这样问。App 只在用户自己选了保持连接以后才问，不过有谷歌服务的手机上也选得到。不收的话，商店版去掉 `REQUEST_IGNORE_BATTERY_OPTIMIZATIONS`，改成打开系统的省电设置，让用户自己选。
5. **常驻的前台服务（谷歌）。** 类型是 `specialUse`，[要申报](https://support.google.com/googleplay/android-developer/answer/13392821)：用来做什么，被打断会怎样，附一段视频。[要求](https://support.google.com/googleplay/android-developer/answer/16559646)是由用户打开、看得见、停得掉、和核心功能有关，都对得上。不收的话，保持连接只留在官网版里。
6. **审核的人进不去、试不了。** 两个商店都要一个能用的账号。一个账号只能在一台手机上，两边同时审会互相挤下线，所以各给一个；私聊和社群要有别人，各配一个有内容的测试社群和一个会同意私聊的账号。审核期间邀请码要关掉，或者写在说明里。

## 还要准备的

| 什么 | 哪个商店 | 现在 | 谁 |
| --- | --- | --- | --- |
| 法国的加密申报，或者先不在法国上架 | 苹果 | 没有。`Info.plist` 里还没有 `ITSAppUsesNonExemptEncryption`，每次提交要在网页上答一遍，[怎样答](../stores/forms.md#出口合规)写好了 | 项目方定（[上线步骤](../launch.md#要早点开始的准备)第 10 条），WP9 填 |
| 隐私说明，商店里和 App 里都要有链接（5.1.1(i)） | 两个 | 中英文都写好了，网址是官网的 `/privacy` 和 `/en/privacy`，注册登录页和“我的”里都有链接。填上运营者、服务器在哪里、收信的邮箱以前，页面上注明是草稿 | 项目方填（第 8 条） |
| 联系方式（1.2、1.5） | 两个 | 有：官网的 `/help` 和 `/en/help`，写着答复要多久、写信到哪里，注册登录页和“我的”里都有链接，苹果的“支持网址”也填它。对外联系的邮箱上线时填 | 项目方填（第 8 条） |
| 儿童安全标准一页，和联系人 | 谷歌 | 写好了，网址是官网的 `/child-safety` 和 `/en/child-safety`，核实以后报给 NCMEC。联系人在 Play Console 里填 | 项目方填（第 9 条） |
| 隐私的问卷：苹果的“App 隐私”和隐私清单文件，谷歌的“数据安全” | 两个 | 答案写好了，在[两个商店的隐私问卷](../stores/privacy.md)，iOS 的隐私清单照它写的。提交时填进后台 | 项目方确认里面的三点，WP9 填 |
| 前台服务的申报和视频 | 谷歌 | [申报](../stores/forms.md#前台服务)和视频要拍的六步写好了；视频要等有了测试服务器 | WP9 |
| 注销账号的网址 | 谷歌 | 有：官网的 `/delete-account` | — |
| 使用规则，发内容以前要同意（[谷歌的规定](https://support.google.com/googleplay/android-developer/answer/9876937)） | 两个 | 注册登录页写着“继续即表示你已满 16 岁，同意使用规则，看过隐私说明”；中英文都写好了，网址是官网的 `/rules` 和 `/en/rules`，同样等项目方填上运营者和邮箱 | 项目方填（第 8 条） |
| 年龄分级的问卷 | 两个 | [答案](../stores/forms.md#年龄分级)写好了。苹果的算出来是 9+，照使用规则的最低年龄 16 岁自己选到 16+ | WP9 填 |
| 商店页面上的文字 | 两个 | 中英文都[写好了](../stores/listing.md)，长短、用词和叫法有测试看着 | 项目方看过再用 |
| 给审核的说明，和审核用的账号 | 两个 | [说明](../stores/review-notes.md)写好了，账号等有了官方服务器再做 | WP9 |
| 截图、图标和谷歌的宣传图 | 两个 | 图标和宣传图画好了；截图提交之前由流水线[截](../stores/README.md#截图图标和宣传图)，中英文各六张 | WP9 |
| 欧盟的《数字服务法》：是不是“经营者” | 苹果 | 没有[申报](../stores/forms.md#欧盟的数字服务法)就不能在欧盟上架 | 项目方，问律师 |

已经对得上的：

- 用 Apple 登录的人注销以后，苹果那边的授权要撤销。服务器不存苹果的令牌，撤不了；苹果写明[这种情形](https://developer.apple.com/documentation/technotes/tn3194-handling-account-deletions-and-revoking-tokens-for-sign-in-with-apple)要请用户自己去设置里撤，App 和官网都写了怎样做。
- 登录的网页在 App 里打开，不跳到浏览器：苹果[认为](https://developer.apple.com/help/app-review/guideline-reference/5-1-1-account-deletion/)跳出去不合适。iOS 上用的是系统的登录窗口。
- 相机、麦克风、相册和本地网络都写了用来做什么，用到时才问；不给也能用别的功能。
- 商店版里没有自己更新的代码（[0032](../adr/0032-updates-of-the-website-app.md)）。
- 苹果从 2026 年 4 月 28 日起[只收用 Xcode 26 编的](https://developer.apple.com/news/upcoming-requirements?id=07242025a)：流水线用的就是它。
- 安装包里的权限只有写明了用途的那些，`app/android/check_release.sh` 逐个核对，组件多带进来一个，编译就停下。
- 首版只有 iPhone 版。支持过 iPad 的 App，以后的版本[不能再去掉](https://developer.apple.com/forums/thread/852260)，而平板上的界面没有做过（R15-05）；要加随时能加。
- 谷歌从 2026 年 8 月 31 日起要新的 App [以安卓 16 为目标](https://support.google.com/googleplay/android-developer/answer/11926878)，已经是。

## 要项目方和律师看的：未成年人的法律

有些地方要应用商店核对年龄，再把年龄段告诉 App，App 自己也可能有义务。两个商店给的只是工具，怎样才算守法要问律师，和 R19-04 一起。

- 苹果：[澳大利亚、巴西和新加坡](https://developer.apple.com/news/?id=f5zj08ey)从 2026 年 2 月 24 日起，不让没有确认成年的人下载 18+ 的 App；美国犹他州从 5 月 6 日起、路易斯安那州从 7 月 1 日起，App 能查到新账号的年龄段。得克萨斯州的法律 2025 年 12 月[被法院暂停](https://developer.apple.com/news/?id=8jzbigf4)。
- 谷歌：[它的页面](https://developer.android.com/distribute/age-appropriate-experiences/regional-protections)写着得克萨斯州在核对年龄，巴西和加利福尼亚州从 2027 年 1 月起；澳大利亚、欧洲经济区、印度尼西亚、新加坡、瑞士、英国和巴西的未成年人下载不了 18+ 的 App。

所以年龄分级的问卷怎样填，会决定这些地方的未成年人装不装得上。

两个商店都按国家和地区选在哪里上架，不能只去掉美国的一个州，以后随时能加。开头要不要先不在巴西和美国上架，由项目方定。

## 数据

还没有提交过。

## 结论

等第一次提交。

## 复现命令

没有可以运行的。要核对的是上面链接的各条规定，和提交以后审核的答复。

## 留到 G1 之后补的部分

- 开发者账号到位以后，用早期版本提交两个平台，把经过写进“数据”。
- “还要准备的”逐条做完。

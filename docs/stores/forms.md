# 两个后台里其余的问题

App Store Connect 和 Play Console 除了页面上的文字和隐私的问卷，还要答下面这些。按提交的先后排，答案都写好了，标着“项目方定”的先照建议写。2026-12-24 对着两家的说明查过；后台里的叫法和次序常变，以当时看到的为准。

答案变了，要一起改的在最后一节。

## 苹果

### App 信息

| 栏目 | 填什么 |
| --- | --- |
| Bundle ID | `org.usir.app` |
| SKU | `usir`。用户看不到，定了不能改 |
| 主要语言 | 英语（英国） |
| 类别 | 主要：社交。次要：不填 |
| 内容版权：App 里有没有第三方的内容 | 有，并且有必要的权利。社群里显示的是用户自己发的，使用规则写明要有权利才能发，并且让我们存下来、转交 |
| 许可协议 | 先用苹果的标准协议。App 是 AGPL-3.0 的，要不要自己写一份，和 R15-16 的法律意见一起定 |
| 年龄分级 | 见下 |

### 年龄分级

各个答案会算出几岁，见[苹果的表](https://developer.apple.com/help/app-store-connect/reference/app-information/age-ratings-values-and-definitions/)。

| 问什么 | 答 | 为什么 |
| --- | --- | --- |
| 家长控制 | 否 | App 里没有 |
| 核对年龄 | 否 | 最低年龄只写在使用规则里，App 不核对 |
| 不受限制的网页访问 | 否 | 链接在手机的浏览器里打开。App 里只打开 Google 和 Apple 的登录页 |
| 用户生成的内容 | 是 | 社群里的消息、图片、语音和文件，社群的名称和简介 |
| 社交媒体 | 否 | 苹果指的是把内容推给很多人看的信息流，或者类似的发现方式。App 里没有信息流，也没有推荐；目录只能找到社群的名称和简介，看不到里面说了什么。答“是”会算成 13+，不会高过下面自己选的 16+，所以分级不受影响。**请律师看一眼**：有的地方对“社交媒体”另有规定 |
| 消息和聊天 | 是 | |
| 共享位置 | 否 | |
| 广告 | 否 | |
| 脏话或粗俗的玩笑 | 偶尔 | 用户之间说话免不了，使用规则也不禁止 |
| 成熟或暗示性的主题 | 偶尔 | 同上：什么话题都可能谈到 |
| 恐怖；酒、烟、毒品；约会；医疗信息；健康话题 | 无、否 | App 自己没有。贩卖毒品，使用规则不允许 |
| 性内容和裸露，两项 | 无 | 使用规则不允许 |
| 卡通暴力、写实暴力、血腥、枪支和武器 | 无 | 使用规则不允许美化暴力、买卖枪支 |
| 赌博、模拟赌博、比赛、战利品箱 | 无、否 | App 里没有 |
| 更高的年龄分级 | 选 16+ | 照上面答算出来是 9+。使用规则里的最低年龄更高时，苹果[要求](https://developer.apple.com/help/app-store-connect/manage-app-information/set-an-app-age-rating/)自己选高的那一档，规则里写的是 16 岁 |
| 年龄适宜性网址 | `https://www.example.org/en/rules#who` | 可以不填 |

不能选“为儿童制作”。

### 价格和销售范围

- 免费，没有 App 内购买（R14-01）。以后有了付费的增值工具，再加。
- 国家和地区：去掉中国大陆（R16-10）。还有几个地方要先办事，欧盟、英国、法国、美国和巴西，建议第一批也不选，理由在[上线的步骤](../launch.md#要早点开始的准备)第 11 条，**项目方定**。以后随时能加。
- Apple 芯片的 Mac、Apple Vision Pro：都去掉“提供此 App”的勾。不去掉就会自动上架，那里没有试过。
- 只有 iPhone 版，不支持 iPad（工程里的 `TARGETED_DEVICE_FAMILY` 是 1）。首版只做手机（R15-05），平板上的界面没有做过。支持了 iPad 的 App，以后的版本[不能再去掉](https://developer.apple.com/forums/thread/852260)，反过来随时能加；支持了还要交一套 13 英寸的截图。

### 出口合规

| 问什么 | 答 |
| --- | --- |
| App 用哪种加密算法 | 第二项：标准的加密算法，不用或者不只用苹果系统里自带的 |
| 会不会在法国上架 | 交了法国的加密申报就答会，把文件传上去；没有就先答不会，并且在销售范围里去掉法国（**项目方定**） |

- 不在法国上架，苹果那边[不要文件](https://developer.apple.com/help/app-store-connect/reference/app-information/export-compliance-documentation-for-encryption/)，`Info.plist` 里的 `ITSAppUsesNonExemptEncryption` 写 `NO`，以后每次提交不再问。在法国上架的写 `YES`，再填上苹果给的 `ITSEncryptionExportComplianceCode`。定下来以后 WP9 写进工程。
- 苹果[提醒](https://developer.apple.com/documentation/security/complying-with-encryption-export-regulations)，写 `NO` 的可能还要在每年年初向美国政府交一份自我分类的报告。App 的源码是公开的，要不要交，**请律师看**。

### 欧盟的《数字服务法》

第一批不在欧盟上架的，等要加的时候再办。不管是不是，都要在账号里[申报](https://developer.apple.com/help/app-store-connect/manage-compliance-information/manage-european-union-digital-services-act-trader-requirements/)自己是不是“经营者”（trader），不报就不能在欧盟上架。以公司的名义上架的多半是，以个人的名义的看[上线的步骤](../launch.md#先定下来的事)里“家里的地址”那一条，拿不准的问律师。是的话，页面上会公开地址、电话和邮箱：组织用的是邓白氏编码登记的地址，电话和邮箱另填，要收得到验证码。

### 提交时

- 审核用的账号、说明和联系人：[给审核的人](review-notes.md)。
- 版本发布：选“手动发布此版本”。审核通过了不会自己上架，等到[开放注册](../launch.md#第-10-步开放注册)那一步再放。
- 第一次先发 TestFlight 的外部测试：Beta 版描述用[商店的介绍](listing.md#介绍)，反馈邮箱填使用规则里的那个，审核的说明同一份。

## 谷歌

### 商店设置

| 栏目 | 填什么 |
| --- | --- |
| 应用还是游戏 | 应用 |
| 类别 | 社交 |
| 联系方式 | 邮箱必填，用使用规则里的那个，会公开。网站填官网。电话可以不填 |
| 在 Google Play 之外推广 | 关掉 |
| 国家和地区 | 同苹果。中国大陆本来就没有 Google Play |
| 发布方式 | 打开“托管式发布”：审核通过了等我们点了才上架 |
| 自动保护（Play 改动安装包、防止从别处安装） | 关掉。官网也发同一个 App，用户可以从一边换到另一边 |

类别选“社交”，就要守[儿童安全标准](https://support.google.com/googleplay/android-developer/answer/14747720)。选“通讯”也躲不开：不留姓名就能注册的聊天 App 一样要守。

### 应用内容

| 哪一项 | 答 |
| --- | --- |
| 隐私权政策 | [网址](listing.md#网址)。App 里也有链接：注册登录页，和“我的”的“关于” |
| 广告 | 没有 |
| 登录信息 | 全部功能都要先登录。账号和步骤见[给审核的人](review-notes.md) |
| 内容分级 | 见下 |
| 目标受众 | 16 到 17 岁、18 岁以上，和使用规则的最低年龄一致。会不会无意中吸引儿童：不会 |
| 数据安全 | [隐私的问卷](privacy.md) |
| 广告 ID | 不用。安装包里没有 `AD_ID` 这个权限 |
| 儿童安全标准 | [网址](listing.md#网址)；App 里能反映：举报的理由里有“伤害未成年人”；联系人填项目方自己和同一个邮箱（[上线的步骤](../launch.md#要早点开始的准备)第 9 条） |
| 前台服务 | 见下 |
| 新闻、政府、金融、健康 | 都不是，都没有 |

没有要的权限，不用另外申报：短信、通话记录、位置、读照片和视频、精确闹钟、全屏通知、显示在别的应用上面、查看装了哪些应用。安装包里全部的权限写在 `app/android/check_release.sh` 里，组件悄悄多带进来一个，编译就停下。

### 内容分级

类别选“社交网络、论坛、用户内容分享”这一类：App 里主要是用户自己写的（[谷歌的说明](https://support.google.com/googleplay/android-developer/answer/6159973)）。问题只有在后台里才看得到，常会问的事实是：

| 问到 | 答 |
| --- | --- |
| 用户能不能互相交流、交换内容 | 能：文字、图片、语音、文件。社群和私聊都有 |
| 能不能拉黑别人 | 能 |
| 能不能举报用户和内容 | 能：成员、消息、文件、私聊里的人和整个社群 |
| 内容有没有人管 | 社群由群主和管理员管，服务器的运营者处理举报。目录里的社群要过关键词，有疑问的人工看 |
| 能不能只和认识的人来往 | 能：可以不接受社群成员的私聊请求。陌生人要先发请求 |
| 会不会把用户现在的位置给别人看 | 不会 |
| 能不能买数字商品，有没有赌博 | 都没有 |
| 暴力、性、毒品、脏话这类内容 | App 自己没有。使用规则不允许露骨的色情、美化暴力和买卖毒品 |
| 是不是浏览器或者搜索引擎，是不是新闻 | 不是 |

算出来的分级会因地区不同。

### 前台服务

App 只有一个，类型是 `specialUse`（[ADR 0027](../adr/0027-android-push-channels.md) 第 5 条）。表里要四样：用来做什么；系统推迟它会怎样，打断它会怎样；一段视频；用途从列出来的里选，没有合适的自己写。下面的英文照抄。

用途（自己写）：

```text
Announce new messages on phones without a working push service (messaging connection turned on by the user)
```

用来做什么：

```text
U社 is a messenger for communities and private chats. It normally learns of new messages through Google push. Some phones cannot use it: they have no Google Play services, or cannot reach Google's servers. Users of such phones, and users who do not want a push service, can choose "The app stays connected" under Me > Notifications.

Only then does the foreground service run. It keeps one connection to the messaging server that the user has chosen, waits for new messages, and shows a notification for each of them. It does nothing else: no location, no sensors, no analytics, no advertising.

It is off by default and only the user turns it on. While it runs, a notification says so. The user turns it off on the same page, or by logging out.

No other type fits. "dataSync" ends after six hours a day and may not start when the phone starts, but messages arrive at any time. "remoteMessaging" is for passing messages between a user's own devices.
```

系统推迟它会怎样：

```text
This connection is the only way by which such a phone hears of a new message while the app is closed. If the system puts it off, messages are announced minutes or hours late, when the conversation is already over. Tasks that the system runs when it suits (WorkManager, JobScheduler) have that same delay, so they cannot replace it.
```

系统打断它会怎样：

```text
From that moment the phone announces no messages at all, and the user has no way of noticing it. They learn of what they missed only when they open the app again.
```

视频约一分钟，用没有 Google 服务的手机或者模拟器录，界面用英文，放在 YouTube（不公开列出）或者 Google 云端硬盘（有链接的人能看），链接填进表里。要让人看到用户在 App 里自己打开它的每一步：

1. 打开 App，已经登录。点 Me，再点 Notifications。
2. 在 How notifications reach this phone 里点 The app stays connected。再点 Let the app work while the phone sleeps，手机问让不让，点允许。
3. 拉下通知栏：有一条 Waiting for new messages。
4. 回到桌面，锁屏。用另一台手机发一条消息，锁屏上马上出来一条通知。
5. 点开通知，看到那条消息。
6. 回到 Notifications 那一页，换成 Let the app choose。拉下通知栏：那一条没有了。

### 电池优化的例外

`REQUEST_IGNORE_BATTERY_OPTIMIZATIONS` 没有单独的表，审核问起来照这样答：

```text
The app asks for this only after the user has chosen "The app stays connected", and only when they tap "Let the app work while the phone sleeps". It is a chat app, and this choice is for phones on which Google push does not work; without the exemption a connection that broke while the phone sleeps is not set up again until it wakes. Nothing else in the app depends on the user's answer.
```

## 改了哪些要回来改这里

- App 加了广告、统计、位置、付费、信息流或者推荐：分级、隐私的问卷和商店的介绍都要改，先告诉 WP9。
- 使用规则里的最低年龄、不允许的内容：两家的年龄分级和目标受众。
- 安卓多要一个权限：谷歌的“应用内容”。

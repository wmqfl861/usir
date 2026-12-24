# 商店页面上的文字

两个商店的页面上写什么，中英文各一份，照抄进后台。内容和官网的首页一致，改了官网的介绍，这里也跟着改。提交之前拿着要提交的那一版逐句对一遍，App 里没有的不能写（苹果的[审核规定](https://developer.apple.com/app-store/review/guidelines/#accurate-metadata) 2.3）。

- 要项目方看过再用。改哪一句都行，长度由 `app/test/stores/listing_test.dart` 检查：代码块前面的注释写着是哪个商店、哪种语言、哪一栏。
- 语言：两家都选“英语（英国）”和“简体中文”，主要语言用英语：没有这两种语言的地区，看到的是主要语言那一份。
- 苹果那一份不写安卓、谷歌的商店和别的手机系统（2.3.10）。用 Google 账号登录是一种登录方式，可以写。
- 名称、副标题和简短说明里不写价钱、排名、“免费”“最好”，不用表情符号（[谷歌的规定](https://support.google.com/googleplay/android-developer/answer/9898842)，苹果的 2.3.7）。

## 两家一样的

### 名称

苹果 2 到 30 个字符，谷歌最多 30 个。只叫 U社（R16-01）。

<!-- apple zh-Hans name -->
```text
U社
```

<!-- apple en-GB name -->
```text
U社
```

<!-- google zh-CN name -->
```text
U社
```

<!-- google en-GB name -->
```text
U社
```

### 网址

域名定下来以后，把 `www.example.org` 换成真的（[上线的步骤](../launch.md#先定下来的事)）。

| 栏目 | 英文 | 中文 |
| --- | --- | --- |
| 隐私说明（两家） | `https://www.example.org/en/privacy` | `https://www.example.org/privacy` |
| 支持网址（苹果，必填） | `https://www.example.org/en/help` | `https://www.example.org/help` |
| 营销网址（苹果）、网站（谷歌） | `https://www.example.org/en/` | `https://www.example.org/` |
| 注销账号（谷歌） | `https://www.example.org/en/delete-account` | — |
| 儿童安全标准（谷歌） | `https://www.example.org/en/child-safety` | — |

苹果要求支持网址打开来就有[真的联系方式](https://developer.apple.com/help/app-store-connect/reference/app-information/platform-version-information/)，官网的“帮助和联系”第一段就是收信的邮箱。项目方填上运营者和邮箱以前，官网这几页都注明是草稿，那时还不能提交（[上线的步骤](../launch.md#要早点开始的准备)第 8 条）。

## 苹果

### 副标题

最多 30 个字符。

<!-- apple zh-Hans subtitle -->
```text
自己建群，私聊加密，完全开源
```

<!-- apple en-GB subtitle -->
```text
Communities and private chats
```

### 宣传文本

最多 170 个字符。写在介绍的上面，以后随时能改，不用再审。

<!-- apple zh-Hans promotional -->
```text
任何人都可以建立有多个频道的社群，按兴趣找到别人的社群，也可以和别人私聊。私聊端到端加密，双方同时开着 App 时在两台手机之间直连。源码全部公开。
```

<!-- apple en-GB promotional -->
```text
Start a community with several channels, find others by interest, and chat privately with end-to-end encryption. All of the source code is public.
```

### 关键词

最多 100 个字节，一个汉字算三个；用半角逗号隔开，逗号后面不空格；每个词要多于两个字。不写 App 自己的名字，不写别的 App 和公司的名字。

<!-- apple zh-Hans keywords -->
```text
兴趣社群,社群平台,私密聊天,端到端加密,加密聊天,开源软件,自建服务器
```

<!-- apple en-GB keywords -->
```text
community,channels,group chat,private chat,encrypted,end-to-end,open source,self-hosted,interests
```

### 介绍

最多 4000 个字符，纯文字。

<!-- apple zh-Hans description -->
```text
U社 是一个完全开源的社群平台。注册以后，任何人都可以建立有多个频道的社群，按兴趣在公开的目录里搜索、加入社群，也可以和别人私聊。

自由建群
• 每个人都可以建立自己的社群，分频道交流，发文字、图片、语音和文件，并任命管理员协助审核入群申请、管理成员。
• 社群可以自由加入，也可以要求审核或者凭邀请加入。想公开招募成员的社群可以上架到目录，让人按兴趣分类和标签找到。
• 用手机号、邮箱、Apple 或 Google 账号就能注册，不需要自己搭建服务器。

私密
• 私聊和需要审核或邀请才能加入的社群端到端加密，服务器上只有密文。自由加入的社群不加密。
• 双方同时开着 App 时，私聊在两台手机之间直连，这样传的消息只在双方的手机上。也可以选择私聊绝不使用服务器：消息只在双方同时在线时传送，不在任何服务器上保存（发起私聊时附带的一段话除外），代价是常常要等对方上线。
• 还可以用密钥身份注册：不填任何个人信息，由 App 在手机上生成的密钥作为身份。手机和备份都丢了，这个身份就找不回来。
• App 不读手机的通讯录，也没有接入第三方的统计。
• 服务器仍然看得到账号、社群的成员名单和消息的收发时间。哪些信息经过谁、留在哪里，写在官网的隐私说明里。

没有后顾之忧
• 源码全部公开，我们自己设计的通信协议也有公开的说明。任何人都可以查看，也可以自己部署服务器继续使用。
• 聊天记录保存在手机上。账号被封或者服务器连不上时，仍然可以在 App 里阅读和导出聊天记录，导出联系人和已加入社群的清单。

不被打扰
• 陌生人要先发请求，你同意了才能私聊。
• 可以拉黑任何人，举报成员、消息和整个社群。

自建服务器
社群和私聊默认使用官方服务器，也可以改用自建服务器，两者之间互通。
```

<!-- apple en-GB description -->
```text
U社 is a fully open-source platform for communities. Once signed up, anyone can start a community with several channels, search the public directory for communities by interest and join them, and chat privately with others.

Start your own community
• Everyone can start a community, talk in its channels with text, pictures, voice messages and files, and appoint admins to help review join requests and manage members.
• A community can be open to anyone, or need approval or an invitation to join. A community that wants new members can be listed in the directory, where people find it by interest category and tags.
• A phone number, an email address, or an Apple or Google account is enough to sign up; there is no need to run a server of your own.

Private
• Private chats, and communities that need approval or an invitation to join, are end-to-end encrypted: servers hold only ciphertext. Communities open to anyone are not encrypted.
• When both people have the app open, a private chat goes directly between the two phones, and messages sent this way are only on the two phones. You can also choose never to use a server for private chats: messages then go only when both of you are online and are not kept on any server (apart from the note sent with a chat request), at the cost of often waiting for the other person.
• You can also sign up with a key identity: no personal information, just a key the app makes on your phone. If both the phone and its backup are lost, the identity cannot be recovered.
• The app does not read the contacts on your phone, and has no third-party analytics.
• Servers still see accounts, the member lists of communities, and when messages are sent and received. What passes through whom, and what is kept where, is in the privacy policy on our website.

Nothing to worry about later
• All of the source code is public, and so are descriptions of the protocols we designed. Anyone can read them, and anyone can run a server to keep using U社.
• Chats are kept on your phone. If your account is suspended or the server cannot be reached, you can still read and export your chats in the app, and export your contacts and the list of communities you are in.

Undisturbed
• Strangers have to send a request first; you chat once you accept it.
• You can block anyone, and report members, messages and whole communities.

Run your own server
Communities and private chats use the official server by default; they can use a self-hosted server instead, and the two work together.
```

## 谷歌

### 简短说明

最多 80 个字符，一句话的不加句号。

<!-- google zh-CN short -->
```text
自己建群、分频道交流，按兴趣找到社群；私聊端到端加密，源码全部公开
```

<!-- google en-GB short -->
```text
Open-source communities with channels, and end-to-end encrypted private chats
```

### 完整说明

最多 4000 个字符。比苹果那一份多一段“新消息的提醒”：App 自己保持连接的那个前台服务，审核时要在页面上找得到（[要填的表](forms.md#前台服务)）。

<!-- google zh-CN description -->
```text
U社 是一个完全开源的社群平台。注册以后，任何人都可以建立有多个频道的社群，按兴趣在公开的目录里搜索、加入社群，也可以和别人私聊。

自由建群
• 每个人都可以建立自己的社群，分频道交流，发文字、图片、语音和文件，并任命管理员协助审核入群申请、管理成员。
• 社群可以自由加入，也可以要求审核或者凭邀请加入。想公开招募成员的社群可以上架到目录，让人按兴趣分类和标签找到。
• 用手机号、邮箱、Google 或 Apple 账号就能注册，不需要自己搭建服务器。

私密
• 私聊和需要审核或邀请才能加入的社群端到端加密，服务器上只有密文。自由加入的社群不加密。
• 双方同时开着 App 时，私聊在两台手机之间直连，这样传的消息只在双方的手机上。也可以选择私聊绝不使用服务器：消息只在双方同时在线时传送，不在任何服务器上保存（发起私聊时附带的一段话除外），代价是常常要等对方上线。
• 还可以用密钥身份注册：不填任何个人信息，由 App 在手机上生成的密钥作为身份。手机和备份都丢了，这个身份就找不回来。
• App 不读手机的通讯录，也没有接入第三方的统计。
• 服务器仍然看得到账号、社群的成员名单和消息的收发时间。哪些信息经过谁、留在哪里，写在官网的隐私说明里。

新消息的提醒
• 平时用 Google 的推送。Google 只知道什么时候有提醒，看不到是谁发的、说了什么。
• 不想用或者用不了 Google 的推送时，可以换成 UnifiedPush，或者打开“App 自己保持连接”：App 一直连着你的服务器，新消息一到就提醒。这时通知栏里一直有一条通知，费电多一些，随时能关掉。

没有后顾之忧
• 源码全部公开，我们自己设计的通信协议也有公开的说明。任何人都可以查看，也可以自己部署服务器继续使用。
• 聊天记录保存在手机上。账号被封或者服务器连不上时，仍然可以在 App 里阅读和导出聊天记录，导出联系人和已加入社群的清单。

不被打扰
• 陌生人要先发请求，你同意了才能私聊。
• 可以拉黑任何人，举报成员、消息和整个社群。

自建服务器
社群和私聊默认使用官方服务器，也可以改用自建服务器，两者之间互通。
```

<!-- google en-GB description -->
```text
U社 is a fully open-source platform for communities. Once signed up, anyone can start a community with several channels, search the public directory for communities by interest and join them, and chat privately with others.

Start your own community
• Everyone can start a community, talk in its channels with text, pictures, voice messages and files, and appoint admins to help review join requests and manage members.
• A community can be open to anyone, or need approval or an invitation to join. A community that wants new members can be listed in the directory, where people find it by interest category and tags.
• A phone number, an email address, or a Google or Apple account is enough to sign up; there is no need to run a server of your own.

Private
• Private chats, and communities that need approval or an invitation to join, are end-to-end encrypted: servers hold only ciphertext. Communities open to anyone are not encrypted.
• When both people have the app open, a private chat goes directly between the two phones, and messages sent this way are only on the two phones. You can also choose never to use a server for private chats: messages then go only when both of you are online and are not kept on any server (apart from the note sent with a chat request), at the cost of often waiting for the other person.
• You can also sign up with a key identity: no personal information, just a key the app makes on your phone. If both the phone and its backup are lost, the identity cannot be recovered.
• The app does not read the contacts on your phone, and has no third-party analytics.
• Servers still see accounts, the member lists of communities, and when messages are sent and received. What passes through whom, and what is kept where, is in the privacy policy on our website.

Notifications of new messages
• They normally come by Google push. Google only learns when there is a notification, not who wrote or what they said.
• If you do not want Google push, or it does not work on your phone, you can use UnifiedPush instead, or let the app stay connected: it keeps a connection to your server and tells you of new messages as they come. Your phone then shows a notification all the time, and the app uses more battery. You can turn it off whenever you like.

Nothing to worry about later
• All of the source code is public, and so are descriptions of the protocols we designed. Anyone can read them, and anyone can run a server to keep using U社.
• Chats are kept on your phone. If your account is suspended or the server cannot be reached, you can still read and export your chats in the app, and export your contacts and the list of communities you are in.

Undisturbed
• Strangers have to send a request first; you chat once you accept it.
• You can block anyone, and report members, messages and whole communities.

Run your own server
Communities and private chats use the official server by default; they can use a self-hosted server instead, and the two work together.
```

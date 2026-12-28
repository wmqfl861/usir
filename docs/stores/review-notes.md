# 给审核的人

审核的人要能登录，看得到内容，找得到举报、拉黑和注销，不然就会退回（[报告 15](../verification/15-app-store-review.md#最可能被退回的几处) 的第 6 点）。这里是照抄进后台的说明，和提交之前要在官方服务器上备好的东西。

说明里带引号的是 App 里的英文名字，由 `app/test/stores/listing_test.dart` 和 App 的文字对照：App 改了名字，这里也要改。`[方括号]` 里的提交时填。

## 提交之前备好

1. **两个审核用的账号**，苹果和谷歌各一个。一个账号同时只能在一台手机上，两边一起审会互相挤下线。都用密钥身份：用邮箱和手机号登录要收验证码，审核的人收不到。12 个词只填进后台，不发到别处。
2. **提前几天注册。** 新的密钥身份头几天有的上限低一些。
3. **另外两个账号，B 和 C。** B 和审核用的账号有一段私聊；C 给它发一个请求，不回答，让审核的人自己接受、拒绝、举报或者拉黑。
4. **两个社群。** 审核用的账号是一个的群主：要审核才能加入，有两三个频道，有人在等审核。另一个自由加入，它是成员。里面有文字、图片、语音和文件，都是编的，不用真人的名字和照片。
5. **邀请码关掉**：`usir-admin config set auth.invite_code_required=false`。还不想开放的话，把邀请码写进说明。
6. 审核期间服务器要一直开着，每天看一眼后台有没有新的举报。
7. **每次提交之前登录一遍。** 上一次的审核可能退出了社群、注销了账号，照上面补上。

## 苹果

填在“App 审核信息”。要登录：是；用户名填 `Key identity (no user name)`，密码填 12 个词。联系人的姓名、邮箱和带 `+` 的电话由项目方填。备注不超过 4000 个字节：

<!-- apple en-GB notes -->
```text
U社 is an open-source app for communities with channels and for private chats between two people. It is free, with no in-app purchases and no advertising.

LOGGING IN
Everything needs an account. The test account is a "key identity". It logs in with 12 words: no email address, no phone number, no code.
1. Tap "Continue with a key identity", then "Log in to one you have".
2. Enter the 12 words from the password field, in that order.
An account is used on one phone at a time. A login on a second phone logs the first one out.
You can also make an account of your own without giving any data: "Continue with a key identity" > "Create a key identity". Apple, Google, email and phone number work as well.

WHAT IS THERE
- "Communities": the account owns one community (people apply to join; end-to-end encrypted) and is a member of another one that anyone can join.
- "Messages": a private chat with a second test account, and a chat request that waits for an answer.
- "Find communities or paste a link" searches the public directory.

CONTENT OF USERS (1.2)
- Filter: before a community is listed in the public directory, its texts are checked for forbidden words, and doubtful ones wait for a person.
- Report: press and hold a message, or open the page about a person or a community, then "Report" or "Report this community". Reports go to the owner and the admins, or to us as operators of the server. We deal with them within [24 hours].
- Block: "Block" on the page about a person.
- Contact: [email address], also on https://www.example.org/en/rules#contact
- Nobody is matched with strangers. A private chat starts only when the other person accepts a request, and every community has an owner.

DELETING AN ACCOUNT (5.1.1)
"Me" > "Account and backup" > "Delete account", for every way of logging in. Please try it with an account of your own and keep the test account.

KEY IDENTITIES
The phone makes the key; the server has no email address, phone number or name for such an account. Before it is registered, the user has to confirm three risks, write 12 words down and enter some of them again.

ENCRYPTION
Private chats, and communities that not everyone can join, are end-to-end encrypted with published algorithms. We cannot read them. A report contains only the messages that the reporter chooses.

PERMISSIONS
Each is asked for when it is first needed. Camera: scanning QR codes. Microphone: recording voice messages. Local network: private chats go directly from phone to phone when both people have the app open, and messages are moved to a new phone. Photos: saving a picture.
```

第一次提交以后，每一版在开头加一段这一版改了什么，要具体（2.3.1）。

## 谷歌

填在“应用内容”的“登录信息”：全部功能都受限，加一条。用户名和密码同上。其他说明：

<!-- google en-GB notes -->
```text
Everything needs an account. The test account logs in with 12 words: no email address, phone number or code.
1. Tap "Continue with a key identity", then "Log in to one you have".
2. Enter the 12 words from the password field, in that order.
An account is used on one phone at a time: a second login ends the first. You can also make an account of your own without giving any data: "Create a key identity".
```

谷歌没有给审核写备注的地方，前台服务的说明填在[它自己的表](forms.md#前台服务)里。

因为密钥身份在网页上注销不了被退回时，这样回：

```text
Accounts made with an email address, a phone number, Google or Apple can be deleted on https://www.example.org/en/delete-account without the app.

A "key identity" is different: it has no email address, phone number or name. The only proof of who owns it is a key that never leaves the phone. A web page cannot tell the owner from anybody else, and if it asked for the 12 words, people would learn to type them into web pages. So this kind of account is deleted in the app: "Me" > "Account and backup" > "Delete account". Whoever has already removed the app can install it again, log in with the 12 words and delete the account there. The web page says so.
```

还是不收，就是报告 15 第 1 点的备选，先问项目方。

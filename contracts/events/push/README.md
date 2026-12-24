# 推送的约定（C6）

手机上的提醒怎样到达：账号所在的服务器把“哪个房间来了哪条消息”发给项目方的推送网关，网关转给推送服务，手机收到以后自己取回这条消息、解密、显示。推送服务在 iPhone 上是苹果的；在安卓上是谷歌的，或者用户装的 UnifiedPush 分发应用的。这里写 App 登记推送时写什么、手机收到什么。网关怎么装、谁看得到什么，见 [ADR 0012](../../../docs/adr/0012-push-gateway.md)。

代码：`core/usir-notify/src/push.rs` 由手机给的推送标识写出登记，`core/usir-types/src/push.rs`（C2 `Pushers`）把它交给服务器，`core/usir-notify/src/webpush.rs` 读安卓手机收到的；界面和原生代码经 C1 `PushApi`。

## 登记

`POST /_matrix/client/v3/pushers/set`，`kind` 是 `http`，不写 `append`：手机换了账号，原来那个账号的登记就没了。

| 字段 | 安卓（Web Push） | 苹果 |
| --- | --- | --- |
| `app_id` | `endpoint` 在谷歌的推送服务（`fcm.googleapis.com`）时是 `<app>.android`，在别处是 `<app>.unifiedpush` | `<app>.ios`；从 Xcode 直接装的 App 是 `<app>.ios.sandbox` |
| `pushkey` | App 的 P-256 公钥（`p256dh`）：未压缩的 65 字节，base64url，不带 `=` | 设备令牌的 base64，普通的字母表，带 `=` |
| `data`，除了三样共有的 | `endpoint`、`auth`、`events_only` | `default_payload` |

`<app>` 是全局常量 `app_id`。`data` 的格式见 [`pusher-data.schema.json`](pusher-data.schema.json)，两个例子依次是 Web Push 和苹果。

其余的字段不多说一点手机和用户的事：`app_display_name`、`device_display_name`（`Android` 或 `iPhone`）和 `lang` 在每部手机上都一样；`profile_tag` 是这台设备的设备 ID，服务器本来就知道，App 靠它认出自己的登记，一台设备只留一条。

`data` 里不能有 `only_last_per_room`：推送服务会因此看到房间编号的散列，同一个房间的成员都一样，它就看得出谁和谁在同一个房间里。

`pushkey`、`endpoint` 和 `auth` 加在一起就能往这部手机发推送，日志里都不出现。

## 手机收到的

| 通道 | 内容 |
| --- | --- |
| 安卓 | 一段密文（[RFC 8291](https://www.rfc-editor.org/rfc/rfc8291)），解开以后正好是 `{"room_id": "…", "event_id": "…"}` |
| 苹果 | `default_payload` 里写的 `aps`，旁边是 `room_id` 和 `event_id` |

- 没有 `event_id` 的不理会。账号的另一个 App 发已读回执时，服务器会另发一条只有未读数的（我们的 App 不发回执）；发给安卓的由网关按 `events_only` 丢掉。
- 苹果的那段文字（`NOTICE_NEW_MESSAGE`，在 App 的 `Localizable.strings` 里）是通用的“有新消息”。通知扩展来不及或者取不到消息时，手机显示的就是它。

## 免打扰

用户设成免打扰的房间，在账号的推送规则里各有一条，`actions` 是空的。服务器照它不为这个房间发推送，App 自己保持的连接也不会为它醒。

| | 种类 | 名字 | 条件 |
| --- | --- | --- | --- |
| 全部不提醒 | `override` | `org.usir.muted.<房间编号>` | `event_match`：`key` 是 `room_id`，`pattern` 是房间编号 |
| 只在有人 @ 自己时提醒 | `room` | 房间编号 | |

- 私聊用第一种。社群的每个频道一条：加密的社群用第一种，服务器看不到谁被提到；不加密的用第二种，用户连 @ 自己的也不要时用第一种。
- 社群的空间也有一条，种类和频道的一样。空间里没有人说话，它代表用户的选择：频道都跟着它，账号的下一台手机也从它知道。
- 一个房间只留一条。换一种时先写新的，再删旧的。
- 退出、被移出、社群解散、频道或者私聊删除以后，它们的规则也删掉。

什么时候写、没有网时怎样，见 [ADR 0039](../../../docs/adr/0039-muted-conversations.md)。

## 安卓：谷歌和 UnifiedPush 是同一种

谷歌的推送服务也收 Web Push，和 UnifiedPush 的那些推送服务没有两样。两边都是这样登记的：

1. App 向手机上的谷歌服务，或者用户装的分发应用，要一个地址（`endpoint`），同时交出网关的 VAPID 公钥（常量 `push_vapid_public_key`）。推送服务以后只收网关签过名的推送。
2. 核心库生成一对 P-256 密钥和 16 字节的 `auth`。私钥和 `auth` 放在手机的安全存储里，原生代码和界面都拿不到；公钥和 `auth` 写进登记。每次登录都换一套，退出时删掉：发给上一个账号的推送晚到了也解不开，服务器之间也对不出两个账号用过同一部手机。
3. 网关加密以后往 `endpoint` 发。推送服务看得到的是密文、它的大小和时间，看不到房间、消息和服务器。

所以谷歌也不知道是哪个房间、哪条消息，项目方也不用为推送开 Firebase 项目，安装包里没有谷歌的闭源组件。

`app_id` 还是分成两个：网关给每个编号的请求各留 20 个位置，UnifiedPush 的哪个推送服务只收不答时，占住的不是谷歌的位置。

网关只往名单上的推送服务发（常量 `push_services`，和 `install.sh --push-endpoints` 的默认值一样），不在名单上的它悄悄丢掉。所以 App 登记之前先比对，地址里的主机不在名单上就答 `USIR_PUSH_SERVICE_NOT_SUPPORTED`，由界面告诉用户：换一个分发应用，或者让 App 自己保持连接。

## UnifiedPush 一律经过项目方的网关

有的推送服务自带转换网关（例如 `ntfy.sh`），用它的话，信号不经过项目方。我们不用：它转来的不加密，推送服务就看得到房间和消息的编号，还有是哪台服务器发来的；经过项目方的网关，推送服务只看得到一段密文。自己架设推送服务的用户因此用不上它，这一版里用保持连接代替。

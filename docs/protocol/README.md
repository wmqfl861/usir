# 自研协议的公开文档

需求要求自研部分的协议公开（R15-15）。自研协议在实现的同时把文档写好，与代码一起更新。

文档写给第三方实现者看：想自己做客户端、服务器或者社群目录的人，照着写就能互通，不依赖读者看过我们的代码。每一份讲清楚消息格式、状态机、密码学构造和错误处理。机器可读的约定在 [`contracts/`](../../contracts/)：事件的 JSON Schema（[`events/`](../../contracts/events/)）、HTTP 接口的 OpenAPI（[`http/`](../../contracts/http/)）、直连协议的 Protobuf（[`proto/`](../../contracts/proto/)）、[错误码](../../contracts/errors/)。数据格式的说明也在那里，下面一起列出。写完可以用测试向量核对，它们在 [`contracts/testvectors/`](../../contracts/testvectors/)。

| 文档 | 讲什么 | 测试向量 | 负责方 |
| --- | --- | --- | --- |
| **账号和身份** | | | |
| [账号 ID](../../contracts/formats/account-id.md) | 两种账号 ID 怎样写、怎样解析 | `account-id/` | WP4 |
| [密钥身份](../../contracts/formats/identity.md) | 种子和助记词，密钥的推导，身份声明，更换密钥，联系人怎样记住和核对一个人，用密钥登录，恢复 | `identity/` | WP4 |
| [签名的通用做法](../../contracts/formats/signing.md) | 规范 JSON，U社 自己签名的对象一律怎样签、怎样核对 | `signing/` | WP4 |
| [第三方登录的随机数](../../contracts/formats/oidc-nonce.md) | 怎样让一份身份令牌只能用在一台服务器上 | `oidc-nonce/` | WP4 |
| [链接和二维码](../../contracts/formats/links.md) | 用户和社群的链接，迁移的二维码，第三方登录的回调 | `links/` | WP4 |
| **私聊** | | | |
| [请求和同意](wp5-requests.md) | 一段私聊怎样开始和结束，收到的一方核对什么、什么时候不出声 | | WP5 |
| [送达确认和补发](wp5-delivery.md) | 直连、中继、经服务器三条路，消息的编号和次序，回执，补发，撤回，叫对方上线 | | WP5 |
| [直连通道的会话层](wp5-session.md) | 两台手机之间的握手，每一帧怎样加密和编码 | `p2p/` | WP5 |
| [加密记录的封装](../../contracts/formats/sealed-record.md) | 存在服务器上、只给自己读的小记录，例如私聊的对方是谁 | `sealed/` | WP4 |
| **换手机** | | | |
| [两台手机面对面迁移](wp4-migration.md) | 新旧手机怎样互相认出来，连上以后说什么 | `migration/` | WP4 |
| [备份文件](../../contracts/formats/backup.md) | 用密码加密的完整备份和密钥文件，可以自己写工具读出来 | `backup/` | WP4 |
| [联系人和社群清单](../../contracts/formats/contacts.md) | 人可以直接读的文本文件 | | WP4 |
| **服务器之间** | | | |
| [互通、上架和举报的转交](wp10-servers.md) | 怎样判断对方是不是 U社 的服务器，社群怎样上架和搜索，举报怎样转交，怎样用一条消息的密钥核对 | `report/` | WP10 |
| **发布** | | | |
| [服务器版本清单](../../contracts/formats/server-release.md) | 服务器的每一版怎样签名，安装和升级时怎样核对 | `server-release/` | WP1 |
| [安卓版本清单](../../contracts/formats/android-release.md) | 官网版的安卓 App 怎样检查更新 | `android-release/` | WP9 |

## 还没有写成一篇的

社群：空间和频道怎样组成一个社群，谁能改什么，服务器怎样让所有频道保持一致，申请和邀请，加入之前的消息由谁的手机交给新成员。各部分已经写在别处：社群的空间说了算（[ADR 0002](../adr/0002-community-space-is-the-source-of-truth.md)）、密钥给谁（[ADR 0008](../adr/0008-key-recipient-rules.md)）、历史密钥包（[ADR 0009](../adr/0009-history-key-bundles.md)）、消息的编号和怎样认出抄来的一份（[ADR 0033](../adr/0033-messages-of-channels.md)），事件在 [`contracts/events/community/`](../../contracts/events/community/)，接口在 [`client-community.yaml`](../../contracts/http/client-community.yaml) 和 [`public-community.yaml`](../../contracts/http/public-community.yaml)。发布之前（G4）由 WP2 和 WP6 合成给第三方看的（[#1056](https://github.com/wmqfl861/usir/issues/1056)）。

## 加一份

文件名以 `wp<编号>-` 开头，在上面的表里加一行。

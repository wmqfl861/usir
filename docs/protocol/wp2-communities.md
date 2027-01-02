# 社群：空间、频道，和服务器怎样让它们一致

- 负责方：WP2
- 状态：已经实现，本文和代码一致。事件和接口的约定现在标着 `draft`，冻结之前还可能加字段
- 机器可读的定义：事件在 `contracts/events/community/`，服务器之间的接口在 `contracts/http/public-community.yaml`，App 和自己的服务器之间的在 `contracts/http/client-community.yaml`，错误码在 `contracts/errors/community.yaml`
- 测试向量：第 3.4 节的建房事件和房间 ID 由 Synapse 算出，核心库的测试（`core/usir-types/src/room_creation.rs`）用的也是它们
- 参考实现：服务器一侧是 Synapse 模块的 `server/synapse-modules/usir_synapse/community/`、`retention/` 和 `media/`，手机一侧是 `core/usir-community/`

本文写给第三方实现者：想做一个能用社群的 Matrix 客户端，想让自己的 Matrix 服务器上的人加入 U社 的社群，或者想让自己的服务器也能办社群的人。读者要熟悉 Matrix 的客户端接口和服务器之间的接口。做客户端的人读完本文，接着读[手机替成员做什么](wp6-communities.md)。

不在本文里的有：手机把消息的密钥发给谁、怎样把加入之前的消息交给新成员、消息的编号、每个社群里的昵称、向群主和管理员举报（[wp6-communities.md](wp6-communities.md)），判断一台服务器是不是 U社 的服务器、上架、运营者之间转交举报（[wp10-servers.md](wp10-servers.md)），社群的链接和二维码（[links.md](../../contracts/formats/links.md)）。

## 1. 社群是什么

一个社群是 Matrix 里的一个空间（space），加上属于它的几个频道，每个频道是一个房间。

**空间说了算。** 谁是成员、谁是群主和管理员、有哪些频道、怎样加入、消息留多久，都写在空间里。群主和管理员只在空间里做事：写一个状态事件，或者改一个人的成员身份。社群的服务器看到以后把每个频道改成一样，再把结果写回空间。这件事叫**对账**。频道的权限和名称谁也不能直接改，也不能只把一个人移出某一个频道，群主也不行。

所以客户端比较省事：读空间的当前状态，就知道现在生效的是什么；要改什么，在空间里写一次。

有三方：

| | 是什么 | 在社群里做什么 |
| --- | --- | --- |
| App | 成员的手机 | 在空间里写，在频道里说话，接受邀请；加密的社群里，把消息的密钥交给新成员 |
| 成员的服务器 | 成员的账号所在的服务器，每台都存着空间和频道的一份 | 拦下自己的用户不合规则的写入，存自己的用户发的文件，到期删掉自己那一份消息 |
| 社群的服务器 | 群主的账号所在的服务器，空间和频道都是它建的 | 对账，另外也做成员的服务器做的事 |

成员和管理员可以在任何一台服务器上，群主只能在社群的服务器上。

**权限靠 Matrix 自己的规则。** 谁能写什么、谁能移出谁、怎样才进得来，都写成房间的权限等级和加入规则，每一台 Matrix 服务器都照着检查。不用 U社 的 App，或者服务器没有装 U社 的模块，也越不过去。Matrix 只看等级，不看一个 `org.usir.*` 事件里写的是什么，这一部分由第 4.2 节的检查补上。

## 2. 共同的规则

- 指一个社群要两样：社群的服务器名 `server_name`，和空间的房间 ID `space_id`。房间版本 12 的房间 ID 里没有服务器名，只有 ID 找不到是哪台服务器。
- `org.usir.*` 事件的内容都带整数 `v`，现在是 1；清空一个设置时写空的 `{}`，没有 `v`。不认识的字段忽略，`v` 更大的照认识的字段读。`m.*` 是 Matrix 的标准事件，没有 `v`。
- 时间是 UTC 的毫秒数。文字的长短按 Unicode 码位数。服务器名只有小写。
- 一个事件最多 64 KiB，是 Matrix 的规定，本文的几处上限由它而来。
- HTTP 接口出错时用 Matrix 的错误格式：`errcode` 给程序判断，`error` 只给开发者看。答 429 时，`retry_after_ms` 是要等多久。
- 数字都是默认值。运营者能改的列在第 12 节。

本文的例子是同一个社群：它在 `hs1.usir.test` 上，群主是 `@u7x3kq2mzab4c5d6e:hs1.usir.test`，管理员 `@u2abcdefghijklmno:hs2.usir.test` 在另一台服务器上。

## 3. 房间

### 3.1 服务账号

空间和频道都由社群的服务器上的**服务账号** `@usir-service:<服务器名>` 建，房间版本是 12。这一版的规则是：建房的账号权限没有上限，谁也收不走，它也不写进权限事件的 `users`。所以：

- 建房事件里不要写 `additional_creators`，不然那些账号有一样的权限。
- 服务账号在每个房间里，但是不算成员：人数里没有它，它当不了群主和管理员，也不能被禁言，App 不给它任何密钥。
- App 认服务账号，凭的是空间由它建，不凭名字。服务器之间有几处凭名字（第 10 节），所以自己做社群的服务器时，也用 `usir-service` 这个名字。

### 3.2 空间

建空间时一起写下的状态：

| 事件 | 内容 |
| --- | --- |
| `m.room.create` | `type` 是 `m.space`；`org.usir.origin` 写着建的时候加不加密（第 3.4 节） |
| `m.room.power_levels`、`m.room.join_rules` | 见第 4.5 节和第 5.1 节 |
| `m.room.history_visibility` | `shared` |
| `m.room.guest_access` | `forbidden` |
| `m.room.name`、`m.room.topic`、`m.room.avatar` | 社群的名称、简介和头像，后两个可以没有 |
| `org.usir.community`、`org.usir.community.roles`、`org.usir.community.channels` | 设置、管理员名单、频道列表（第 4.1 节） |

空间里没有聊天，只有状态、成员的变动，和服务账号抹掉申请的回答时写的删除事件（第 5.3 节）。

每建好一个频道，服务账号在空间里写一条 `m.space.child`，state_key 是频道的房间 ID。`order` 是频道列表里的次序，写成 16 位，前面补零。频道去掉以后，这一条改成 `{}`。

<!-- example: m.space.child -->
```json
{
  "via": ["hs1.usir.test"],
  "order": "0000000000000000",
  "suggested": true
}
```

这一条是给别的 Matrix 客户端看的。认频道不凭它，照第 3.4 节做。

### 3.3 频道

| `kind` | 是什么 | 谁能发言 | 消息留多久 | 一个社群里有几个 |
| --- | --- | --- | --- | --- |
| `chat` | 聊天 | 每个成员 | `retention_days` 天 | 几个都行，也可以没有 |
| `announcement` | 群公告 | 群主和管理员 | 一直留着 | 正好一个 |
| `files` | 群文件 | 每个成员，或者只有群主和管理员，看 `file_uploaders` | 一直留着 | 正好一个 |

频道的状态全部由服务账号写：

| 事件 | 内容 |
| --- | --- |
| `m.room.create` | `org.usir.origin` 写着它属于哪个空间、键、类别，和建的时候加不加密（第 3.4 节） |
| `m.room.power_levels` | 见第 4.5 节 |
| `m.room.join_rules` | 在空间里的人都能加入，见下 |
| `m.room.history_visibility` | `shared`；`history_visible` 是 `false` 时，聊天频道用 `joined` |
| `m.room.guest_access` | `forbidden` |
| `m.room.name` | 频道的名称 |
| `m.room.encryption` | `{"algorithm": "m.megolm.v1.aes-sha2"}`，只有加密的社群写 |
| `m.room.retention` | `max_lifetime` 是 `retention_days` 换算成的毫秒数，只有聊天频道写 |
| `org.usir.channel` | `space_id`、`key` 和 `kind`，给服务器认频道用（第 3.5 节） |
| `m.space.parent` | state_key 是空间的房间 ID，内容是 `via` 和 `"canonical": true` |

加入规则：

<!-- example: m.room.join_rules -->
```json
{
  "join_rule": "restricted",
  "allow": [
    {
      "type": "m.room_membership",
      "room_id": "!WseWns9kMFq1CoeDP0BylFn_9eF0BArZor7qWoFGUuM"
    }
  ]
}
```

### 3.4 哪些房间是这个社群的频道

频道的房间 ID 写在空间的 `org.usir.community.status` 里（第 4.4 节）。那是服务器写的，把别的房间列进去，App 就会在那里照这个社群的规则交出密钥。所以 App 要自己核对每个频道的建房事件：房间版本 12 的房间 ID 就是建房事件的哈希，事件里写了什么，以后谁也改不了。

空间的建房事件，客户端看得到的部分：

<!-- example: create space -->
```json
{
  "type": "m.room.create",
  "state_key": "",
  "sender": "@usir-service:hs1.usir.test",
  "origin_server_ts": 1765900000000,
  "content": {
    "room_version": "12",
    "type": "m.space",
    "org.usir.origin": {"v": 1, "encrypted": true}
  }
}
```

由它算出房间 ID：

1. 取事件的 `content`、`sender` 和 `origin_server_ts`。`content` 原样留下，不认识的字段也在内。
2. 加上每个房间都一样的几项：`type` 是 `m.room.create`，`state_key` 是空字符串，`auth_events` 和 `prev_events` 是空数组，`depth` 是 1。没有别的键，`room_id`、`event_id`、`unsigned` 和 `signatures` 都不要。
3. 写成规范 JSON（[signing.md](../../contracts/formats/signing.md) 的“规范 JSON”一节），取 SHA-256，写成不带填充的标准 base64，放进 `hashes` 的 `sha256`。
4. 连同 `hashes` 再写一次规范 JSON，取 SHA-256，写成不带填充的 base64url，前面加上 `!`。

上面的例子，第 3 步的规范 JSON 是：

```text
{"auth_events":[],"content":{"org.usir.origin":{"encrypted":true,"v":1},"room_version":"12","type":"m.space"},"depth":1,"origin_server_ts":1765900000000,"prev_events":[],"sender":"@usir-service:hs1.usir.test","state_key":"","type":"m.room.create"}
```

它的哈希是 `SS42KcEsY7wfQLgQHth+zILko42ym/V64M7FjSehlPI`。第 4 步得到 `!WseWns9kMFq1CoeDP0BylFn_9eF0BArZor7qWoFGUuM`。

这个社群的一个聊天频道：

<!-- example: create channel -->
```json
{
  "type": "m.room.create",
  "state_key": "",
  "sender": "@usir-service:hs1.usir.test",
  "origin_server_ts": 1765900001500,
  "content": {
    "room_version": "12",
    "org.usir.origin": {
      "v": 1,
      "space_id": "!WseWns9kMFq1CoeDP0BylFn_9eF0BArZor7qWoFGUuM",
      "key": "general",
      "kind": "chat",
      "encrypted": true
    }
  }
}
```

算出来是 `!nc2rG0NAMdeE36Z5Yuco0652KPX44ipKF0KPr-u2FnE`。

一个房间要符合下面每一条，才是这个社群的频道：

1. `status` 的 `channels` 列着它。
2. 它的建房事件里 `room_version` 是 `"12"`，算出来的就是它的房间 ID。
3. 空间的建房事件同样算得出 `space_id`，两个事件的 `sender` 相同。
4. 它的 `org.usir.origin` 里，`space_id` 是这个空间，`key` 和 `status` 里列它的键一样，`kind` 和频道列表里写的一样。

不符合的不当频道。只因为这个社群列着它才加入的，就退出；原来就在里面的，或者它是别的社群的频道，就不要动，不然一个社群列上别人的频道，就能让人退出那个频道。跟着邀请来的几条状态没有 `origin_server_ts`，算不出来，所以要加入以后才核对得了。

这样核对，说明的是这个房间 ID 就是这份建房事件，不说明 `sender` 签过它，因为客户端看不到签名。所以空间的房间 ID 本身要从服务器以外的地方来：链接、二维码，或者手机自己记着的。

`encrypted` 写的是建房的时候社群加不加密。加过密的社群变不回不加密的（第 4.2 节），所以只要空间、任何一个频道或者现在的设置里有一处说加密，整个社群就从此按加密的算，不管服务器后来怎么说。`false` 什么也说明不了：不加密的社群以后可以改成加密的。

### 3.5 服务器怎样认出别的服务器上的社群

成员的服务器从房间的状态里认：

- 空间：`m.room.create` 的 `type` 是 `m.space`，而且有 `org.usir.community`。
- 频道：有 `org.usir.channel`，而且是建房的账号写的。

由此定下一个房间的消息留多久、文件算在哪个社群里（第 8、9 节）。U社 的服务器还不让自己的用户进社群和私聊以外的房间：

- 别的服务器发来的邀请，附带的几条状态（`invite_room_state`）里要有 `m.room.create`，还要有 `org.usir.community`，或者建房的账号写的 `org.usir.channel`。都没有的，又不是私聊，就拒绝，错误码是 `USIR_ROOM_NOT_ALLOWED`。Synapse 默认不附带这两种事件，要写进配置的 `room_prejoin_state`。
- 没有邀请、自己加入的房间，加入以后再看，都不是就让用户退出。

## 4. 设置

### 4.1 事件

都写在空间里。除了禁言，state_key 都是空字符串：

| 事件 | 谁写 | 内容 |
| --- | --- | --- |
| `org.usir.community` | 群主 | `owner` 群主；`join_mode` 加入方式（第 5.1 节）；`retention_days` 聊天频道的消息留几天；`history_visible` 新成员看不看得到加入之前的聊天，群公告和群文件一直看得到；`file_uploaders` 谁能传群文件，`members` 是每个成员，`admins` 是群主和管理员 |
| `org.usir.community.roles` | 群主 | `admins` 管理员的用户 ID，不重复，里面没有群主 |
| `org.usir.community.channels` | 群主 | `channels` 频道列表，每一项有 `key`、`name`（1 到 64 个字符）、`kind` 和 `order` |
| `org.usir.community.join_question` | 群主 | `question` 入群问题，1 到 500 个字符。`{}` 是没有问题 |
| `org.usir.community.listing` | 群主 | 上架的资料，见 [wp10-servers.md](wp10-servers.md) 第 4.3 节 |
| `org.usir.community.dissolved` | 群主 | `dissolved_ts`。写了就解散，收不回来（第 7.1 节） |
| `org.usir.community.mute` | 群主、管理员 | state_key 是被禁言的人的用户 ID，去掉开头的 `@`，因为 Matrix 不让人写别人的 `@` 开头的 state_key。`until_ts` 是到什么时候为止，`{}` 是解除 |
| `org.usir.community.mute_all` | 群主、管理员 | `enabled` 是不是全员禁言 |
| `org.usir.community.frozen` | 服务账号 | 社群正在被运营者关闭（第 7.3 节） |
| `org.usir.community.status` | 服务账号 | 对账的结果（第 4.4 节） |

社群的名称、简介和头像用 Matrix 的标准事件，群主写。

<!-- example: org.usir.community -->
```json
{
  "v": 1,
  "owner": "@u7x3kq2mzab4c5d6e:hs1.usir.test",
  "join_mode": "approval",
  "retention_days": 90,
  "history_visible": true,
  "file_uploaders": "members"
}
```

<!-- example: org.usir.community.channels -->
```json
{
  "v": 1,
  "channels": [
    {"key": "general", "name": "综合聊天", "kind": "chat", "order": 0},
    {"key": "announcements", "name": "群公告", "kind": "announcement", "order": 1},
    {"key": "files", "name": "群文件", "kind": "files", "order": 2}
  ]
}
```

`key` 是频道的身份：1 到 32 个字符，小写字母、数字、`_` 和 `-`，用字母或数字开头。改名、换次序时它不变；换了 `key`，就是去掉一个频道，再建一个新的。

改一个设置，就把整个事件的内容重写一遍，不认识的字段照原样写回去。

### 4.2 收什么，不收什么

每个设置事件从上往下检查，第一条不符的就是没有收下的原因 `reason`：

| 检查 | `reason` |
| --- | --- |
| state_key 对，内容合 `contracts/events/community/` 里的格式 | `invalid_format` |
| 社群没有解散 | `unsupported_change` |
| 写的人够格：照第 4.1 节“谁写”那一列 | `insufficient_power` |
| 社群没有在关闭。群主的解散不受影响 | `unsupported_change` |
| 这种事件自己的规则，见下表 | 见下表 |

服务账号写的只查第一条。各种事件自己的规则：

| 事件 | 规则 | `reason` |
| --- | --- | --- |
| `org.usir.community` | 换群主时，新群主是社群的服务器上的账号，已经加入空间，不是服务账号 | `unsupported_change` |
| | 用过 `approval` 或 `invite` 的社群不改回 `open` | `unsupported_change` |
| | 上架着的社群不改成 `invite`，要先下架 | `unsupported_change` |
| | `retention_days` 在社群的服务器允许的范围里，默认是 7 到 365 | `limit_exceeded` |
| `org.usir.community.roles` | 里面没有群主，也没有服务账号；新加的人已经加入空间 | `unsupported_change` |
| | 名单在频道的权限事件里放得下（第 12 节） | `limit_exceeded` |
| `org.usir.community.channels` | `key` 不重复 | `invalid_format` |
| | 不超过频道数的上限，默认 30 个 | `limit_exceeded` |
| | 已有的频道不换 `kind`；群公告和群文件各有一个，去不掉，也不能再加 | `unsupported_change` |
| `org.usir.community.listing` | 仅限邀请的社群不上架 | `unsupported_change` |
| `org.usir.community.mute` | 只禁言普通成员，不能是群主、管理员和服务账号 | `invalid_mute_target` |
| | 同时被禁言的人不超过上限，默认 200 个。已经被禁言的可以延长 | `limit_exceeded` |

收下以后，有三种情形社群的服务器还接着改别的事件，免得旧的内容以后又生效：

- 被禁言的人成了管理员或者群主，他的禁言改成 `{}`。
- 管理员成了群主，从管理员名单里去掉。他以后把社群转让出去，就是普通成员。
- 改成 `invite` 和上架是同一刻写的，谁也没有看到对方，上架改成 `"listed": false`。

成员离开社群，管理员名单和禁言里他的那一条都不动：他再进来，仍然是管理员，或者仍然被禁言到原来的时间。所以要移出、拉黑一位管理员，先把他从名单里去掉，U社 的 App 这样做。

### 4.3 查两遍

同一套规则查两遍：

1. **写的人自己的服务器**先查，不合规则的写不进房间，App 马上得到错误码。写进别的服务器上的社群也查，只是不查数量的上限，那是社群的服务器定的。
2. **社群的服务器**再查写进空间的设置事件。别的服务器的用户写的从头查；它自己的用户写的，第一遍就是它查的，只把 `org.usir.community` 再查一遍。它查的是空间的当前状态，所以一个事件还没有查到，就被同一种、`state_key` 也一样的另一个换掉时，只查后面那个。没有收下的不起作用：服务账号把原来生效的内容重新写一遍盖掉它，并在 `status` 里写明原因。原来没有内容的，禁言和入群问题写 `{}`，全员禁言写 `"enabled": false`，上架写 `"listed": false`。

第二遍保证结果，第一遍只是让用户早点知道，所以成员的服务器可以不做第一遍。

社群的服务器按事件在房间里的先后来查：先比 `depth`，再比 `origin_server_ts`，再比事件 ID。每一个都对着在它前面收下的来查，所以两位管理员同时改，结果看先后，每台服务器算出来都一样。只有它自己的用户写的禁言放到最后，那时谁是管理员已经定下来了。

第一遍的错误码，状态码都是 403：

| `reason` | `errcode` |
| --- | --- |
| `invalid_format`、`insufficient_power` | `USIR_COMMUNITY_INVALID_STATE`，`event_type` 是哪种事件 |
| `invalid_mute_target` | `USIR_COMMUNITY_INVALID_MUTE_TARGET` |
| `limit_exceeded` | `USIR_COMMUNITY_LIMIT_EXCEEDED`，`limit` 是哪一项上限，`max` 是多少 |
| `unsupported_change` | `USIR_COMMUNITY_UNSUPPORTED_CHANGE` |

### 4.4 结果：`status`

`org.usir.community.status` 只由服务账号写，内容变了才重写：

<!-- example: org.usir.community.status -->
```json
{
  "v": 1,
  "processed_event_id": "$Ab3dEf6hIj9lMn2pQr5tUv8xYz1BcD4fGh7jKl0nOp3",
  "channels": {
    "announcements": "!sEkPirZcyTbFRZZmlKpd6DrpOdmPjQerdwO8cya3rmA",
    "files": "!pUldo_qTVsAWUrjOM3u3SezgMOahTdmYo5A20iu3Qeg",
    "general": "!nc2rG0NAMdeE36Z5Yuco0652KPX44ipKF0KPr-u2FnE"
  },
  "rejected": [
    {
      "event_id": "$Ab3dEf6hIj9lMn2pQr5tUv8xYz1BcD4fGh7jKl0nOp3",
      "type": "org.usir.community.mute",
      "state_key": "u2abcdefghijklmno:hs2.usir.test",
      "reason": "invalid_mute_target"
    }
  ],
  "pending_invites": [
    {
      "user_id": "@uq4wz7r2t5y3u6i2o:hs1.usir.test",
      "since_ts": 1797465600000,
      "channels": ["general", "announcements", "files"]
    }
  ],
  "pending_total": 1
}
```

| 字段 | 内容 |
| --- | --- |
| `processed_event_id` | 查过的最新一个设置事件 |
| `channels` | 频道的键和房间 ID。去掉的频道马上不在里面 |
| `rejected` | 没有收下的设置事件，新的在前，最多 20 个。`state_key` 不是空的才写 |
| `pending_invites` | 加密的社群里，进了空间、还没有收到全部频道邀请的成员（第 5.4 节），等得久的在前，最多 100 个 |
| `pending_total` | 一共有多少人在等。没有人等时，这两个字段都没有 |

一个设置事件写下去以后，等 `processed_event_id` 变成它，或者变成排在它后面的一个；谁先谁后，照同步带来的次序。到那时为止，同一种、同一个 `state_key` 的事件里，最后一个说了算，服务账号写回去的不算：

- 它不在 `rejected` 里，就是生效了。
- 它在 `rejected` 里，就是没有生效，现在的还是更早收下的那个。

平常要一两秒，频道和成员都到上限的社群不到 10 秒。

### 4.5 权限等级

| 等级 | 是谁 | 在空间里 | 在频道里 |
| --- | --- | --- | --- |
| 没有上限 | 服务账号 | 一切 | 一切 |
| 90 | 群主 | 写群主的设置事件，改名称、简介和头像；管理员能做的都能做 | 和管理员一样 |
| 50 | 管理员 | 邀请；移出和拉黑等级比自己低的人；写 `mute` 和 `mute_all` | 在每个频道发言，邀请，删别人的消息，置顶，提到全体成员 |
| 0 | 成员 | 退出 | 在 `events_default` 是 0 的频道里发言，删自己的消息 |
| -1 | 被禁言的人 | 退出 | 只能看，自己的消息也删不了 |

管理员不能移出管理员和群主，因为 Matrix 要求等级比对方高。禁言只写在频道里，空间里没有 -1。

第 4.1 节的社群，空间的权限事件是这样的。它有一位管理员，还有一个人被禁言：

<!-- example: power levels space -->
```json
{
  "users": {
    "@u7x3kq2mzab4c5d6e:hs1.usir.test": 90,
    "@u2abcdefghijklmno:hs2.usir.test": 50
  },
  "users_default": 0,
  "events": {
    "m.room.power_levels": 100,
    "m.room.join_rules": 100,
    "m.room.history_visibility": 100,
    "m.room.encryption": 100,
    "m.room.guest_access": 100,
    "m.room.server_acl": 100,
    "m.room.canonical_alias": 100,
    "m.room.tombstone": 150,
    "m.room.pinned_events": 100,
    "m.space.child": 100,
    "org.usir.community.status": 100,
    "m.room.name": 90,
    "m.room.avatar": 90,
    "m.room.topic": 90,
    "org.usir.community": 90,
    "org.usir.community.channels": 90,
    "org.usir.community.dissolved": 90,
    "org.usir.community.join_question": 90,
    "org.usir.community.listing": 90,
    "org.usir.community.roles": 90,
    "org.usir.community.mute": 50,
    "org.usir.community.mute_all": 50
  },
  "events_default": 100,
  "state_default": 100,
  "invite": 50,
  "kick": 50,
  "ban": 50,
  "redact": 100,
  "notifications": {"room": 100}
}
```

它的聊天频道：

<!-- example: power levels chat -->
```json
{
  "users": {
    "@u7x3kq2mzab4c5d6e:hs1.usir.test": 90,
    "@u2abcdefghijklmno:hs2.usir.test": 50,
    "@uq4wz7r2t5y3u6i2o:hs1.usir.test": -1
  },
  "users_default": 0,
  "events": {
    "m.room.power_levels": 100,
    "m.room.join_rules": 100,
    "m.room.history_visibility": 100,
    "m.room.encryption": 100,
    "m.room.guest_access": 100,
    "m.room.server_acl": 100,
    "m.room.canonical_alias": 100,
    "m.room.tombstone": 150,
    "m.room.name": 100,
    "m.room.avatar": 100,
    "m.room.topic": 100,
    "m.room.pinned_events": 50,
    "m.space.parent": 100,
    "org.usir.channel": 100,
    "m.room.retention": 100
  },
  "events_default": 0,
  "state_default": 100,
  "invite": 50,
  "kick": 100,
  "ban": 100,
  "redact": 50,
  "notifications": {"room": 50}
}
```

各种频道和情形只差几个数：

| 频道或情形 | 哪里不一样 |
| --- | --- |
| 群公告 | `events_default` 是 50 |
| 群文件 | `file_uploaders` 是 `admins` 时，`events_default` 是 50 |
| 全员禁言 | 每个频道的 `events_default` 都是 50 |
| 社群正在关闭（第 7.3 节） | `users` 不变；`events_default`、`state_default`、`invite`、`kick`、`ban`、`redact` 和 `notifications` 里的 `room` 都是 100；`events` 里只有 `m.room.tombstone` 150，空间里还有 `org.usir.community.dissolved` 90，频道里还有 `m.room.redaction` 0 |
| 频道结束了（第 7.1、7.2 节） | `users` 和 `events` 是空的，`events_default`、`state_default`、`invite`、`kick`、`ban` 和 `redact` 都是 100 |

服务账号改权限时，内容里另有 `org.usir.cause`（第 10.2 节），上面的例子没有写。

## 5. 成员

谁在空间里，谁就是成员。频道的成员跟着空间走。

### 5.1 三种加入方式

| `join_mode` | 空间的 `join_rule` | 频道 | 怎样进来 |
| --- | --- | --- | --- |
| `open` 自由加入 | `public` | 不加密 | 自己加入 |
| `approval` 申请后审核 | `knock` | 端到端加密 | 申请，由群主或管理员批准 |
| `invite` 仅限邀请 | `invite` | 端到端加密 | 等邀请 |

不管哪一种，群主和管理员都能邀请别人进空间。被拉黑的人加入不了，也申请不了。

从 `open` 改成后两种时，已有的频道从那时起加密，以前的消息还是原来的样子。Matrix 的房间加了密就去不掉，所以不能再改回来。后两种之间可以来回改；改成 `invite` 时，等着的申请留在原处，U社 的 App 等改回 `approval` 才接着给人审。

加入和申请都要用 `via` 写明经过哪台服务器，写社群的服务器。

### 5.2 加入之前的预览

不是成员的人读不到空间的状态。拿着链接的人，由他的服务器向社群的服务器要一份资料：

`GET /_usir/public/v1/join_info/{space_id}`

<!-- example: public-community.yaml getJoinInfo 200 -->
```json
{
  "v": 1,
  "name": "周末桌游",
  "avatar": "mxc://hs1.usir.test/VvUpqgnsFWkYJOLGRnEyLrZM",
  "member_count": 42,
  "max_members": 5000,
  "join_mode": "approval",
  "join_question": "你是怎么知道这个社群的？"
}
```

- 不用登录，也不核对是谁问的，因为答案对谁都一样。空间的房间 ID 猜不出来，只有拿到链接的人问得到。
- 资料是生效的那一份，不是空间里还没有查过的写入。`member_count` 不算服务账号，最多晚一分钟。
- `join_question` 只在 `approval` 而且设了问题时才有。仅限邀请的社群也答，没有问题。
- 社群正在关闭时多一个 `dissolves_ts`，是什么时候解散。在那以前加入不了，也申请不了，只有手里已经有邀请的人还进得来。
- 没有这个社群时答 404 `USIR_COMMUNITY_NOT_FOUND`。解散了的一直答 410 `USIR_COMMUNITY_DISSOLVED`，别的服务器凭它删除自己的那一份（第 8 节），所以别的情形都不要答 410。

问的一方最多等 10 秒，最多读 256 KiB，超过长度的名称和问题截短。App 不直接问别的服务器，它问自己的：`GET /_usir/client/v1/communities/preview?server_name=…&space_id=…`，得到同样的内容。对方没有装 U社 的模块、自己的运营者又允许和它互通时，改用 Matrix 标准的房间摘要，而且只认空间。

### 5.3 申请

申请就是对空间敲门（knock），入群问题的回答写在 `reason` 里，U社 的 App 最多让人写 500 个字符：

`POST /_matrix/client/v3/knock/{space_id}?via=hs1.usir.test`

<!-- example: knock -->
```json
{"reason": "朋友带我来玩过一次。"}
```

| 现在 | 发生什么 | 谁做 | 以后 |
| --- | --- | --- | --- |
| 不是成员 | 敲门 | 申请人 | 在等 |
| 在等 | 再敲一次门 | 申请人 | 在等，新的回答换掉旧的 |
| 在等 | 邀请他进空间 | 群主、管理员 | 批准了，加入以后就是成员 |
| 在等 | 移出，可以写理由 | 群主、管理员 | 被拒绝，可以再申请 |
| 在等 | 拉黑，可以写理由 | 群主、管理员 | 被拉黑，解除以前不能再申请 |
| 在等 | 离开空间 | 申请人 | 撤回了，可以再申请 |
| 在等 | 社群解散 | 群主、运营者 | 结束 |

申请没有期限，没有人处理就一直等着。

**回答不加密，看得到的也不只是审核的人。** 敲门和别的成员变动一样，发给空间里的每个人和他们的服务器。U社 的 App 只给群主和管理员看，别的客户端不一定，所以要在申请之前告诉申请人。申请有了结果以后没有人再需要它，社群的服务器就把它抹掉：

- 上表里的每一种结果，还有换了一个回答，服务账号都马上删除（redact）原来那个敲门事件。它只剩 `"membership": "knock"`：看得到有过这次申请，看不到回答，也没有申请人当时的名字和头像。解散时先抹掉，再把人移出空间，不然别的服务器听不到。
- 空间里每台服务器给人看一个成员事件时，会附上它前面那一个的内容（`prev_content`）。所以听到删除以后，排在敲门后面的那个事件也要重新读一遍，不能再给出记在内存里的旧内容。
- 申请人的服务器在空间里没有人时，听不到这个删除。它自己的用户的申请有了结果，它就抹掉自己存着的那一份。

**结果怎样告诉申请人。** 批准就是一个邀请，Matrix 会送到。拒绝和拉黑不会：申请人的服务器在空间里没有人，Matrix 不把这个变动发给它。所以服务账号给申请人的每台设备发一条设备间消息（to-device）`org.usir.community.application_closed`，申请人在哪台服务器上都发：

<!-- example: org.usir.community.application_closed -->
```json
{
  "v": 1,
  "community": {
    "server_name": "hs1.usir.test",
    "space_id": "!WseWns9kMFq1CoeDP0BylFn_9eF0BArZor7qWoFGUuM"
  },
  "outcome": "refused",
  "event_id": "$abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG",
  "ts": 1797465600000,
  "reason": "名额已满"
}
```

`outcome` 是 `refused`、`banned` 或者 `dissolved`。`event_id` 和 `ts` 是结束申请的那个事件的，`reason` 是拒绝或拉黑时写的理由，最多 500 个字符，没有写就没有这一项。

**申请也可能不算数。** 有人申请的同一刻被拉黑，或者社群同一刻不再接受申请、解散了，服务器收下申请、答了成功，合并房间状态以后却没有它：审核的人看不到，也没有哪个事件会结束它。所以社群的服务器在收到申请 5 秒以后再看一眼，它不算数就发同一条消息。被拉黑的，写拉黑的那个事件；不然 `outcome` 是 `refused` 或者 `dissolved`，`event_id` 和 `ts` 是申请自己的。

申请的同一刻被邀请，邀请算数。可是申请人的服务器在空间里没有人时，只看两个里最后存下的是哪一个，可能一直显示在等。所以社群的服务器这时请服务账号再邀请他一次，`org.usir.cause` 写的是原来那个邀请。他的服务器已经来要加入的模板了，就不用。

这条消息不加密，服务账号的设备没有密钥。App 只在符合这几条时相信它：自己正在申请这个社群；发送的是建空间的账号，就是敲门时附带的状态里 `m.room.create` 的 `sender`，而且它在 `community.server_name` 上；`ts` 不比这次申请早，两台服务器的时钟会差一点，U社 的 App 容许差 2 分钟；同一个 `event_id` 只算一次。它只发一次，不保证送到，所以 App 要一直显示什么时候申请的，让人可以撤回或者再申请。

知道被拒绝以后，App 替用户在自己的服务器上离开这个空间。不然那台服务器一直以为申请还在等，以后登录的手机也这样显示，回答也还留在它那里。那台服务器在空间里有人时，自己已经听到了结果，这时离开会答 403，不用再做什么。

**撤回**也要让社群的服务器知道。申请人的服务器在空间里没有人时，离开不会自己传过去，所以它按谢绝一个邀请的办法，向社群的服务器要一个离开事件的模板（`make_leave`），签好交回去（`send_leave`），最多等 10 秒。没有交成，就先在自己这里记下离开，App 照样算退出了；等社群的服务器回来再补交，30 天以内都来得及。补交以前，那边还看得到这个申请。谢绝邀请也一样。

撤回申请、谢绝邀请的同一刻又被邀请，两边最后说的一样。邀请还在路上时，社群的服务器等它存下再给离开的模板，这次离开就排在邀请后面，算数。模板给出以后才发的邀请可能还是算数，这时和上面一样，服务账号再邀请他一次，他看得到，可以再谢绝。

### 5.4 进频道

成员进了空间，频道还要一个个进。频道的加入规则让空间里的人都能自己加入，下面是谁替他做、谁邀请他：

| 谁 | 不加密的社群 | 加密的社群 |
| --- | --- | --- |
| 社群的服务器上的新成员 | 社群的服务器替他加入每个频道 | 群主或管理员的 App 邀请他进每个频道 |
| 别的服务器上的新成员 | 服务账号邀请他进每个频道，他的 App 接受 | 同上 |
| 新建一个频道时，已经在空间里的成员 | 社群的服务器替自己的用户加入，服务账号邀请别人 | 一样：新频道里没有以前的消息，用不着交密钥。群主和管理员最后进 |

- 加密的社群里要由人的 App 来邀请，是因为邀请要带上以前的消息的密钥，服务器没有这些密钥。谁还没有收到全部邀请，写在 `status` 的 `pending_invites` 里。批准的人的 App 接着就发；它断了线，别的管理员照这个名单补发，要自己点了才发，App 不能自动发：名单是服务器写的，运营者放进来的账号也会在上面，自动补发就把以前的消息交给了它。
- 加密的社群里新建一个频道，在那里先说的话，后进来的人读不出来，因为密钥只给得了已经在里面的人。所以本服务器上的普通成员先一起进，再邀请别的服务器上的人，群主和管理员最后进。300 人的社群约 5 秒，5000 人约一分钟。别的服务器迟迟不答时不一直等它：最多 30 秒，每个等着的人再加四分之一秒。
- 被邀请进空间、还没有接受的人，可以先收到频道的邀请。不是成员、也没有被邀请进空间的人，收到了频道的邀请也会被收回。
- 成员进了空间以后自己退出一个频道，就一直在外面，不会被拉回来，可以自己再加入。
- 频道的邀请可能要等几秒，对方的服务器没有回答时更久。等不及的 App 可以自己加入，带上 `via`；加密的社群里，这样进来的人看不到以前的消息，因为没有人把密钥交给他。
- 社群的服务器替人加入，或者放别的服务器上的人加入频道时，加入事件由服务账号担保（`join_authorised_via_users_server` 写它），不写某一位管理员：管理员以后可能卸任，由他担保的加入也会跟着出问题。

### 5.5 退出、移出和拉黑

- **退出空间就是退出社群。** 社群的服务器随后把他移出每个频道。
- **移出、拉黑、解除拉黑**都在空间里做，每个频道跟着改。
- 移出发到他的服务器有时会失败，比如那台服务器停了很久。所以他自己的服务器也看着：自己的用户离开别的服务器上的社群满 60 秒，还在哪个频道里，就让他退出那个频道。
- 对方还没有接受邀请就要拉黑他，先移出再拉黑：他的服务器在空间里没有人时，听得到邀请被收回，听不到拉黑。
- 群主不能退出，也不能拉黑自己，要先转让或者解散，不然答 `USIR_COMMUNITY_UNSUPPORTED_CHANGE`。
- 移出和拉黑的理由也写在成员事件里，不加密，空间里的人都读得到，而且一直留着。

### 5.6 上限，和撤销的加入

加入有两项上限：一个社群的成员数，由社群的服务器定；一个账号加入了几个社群，由账号的服务器定。

能事先知道的，在加入、邀请的时候就拒绝，答 403 `USIR_COMMUNITY_LIMIT_EXCEEDED`，`limit` 是 `members` 或者 `joined_communities`。有的加入事先问不到，发生以后马上撤销：

- 别的服务器上的人加入了已经满员的社群，服务账号把他移出空间。
- 账号的服务器还没有人在那个社群里，加入是由社群的服务器办的，账号的服务器事后才知道超过了自己的上限，就以他的名义退出。

运营者屏蔽了一台服务器或者一个社群时也这样，由屏蔽的一方撤销，已经在里面很久的人也一样（[ADR 0004](../adr/0004-server-blocking.md)）。撤销的那个离开事件写着为什么：

<!-- example: m.room.member with org.usir.cause -->
```json
{
  "membership": "leave",
  "org.usir.cause": {
    "v": 1,
    "event_id": "$Bb3dEf6hIj9lMn2pQr5tUv8xYz1BcD4fGh7jKl0nOp3",
    "error": {
      "errcode": "USIR_COMMUNITY_LIMIT_EXCEEDED",
      "limit": "members",
      "max": 5000
    }
  }
}
```

App 看到自己的离开事件有 `error`，就按它说明原因，不说是被移出的。现在用到的 `errcode` 是 `USIR_COMMUNITY_LIMIT_EXCEEDED`、`USIR_GOVERNANCE_SERVER_BLOCKED` 和 `USIR_GOVERNANCE_COMMUNITY_BLOCKED`，别的只说加入被撤销了。

把上限调低，不会移出已经在里面的人，只是不再进新的。

## 6. 每件事怎样做，随后发生什么

客户端照这张表写，社群的服务器照这张表跟上：

| 要做的事 | 谁能做 | 在空间里写什么 | 随后 |
| --- | --- | --- | --- |
| 改名称、简介、头像 | 群主 | `m.room.name`、`m.room.topic`、`m.room.avatar` | 上架着的，目录跟着改 |
| 改加入方式 | 群主 | `org.usir.community` 的 `join_mode` | 改空间的 `join_rule`；改成后两种时每个频道加密 |
| 改消息留多久 | 群主 | 同上，`retention_days` | 改每个聊天频道的 `m.room.retention`，以前的消息也按新的算 |
| 改新成员看不看得到以前的聊天 | 群主 | 同上，`history_visible` | 改每个聊天频道的 `m.room.history_visibility`，只管那以后的消息 |
| 改谁能传群文件 | 群主 | 同上，`file_uploaders` | 改群文件频道的 `events_default` |
| 新建频道 | 群主 | `org.usir.community.channels` 加一项 | 建房间，写 `m.space.child`，成员进来（第 5.4 节） |
| 频道改名、换次序 | 群主 | 改那一项的 `name`、`order` | 改频道的 `m.room.name`、空间的 `m.space.child` |
| 去掉频道 | 群主 | 去掉那一项 | 第 7.2 节 |
| 任命、撤销管理员 | 群主 | `org.usir.community.roles` | 改空间和每个频道的权限等级 |
| 转让 | 群主 | `org.usir.community` 的 `owner` | 两个人的权限等级对调，原来的群主成为普通成员 |
| 禁言、解除 | 群主、管理员 | `org.usir.community.mute` | 改每个频道的权限等级；到时间由服务账号改回来，空间里的事件不动 |
| 全员禁言 | 群主、管理员 | `org.usir.community.mute_all` | 改每个频道的 `events_default` |
| 设入群问题 | 群主 | `org.usir.community.join_question` | 出现在预览里 |
| 上架、下架 | 群主 | `org.usir.community.listing` | 告诉目录（[wp10-servers.md](wp10-servers.md) 第 4 节） |
| 批准、拒绝、邀请、移出、拉黑 | 群主、管理员 | 成员变动 | 第 5 节 |
| 解散 | 群主 | `org.usir.community.dissolved` | 第 7.1 节 |

不经过空间、直接在频道里做的只有这几件：发消息和文件，删消息（自己的；群主和管理员也能删别人的），置顶（`m.room.pinned_events`，群主和管理员），在加密的社群里发频道的邀请（第 5.4 节），以及成员改自己在这个社群里用的名字和头像：写进自己的 `m.room.member`，空间和每个频道里各写一次。

**建立社群**不是写事件，因为房间只能由服务账号建。App 向自己的服务器请求 `POST /_usir/client/v1/communities`：

<!-- example: client-community.yaml createCommunity request -->
```json
{
  "v": 1,
  "name": "周末桌游",
  "description": "每个周六下午在城西，新手也欢迎。",
  "join_mode": "approval",
  "retention_days": 90,
  "request_id": "Zb3xQ0mWc5sT8rVn"
}
```

<!-- example: client-community.yaml createCommunity 200 -->
```json
{
  "v": 1,
  "space_id": "!WseWns9kMFq1CoeDP0BylFn_9eF0BArZor7qWoFGUuM",
  "server_name": "hs1.usir.test"
}
```

- 请求的人就是群主。社群一开始有第 4.1 节例子里的三个频道，全体成员都能传群文件，新成员看得到以前的聊天。
- `request_id` 由 App 随机生成，重发时不变。没有收到回答就用同一个编号再发一次：已经建成的，得到同一个社群。服务器至少记 24 小时。
- 一个账号同时只建一个，正在建的时候答 429。超过上限答 403 `USIR_COMMUNITY_LIMIT_EXCEEDED`，`limit` 是 `owned_communities`、`joined_communities` 或者 `retention_days`。

## 7. 结束

### 7.1 解散

群主写 `org.usir.community.dissolved`，或者运营者关闭社群到了期限，由服务账号写。然后：

1. 社群的服务器通知目录下架。预览从此答 410。
2. 每个频道的权限全部收回（第 4.5 节“频道结束了”），谁也不能再发言。
3. 抹掉还在等的申请的回答，空间改成仅限邀请，把每个人移出**空间**。还在等的申请人另外收到 `application_closed`，`outcome` 是 `dissolved`。
4. 至少 10 分钟以后删除频道，连同消息、文件和还在里面的人。每台服务器各删自己的那一份。
5. 空间留 7 天再删，让这段时间没有联网的手机下次同步时，看得到解散的标记和自己被移出。

不把人移出频道，是因为人多频道多的社群要移几个小时。所以客户端在空间里看到 `org.usir.community.dissolved`，就当这个社群的频道都没有了，不要等频道里的离开事件。7 天里都没有联网的手机看不到标记：社群不在自己加入的房间里，预览又答 410，就是解散了。

### 7.2 去掉一个频道

社群还在，只去掉一个频道时一样：先收回它的权限，`status` 的 `channels` 里也没有它了；至少 10 分钟以后删除。成员收不到离开事件，客户端凭 `status` 知道它没有了。

### 7.3 运营者关闭社群

社群的服务器的运营者可以关闭一个社群。先冻结几天，让关错的来得及撤销：

<!-- example: org.usir.community.frozen -->
```json
{
  "v": 1,
  "frozen": true,
  "dissolves_ts": 1798070400000
}
```

- 冻结的时候，谁也不能发言、传文件、邀请、移出、禁言和改设置，群主和管理员也一样；空间的 `join_rule` 是 `invite`，新的申请也不收。成员都还在，看得到以前的内容，能退出，能删自己的消息；手里已经有邀请的人还能进来。群主还能马上解散。
- 设置都原样留着，等着的申请接着等。
- 到了 `dissolves_ts`，服务账号写 `org.usir.community.dissolved`，往后和第 7.1 节一样，可能晚几分钟。
- 运营者撤销时写 `"frozen": false`，一切和冻结以前一样。
- 为什么关，标记里不写，因为每个成员的手机和服务器都收得到它。群主向社群的服务器问：`GET /_usir/client/v1/communities/{space_id}/closure`（`contracts/http/client-governance.yaml`），答的是违反了哪一条和运营者写给群主的话。别人问一律答 404，和没有人在关闭它时一样。

默认冻结 7 天，运营者可以改，最少 3 天。

## 8. 消息留多久，副本什么时候删

每台服务器管自己存着的那一份：

- **聊天频道**按时间删，自己的用户发的也一样。留的天数取两个数里短的：频道的 `m.room.retention` 里的 `max_lifetime`，只认建房的账号写的；本服务器允许的最长天数，默认 365。频道还没有写时按 90 天。所以同一条消息，在有的服务器上可能删得早一些。
- 从这台服务器收到的时候算。往回翻时从别的服务器补来的，从发出的时候算；已经到期的，内容不存，也不给人看。
- **群公告、群文件和空间**不按时间删。
- 自己的用户都离开了以后，留在这里的那几个频道，超过 3 天的消息都删，群公告和群文件的也一样。

Matrix 里没有“请你也删掉”这样的请求，所以每台服务器都要自己删。

**别的服务器上的社群，它的房间在自己这里也有一份，叫副本。** 下面几种情形要删掉整个副本，频道连同还在里面的人：

| 凭什么知道 | 删什么 |
| --- | --- |
| 空间里有 `org.usir.community.dissolved`，写的人够格 | 每个频道，至少 10 分钟以后；空间，7 天以后 |
| 向社群的服务器要 `join_info`，答 410 `USIR_COMMUNITY_DISSOLVED` | 一样 |
| `status` 是建空间的账号写的，列着别的频道，没有这一个，而且这个频道是同一个账号建的 | 这个频道，10 分钟以后还是这样才删 |

- 标记可能没有收到，比如自己停了很久，或者自己的用户早就离开了。所以每台服务器对自己有副本的每个社群，一天向社群的服务器要一次 `join_info`。
- **别的回答都不删任何东西。** 连不上、出错、说没有这个社群，都不等于解散：别的服务器上的成员可能还在那里互相说话。

## 9. 文件

文件存在发的人自己的服务器上，那台服务器也只数自己的用户发的。加密的文件，服务器看不出是哪个社群的，所以 App 要先声明：

1. `POST /_matrix/media/v1/create`，在自己的服务器上预留一个地址。
2. `POST /_usir/client/v1/media/declare`，说明这个地址要放什么。服务器这时查额度。
3. `PUT /_matrix/media/v3/upload/{serverName}/{mediaId}`，上传。大小和声明的不一样，服务器就不收。
4. 照 Matrix 的写法发出带这个文件的消息。
5. `POST /_usir/client/v1/media/confirm`，说明是哪条消息。24 小时里没有这一步的，文件删掉，额度还回来。

<!-- example: client-community.yaml declareMedia request -->
```json
{
  "v": 1,
  "mxc_uri": "mxc://hs1.usir.test/JbXnTqLrWcVyKdHsPmGzEfAo",
  "kind": "community",
  "community": {
    "server_name": "hs1.usir.test",
    "space_id": "!WseWns9kMFq1CoeDP0BylFn_9eF0BArZor7qWoFGUuM"
  },
  "channel_key": "files",
  "size": 482133,
  "media_type": "application/pdf"
}
```

<!-- example: client-community.yaml declareMedia 200 -->
```json
{"v": 1, "claim_id": "mc_8Jt2vQx0RkPz", "expires_ts": 1797552000000}
```

<!-- example: client-community.yaml confirmMedia request -->
```json
{
  "v": 1,
  "claim_id": "mc_8Jt2vQx0RkPz",
  "room_id": "!pUldo_qTVsAWUrjOM3u3SezgMOahTdmYo5A20iu3Qeg",
  "event_id": "$Db3dEf6hIj9lMn2pQr5tUv8xYz1BcD4fGh7jKl0nOp3"
}
```

| `kind` | 是什么 | 什么时候没有 |
| --- | --- | --- |
| `community`，有 `channel_key` | 发在频道里的图片和文件，发的人要能在那里发言 | 消息被删，或者聊天频道的消息到期 |
| `community`，没有 `channel_key` | 社群的头像，只有群主能传 | 换掉以后由 App 放弃 |
| `member` | 成员只在这个社群里用的头像 | 同上 |

- 删掉一条消息，不管是在哪台服务器上删的，存着它的文件的那台服务器就把文件也删掉。没有对应消息的，比如头像，用 `media/release` 放弃；账号资料里的头像换掉或者去掉以后，没有放弃的也在一天之内删掉。
- 社群解散，每台服务器删掉自己的用户传给它的全部文件。成员退出社群，他传的文件留着。
- 群主和管理员用 `media/list` 看这个社群在自己服务器上有哪些文件，别的服务器上的成员传的在他们各自的服务器上，这里看不到。每个人都能用 `media/usage` 看自己用了多少、一个社群在自己服务器上用了多少。
- 上传被拒绝时 Synapse 一律答 400 `M_UNKNOWN`，说不出原因，所以能查的都在声明的时候查。

服务器没有 U社 的模块时用不着声明，照 Matrix 的写法上传和发消息就行，别人一样看得到。事件里的 `org.usir.file` 字段现在没有人写，也没有人读。

## 10. 信别人的话，信到哪里

### 10.1 每句话凭什么信

| 说的是什么 | 谁说的 | 怎样核对，能信到哪里 |
| --- | --- | --- |
| 某个账号写了一个事件 | 账号的服务器 | 事件由服务器签名，不由人签名。所以让别的服务器上的人当管理员，等于把管理员的权限也交给那台服务器的运营者 |
| 谁是群主、管理员，设置是什么 | 空间的状态 | 够不够格写，每台服务器都照权限等级检查；写得对不对，由社群的服务器检查（第 4.3 节） |
| 哪些房间是频道 | `status` | 客户端自己核对每个频道的建房事件（第 3.4 节） |
| 邀请附带的几条状态 | 发邀请的服务器 | 没有签名。只够判断要不要收下这个邀请，加入以后照房间里的状态再认一次（第 3.5 节） |
| 社群的预览 | 社群的服务器 | 拿来显示，也拿来判断是不是解散了（第 8 节） |
| 申请结束了 | 服务账号 | 照第 5.3 节的几条核对。信错了，不过是提前收起一次申请 |
| 一个人是谁、他的密钥是什么 | 他的服务器 | 不在本文里，见 [wp6-communities.md](wp6-communities.md) 第 2.3 和 4.1 节 |

社群的服务器的运营者能用服务账号做任何事，别的服务器拦不住。加密的社群里，服务账号读不到消息，因为 App 不把密钥给它。但是运营者能放一个新账号进来，这个账号读得到从那以后的消息。它藏不住：每个人的成员名单里都有它，成员变动也写着是谁做的（第 10.2 节）。

有几处一台服务器要认出**别的**服务器的服务账号，凭的是名字 `usir-service`：

- 自己的用户往那边的社群里写设置时，先查一遍（第 4.3 节）；
- 申请的回答被抹掉时，把排在后面的那个事件重新读一遍（第 5.3 节）；
- 自己的用户撤回申请时，知道该告诉哪台服务器（第 5.3 节）；
- 分清社群和私聊：服务账号建的房间不是私聊，那里的举报也按社群的办。

用了别的名字，这几件事做不成，别的都照常。

### 10.2 `org.usir.cause`

服务账号写成员事件和权限等级时，在内容里带上 `org.usir.cause`，说明是空间里哪一个事件引起的：

<!-- example: org.usir.cause -->
```json
{
  "v": 1,
  "event_id": "$Ab3dEf6hIj9lMn2pQr5tUv8xYz1BcD4fGh7jKl0nOp3"
}
```

成员自己的服务器以他的名义写的成员事件也带：替他加入频道，让他退出频道，撤销他的加入（第 5.6 节，这时另有 `error`）。

App 凭它说明一个变动是谁做的：`event_id` 指的是群主或管理员写的事件，就说是他们做的；服务账号做了一个变动，又没有指向群主或管理员写的事件，就说是服务器的运营者做的。运营者冒用群主的名义写空间里的事件时，这里分辨不出来。

## 11. 断线、停机和恢复

每台服务器各自照 Matrix 的规则推算房间现在的状态，断开一阵再连上时，要把两边合起来推算。社群的服务器在这上面多做几件事，别的服务器和客户端不用配合：

- **已经定下的不作废。** 别的服务器落后了一截又接着说话，可能让已经生效的改动不见了。社群的服务器几秒以内补回来，补好以前不往下对账（ADR 0002 第 12 条）。客户端在这几秒里可能看到旧的设置，照空间的当前状态显示就行。
- **漏掉的移出再告诉一次。** 一台服务器停了很久，回来时补发给它的那一条不一定是“移出”。它的用户还在往频道里写，就说明它不知道，社群的服务器把移出再发给它。成员的服务器自己也看着（第 5.5 节）。刚进来就被移出的人，他的服务器还没有拿全这个房间，收不下移出：社群的服务器过 2 秒和 30 秒再各发一次，它的人不在里面了，也还答它 10 分钟，只答他进来以前房间是什么样。
- **同一刻进来的互相认识。** 一个人从一台新的服务器进空间或者频道时，同一刻写下的（另一台服务器上也有人进来了，或者改了设置），他的服务器听不到，要等这个房间里再有一条。频道里就是下一句话，空间里可能要等几天。所以过 2 秒，社群的服务器把房间里最新的一条再发给它一次，30 秒以后再发一次，它收到了就会来要前面的。
- **从备份恢复以后先问别人。** 恢复的服务器不知道备份之后的事。它先向还有人在社群里的服务器要来缺的事件，再开始对账（ADR 0002 第 13 条）。空间里写着名字、备份时不在里面的人，那以后可能进来了，他的服务器也要问：不问的话，这里当他不在，写的都不发给他。问出来他在，再写一条接在两边最后一条后面的事件，他的服务器就会来要前面的。他进来以前这里说过的，可能哪台服务器上都没有了：想知道他进来时房间是什么样子，向他的服务器问他进来的那条事件之前的状态，它答得出，更早的它答不出。恢复以后才从这台服务器进来的人，他的服务器知道的不比这里多，它答了不等于问完了：要等到恢复以前就在里面的服务器答了。频道里有、空间里还没有的人，先问过他的服务器，再决定要不要移出。频道也要问：一时没有问到的先照备份里的样子用，过一阵再问。备份以后才建的频道，这台服务器上连房间都没有了，也不要马上新建一个来代替：空间里一换成别的房间，别的服务器就把原来那个当作去掉的频道删掉（第 7.2 节）。

没有做这几件的服务器，平常一样能用，只是出过这些事以后，会有人一直留在已经被移出的频道里，或者有改动不见了。

成员的服务器从备份恢复以后，不认识备份之后才加入的社群：别人都当它的用户还在里面，他自己写不进去，别人写来的也被丢掉。在社群的服务器那边他仍然是成员，所以再加入一次就回来了，哪种加入方式都放他进来。U社 的服务器等到那边有人写时，向写来的服务器问房间里有没有自己的用户，有就让他重新加入。客户端也可以自己去加入：账号的房间列表里少了这个社群时，先要一次预览（第 5.2 节），确定它没有解散。

社群的服务器连不上时，成员还能在频道里说话，因为每台成员的服务器都有频道的一份。只是频道不再跟着空间变：改了设置、批准了人、移出了人，都要等它回来才在频道里生效。

## 12. 限制

| 限制 | 默认 | 谁定 | 超过时 `limit` 是 |
| --- | --- | --- | --- |
| 一个社群的成员数，不算服务账号 | 5000 | 社群的服务器 | `members` |
| 一个社群的频道数 | 30 | 社群的服务器 | `channels` |
| 一个社群里同时被禁言的人 | 200 | 社群的服务器 | `muted_members` |
| 聊天频道的消息留几天 | 7 到 365，新社群 90 | 社群的服务器；别的服务器可以留得更短 | `retention_days` |
| 一个账号同时在几个社群里 | 200 | 账号的服务器 | `joined_communities` |
| 一个账号是几个社群的群主 | 10 | 账号的服务器 | `owned_communities` |
| 管理员的人数 | 看用户 ID 有多长，见下 | 本文 | `admins` |

前六项运营者可以改，App 从 `GET /_usir/client/v1/server_info` 的 `limits` 和 `retention` 里读自己服务器的。`joined_communities` 和 `owned_communities` 对新注册的密钥身份账号低一些，头几天过了才是表里的数。

管理员没有定人数。每个管理员和被禁言的人都写在每个频道的权限等级里，一个事件又最多 64 KiB，所以群主、管理员和被禁言的人合起来最多占 60 000 字节，每个人占用户 ID 的长度再加 6 个字节。用户 ID 有 30 个字符时放得下 1600 多人，60 个字符时放得下 900 多人。

文件的上限，每台服务器对自己的用户各算各的：

| 限制 | 默认 | 超过时 |
| --- | --- | --- |
| 一个文件 | 100 MB | 413 `USIR_MEDIA_TOO_LARGE` |
| 一个社群在这台服务器上的全部文件 | 2 GB | 403 `USIR_MEDIA_QUOTA_EXCEEDED`，`scope` 是 `community` |
| 一名成员在一个社群里 | 500 MB | 同上，`scope` 是 `member` |
| 一个账号的全部文件 | 5 GB | 同上，`scope` 是 `account` |

这里 1 MB 是 1024 × 1024 字节，1 GB 是 1024 MB。单个文件的上限，App 从 `server_info` 的 `limits.max_file_bytes` 里读自己服务器的，不用传了才知道。

`join_info` 每个来源地址每秒 5 次，最多攒 100 次；App 问自己的服务器要预览，每个账号每秒 1 次，最多攒 30 次。超过的答 429。

## 13. 最少要实现什么

**客户端**，能看、能说话：

1. 从空间的状态读设置和频道，照第 3.4 节核对每个频道，不符合的不当频道。
2. 显示设置时只看空间的当前状态。写了一个设置以后等 `processed_event_id`，再看 `rejected`（第 4.4 节）。
3. 照第 5.1 到 5.4 节加入和申请。申请之前告诉申请人，谁看得到他的回答。
4. 看到 `org.usir.community.dissolved`，或者频道不在 `status` 里了，就当它没有了（第 7 节）。
5. 加密的社群，照 [wp6-communities.md](wp6-communities.md) 第 2 节决定消息的密钥给谁，绝不给服务账号。客户端还要做的别的事，在那一篇的第 11 节。

要能管理社群的客户端，还要会写第 6 节的事件，会在加密的社群里发频道的邀请，连同以前的消息的密钥（[wp6-communities.md](wp6-communities.md) 第 4 节）：自己批准的接着就发，`pending_invites` 里别的人，管理员点了才发（第 5.4 节）。

**成员的服务器**。普通的 Matrix 服务器，不加任何东西，它的用户也能加入社群、在里面说话，只要社群的服务器的运营者允许和它互通（[wp10-servers.md](wp10-servers.md) 第 3 节，默认不允许）。第 5 到 7 节里成员要做的事，每晚都用一台只装了 Synapse 的服务器走一遍（`tests/e2e/wp2/test_plain_server.py`）。做到下面几条，就和 U社 的服务器一样：

1. 不让不合规则的设置写出去（第 4.3 节，可以不做），加入之前查这个账号在几个社群里（第 5.6 节）。
2. 按第 8 节删到期的消息和解散的社群的副本，收到已经到期的消息不存。
3. 照第 9 节管自己的用户的文件。
4. 自己的用户离开社群以后，让他退出每个频道（第 5.5 节）。
5. 撤回申请时告诉社群的服务器，申请结束以后抹掉自己存着的回答（第 5.3 节）。
6. 替 App 要预览（第 5.2 节）。
7. 从备份恢复以后，把备份之后加入的社群找回来（第 11 节）。

**社群的服务器**，要做上面的全部，还要：

1. 有一个服务账号，由它建空间和频道（第 3 节）。建社群的接口（第 6 节）。
2. 对账：查每个设置事件，写 `status`，让每个频道的成员、权限、设置和空间一致（第 4 到 7 节）。要幂等：做到一半停下来，再来一遍能补齐。
3. 回答 `join_info`，解散以后一直答 410。
4. 申请有了结果就抹掉回答，拒绝和拉黑时告诉申请人（第 5.3 节）。
5. 撤销超过上限的加入（第 5.6 节）。
6. 第 11 节开头的三件。可以晚些做，但是社群里有别的服务器的人时，迟早会用到。

## 14. 各方看得到什么

| 谁 | 看得到 | 看不到 |
| --- | --- | --- |
| 成员 | 社群的全部设置；每个成员的用户 ID，是不是管理员，有没有被禁言，什么时候进来的；还在等的申请和它的回答；移出和拉黑的理由；自己进来以后的消息，以前的看 `history_visible` | 加密的社群里，没有人把密钥交给他的旧消息 |
| 成员的服务器的运营者 | 和它的用户一样，包括谁在什么时候发了多大的消息 | 加密的社群里消息和文件的内容 |
| 社群的服务器的运营者 | 同上，还有哪些服务器来要过预览 | 同上，除非放一个账号进来（第 10.1 节） |
| 拿着链接的人和他的服务器 | 预览里的那几项 | 其余的一切，包括成员名单 |
| 不认识这个社群的人 | 上架的社群的名片 | 没有上架的社群存不存在 |

自由加入的社群不加密，它的消息和文件，每台有成员的服务器都看得到。

U社 的模块在日志里不写账号、社群、设置的内容和申请的回答，要指明一个事件时只写事件 ID。Synapse 自己的日志会写请求的地址，里面有房间 ID 和账号，所以 U社 的部署只让它记警告和错误。

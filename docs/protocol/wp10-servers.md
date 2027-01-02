# 服务器之间的协议：互通、上架和举报的转交

- 负责方：WP10
- 状态：已经实现，本文和代码一致。接口约定现在标着 `draft`，冻结之前还可能加字段
- 机器可读的定义：`contracts/http/public-governance.yaml`（每台服务器的公开接口），`contracts/http/directory.yaml` 里 `/v1` 下面的四个（目录的接口）；共用的类型在 `contracts/http/common.yaml`，举报的对象和消息的密钥在 `contracts/http/client-governance.yaml`
- 测试向量：`server/directory/tests/fixtures/create_events.json`（建房事件，和 Synapse 由它算出的空间 ID），`contracts/testvectors/report/megolm-evidence.json`（用一条消息的密钥核对它的各种情形）
- 参考实现：服务器一侧是 Synapse 模块的 `server/synapse-modules/usir_synapse/governance/`（`version.py`、`servers.py`、`handover.py`、`megolm.py`）和 `server/synapse-modules/usir_synapse/directory/`，目录是 `server/directory/`

本文写给第三方实现者：想让自己的 Matrix 服务器和 U社 的服务器互通、把社群上架、收发举报，或者想自己办一个目录的人。照本文实现，就能和 U社 的服务器、目录对接，不需要看我们的代码。

不在本文里的有：社群和频道在 Matrix 里怎样表示（`contracts/events/community/`），加入社群之前的预览（`contracts/http/public-community.yaml`），私聊（[wp5-session.md](wp5-session.md)、[wp5-delivery.md](wp5-delivery.md)），对社群里一条消息或一个成员的举报（端到端加密，直接发给群主和管理员，`contracts/events/report/`），目录给运营者用的 `/admin/v1`（`server/directory/README.md`）。

## 1. 三件事，一条原则

| 事 | 从哪里到哪里 | 请求 |
| --- | --- | --- |
| 互通的判断（第 3 节） | 服务器或目录 → 服务器 | `GET /_usir/public/v1/version` |
| 上架（第 4 节） | 社群的服务器 → 目录 | `POST /v1/submit` |
| | 目录 → 社群的服务器 | `GET /_usir/public/v1/listing/{space_id}` |
| 搜索（第 5 节） | 服务器 → 目录 | `GET /v1/categories`、`POST /v1/search` |
| 举报的转交（第 6 节） | 举报人的服务器 → 社群的服务器，或私聊对方的服务器 | `POST /_usir/public/v1/reports/inbound` |
| | 举报人的服务器 → 目录 | `POST /v1/reports` |
| | 收的一方 → 举报人的服务器 | `POST /_usir/public/v1/reports/{report_id}/pickup` |

`/_usir/public/v1` 在每台服务器上，`/v1` 在目录上。App 只问自己账号所在的服务器，不直接问目录和别的服务器。

原则是**回头去取**。这些请求都不用登录，里面写的服务器名谁都能编，所以收的一方不相信它，只把它当作“该去问哪台服务器”：照 Matrix 的规则找到那台服务器，用 TLS 证书确认是它，再从它那里把内容取回来，取到的才算数。冒用别人的名字因此没有用：被冒用的服务器会说没有上架这个社群，或者不认得那个口令。

U社 的模块用 Synapse 的联邦客户端向别的服务器发请求，所以带着 Matrix 的 `Authorization: X-Matrix` 头。收的一方不看它，别的实现可以不带。目录不是 Matrix 服务器，它的请求没有这个头。

## 2. 共同的规则

### 2.1 服务器名，和怎样找到服务器

服务器名是 Matrix 的写法：域名或者 IP 地址，可以带端口，例如 `hs1.usir.test`、`hs1.usir.test:8448`、`[2001:db8::1]`。这里只用小写，有大写字母的一律不收：这样每台服务器只有一个名字，可以逐字节比较。

找法照 Matrix 规范里服务器之间的接口，“Resolving server names”一节。`/_usir/public/v1` 和联邦接口在同一个地址上：

1. IP 地址直接连，没有写端口时用 8448。
2. 带端口的域名直接连。
3. 不带端口的域名，先取 `https://<域名>/.well-known/matrix/server`。它可以指向另一个 `主机[:端口]`，再按第 1、2、4 条找。
4. 还是没有端口时，查 SRV 记录 `_matrix-fed._tcp.<域名>`，没有再查旧的 `_matrix._tcp.<域名>`，都没有就用 8448。

核对 TLS 证书和写 `Host` 头，用的是名字本身；`.well-known` 指向别处时，用它给的那个名字。SRV 记录只决定连到哪里。

谁都能让目录去问任何一个名字，所以目录另有几条限制，自己办目录时也该照做：

- 只连公网地址。域名解析出来的地址要查，直接写的 IP 地址也要查。
- 取 `.well-known` 最多跟 5 次转向，每一次都重新查；别的请求一律不跟转向。
- 连接最多等 5 秒，一次请求最多 10 秒，应答最多读 256 KiB。取举报的限制另有规定（第 6.3 节）。
- 找到的地址记 24 小时，`.well-known` 取不到时只记 1 小时。

### 2.2 请求和应答

- 正文是 UTF-8 的 JSON 对象，`Content-Type` 是 `application/json`。不写重复的键，不写 `NaN`。
- 每个请求和应答都带整数 `v`，现在是 1。不认识的字段忽略。
- 时间是 UTC 的毫秒数。二进制内容写成不带填充的 base64url。
- 出错时用 Matrix 的错误格式：`errcode` 给程序判断，`error` 只给开发者看。
- 请求太多时答 429，`retry_after_ms`（毫秒）和 `Retry-After` 头（秒，往上取整）说的都是要等多久。能用多少见第 7 节。
- 秘密不写进地址。服务器会把请求的地址记进日志，所以口令和搜索词都放在正文里。

<!-- example: directory.yaml submit 429 -->
```json
{
  "errcode": "M_LIMIT_EXCEEDED",
  "error": "too many requests",
  "retry_after_ms": 60000
}
```

## 3. 互通的判断

`GET /_usir/public/v1/version` 说明这台服务器运行着 U社 的模块，有哪些功能：

<!-- example: public-governance.yaml getVersion 200 -->
```json
{
  "v": 1,
  "module_version": "0.1.0",
  "features": ["join_info", "listing", "reports"]
}
```

| 功能 | 意思 |
| --- | --- |
| `listing` | 有第 4.3 节的接口，社群可以上架 |
| `reports` | 有第 6 节的两个接口，收得到举报，也交得出举报 |
| `join_info` | 有社群的预览（`contracts/http/public-community.yaml`） |

以后会有新的功能，不认识的忽略。`module_version` 给人看，1 到 64 个字符，不要拿它判断有没有某个功能。

问的一方这样判断，并且记住结果：

| 回答 | 判断 | 最多记多久 |
| --- | --- | --- |
| 200，`v` 是 1，有 `module_version`，`features` 是功能名的列表 | 是 U社 的服务器 | 24 小时 |
| 别的回答，例如普通的 Matrix 服务器答的 404 | 不是 | 1 小时 |
| 429、5xx，或者没有回答 | 还不知道 | 不记，下次再问 |

谁在什么时候问：

- 服务器默认只和 U社 的服务器互通，运营者可以改成和所有 Matrix 服务器互通。自己的用户要预览或加入对方的社群、和对方的用户互相邀请或者新建私聊时，先问再放行，最多等 10 秒。问不到的放行，因为后面的事自己会失败。收到对方的事件时只看记住的结果，不停下来等。
- 目录在第一次收录一个社群之前问，`features` 里要有 `listing`。

这个回答谁都能伪造，它只说明兼容不兼容，**不是安全边界**。要挡住一台服务器，靠运营者的屏蔽名单（[ADR 0004](../adr/0004-server-blocking.md)）。

## 4. 上架

### 4.1 经过

1. 社群的服务器发现上架的资料变了，向目录提交，只说自己的名字和空间 ID，带一个口令（第 4.7 节）。
2. 目录到那台服务器把资料取回来，核对，收录或者拒绝，然后回答提交。
3. 以后目录每天再取一次。

在这些时候提交：群主上架、改了资料或者下架，社群解散、被运营者关闭，或者关闭又撤销了（U社 的服务器等 5 秒，连着改几次只提交一次）；另外，每个上架的社群每天提交一次，服务器连不上时被目录下架的社群就能回来。

没有上架的社群不要提交，目录本来不知道有它。刚下架的要提交，直到目录知道为止：它来取，得到 404，就下架，回答 `not_listed`。连着 8 天目录都没有取到，就不用再提交了，那时它自己已经下架了这个社群（第 4.5 节）。

### 4.2 提交

`POST /v1/submit`：

<!-- example: directory.yaml submit request -->
```json
{
  "v": 1,
  "server_name": "hs1.usir.test",
  "space_id": "!aKRpQnmpLwVVu0chNx_wTdjlIUG6fyNDS8ijCpjjnv0",
  "ask": "QEFCQ0RFRkdISUpLTE1OT1BRUlNUVVZXWFlaW1xdXl8"
}
```

`ask` 可以没有，它只和被运营者下架了的社群有关，见第 4.7 节。正文里没有别的。谁都能替别人提交，目录只用自己取回来的。目录马上去取，最多等 15 秒就回答，所以提交的一方要等得更久，U社 的服务器等 25 秒。

取得怎么样，写在 202 的 `result` 里：

<!-- example: directory.yaml submit 202 -->
```json
{
  "v": 1,
  "result": "taken"
}
```

| 回答 | 意思 | 提交的一方接着怎么做 |
| --- | --- | --- |
| 202，`taken` | 收下了。名片碰到关键词表的还要等目录的运营者看过，才搜得到；目录不说有没有碰到 | 一天以后再提交 |
| 202，`not_listed` | 取到的是没有上架，目录里也没有它了 | 不用再提交。社群明明上架着，就是这个服务器名通到了别处，照 `unreachable` 做 |
| 202，`unreachable` | 这次没有取到，目录以后再取（第 4.5 节） | 1 分钟以后再提交。一直是这样，就每次隔得和它已经持续的时间一样长，最长 1 小时 |
| 202，没有 `result` | 还没有取完：目录正在取的太多，或者这一次取得慢。也可能是取回来已经晚了：同一个社群，以最晚开始的那一次取到的为准 | 同上，但是最长隔一天 |
| 403 `USIR_DIRECTORY_REJECTED` | 不收，`reason` 是原因（第 4.6 节） | 一天以后再提交 |
| 429 `M_LIMIT_EXCEEDED` | 太多了 | 等够 `retry_after_ms`，这段时间里别的社群也不提交 |
| 别的，或者没有回答 | | 1 分钟以后再提交，每次加倍，最长隔 6 小时 |

`result` 以后可能有别的值，不认识的当作没有。最后一列是 U社 的服务器的做法，每次再多等一点随机的时间，免得大家同时来。

<!-- example: directory.yaml submit 403 -->
```json
{
  "errcode": "USIR_DIRECTORY_REJECTED",
  "error": "the directory refuses this community or server",
  "reason": "creator_not_on_server"
}
```

### 4.3 上架的资料

`GET /_usir/public/v1/listing/{space_id}`，给出社群的名片和空间的建房事件：

<!-- example: public-governance.yaml getListing 200 -->
```json
{
  "v": 1,
  "card": {
    "server_name": "hs1.usir.test",
    "space_id": "!aKRpQnmpLwVVu0chNx_wTdjlIUG6fyNDS8ijCpjjnv0",
    "name": "周末桌游",
    "description": "每个周六下午在城西，新手也欢迎。",
    "avatar": "mxc://hs1.usir.test/VvUpqgnsFWkYJOLGRnEyLrZM",
    "category": "games",
    "tags": ["桌游", "周末"],
    "lang": "zh-Hans",
    "join_mode": "approval",
    "member_count": 42,
    "updated_ts": 1797465600000
  },
  "create_event": {
    "type": "m.room.create",
    "state_key": "",
    "sender": "@usir-service:hs1.usir.test",
    "content": {"room_version": "12", "type": "m.space"},
    "origin_server_ts": 1765900000000,
    "depth": 1,
    "prev_events": [],
    "auth_events": [],
    "hashes": {"sha256": "NAsrkOYSr2kF4X3ESi1Ea5oOFw4pR3GYtMeXEoqgbtg"},
    "signatures": {"hs1.usir.test": {"ed25519:a_abcd": "c2lnbmF0dXJl"}}
  },
  "ask_sha256": "9F3IKnUj0Ul0zqBQ4wKOi_BqjuhVqdYwNOu0-57MIwU"
}
```

`card` 的字段：

| 字段 | 规则 |
| --- | --- |
| `server_name`、`space_id` | 就是被问的服务器和空间，不是就不收 |
| `name` | 1 到 64 个字符，不算前后的空白 |
| `description` | 可以没有，最多 1000 个字符 |
| `avatar` | 可以没有。`mxc://` 开头的地址，最多 255 个字符 |
| `category` | 一个分类的 `key`（第 5.1 节）。目录只查写法：小写字母开头，由小写字母、数字和下划线组成，最多 32 个字符。写一个没有的分类也收，只是没有人能按它找到 |
| `tags` | 1 到 5 个标签，每个 1 到 32 个字符，不重复 |
| `lang` | BCP 47 的语言标签，最多 35 个字符，例如 `zh-Hans` |
| `join_mode` | `open` 是随时能加入，`approval` 是要批准。只能邀请加入的社群不能上架 |
| `member_count` | 加入了空间的人数。U社 的服务器不算服务账号 |
| `updated_ts` | 资料最后一次改动的时间 |

字符按 Unicode 码位数，文字里不能有 U+0000。U社 的服务器从空间的状态里拼出它：名字、简介、头像是 `m.room.name`、`m.room.topic`、`m.room.avatar`，分类、标签和语言是 `org.usir.community.listing`，加入方式是 `org.usir.community`。

`create_event` 是空间的 `m.room.create` 事件在联邦里的原样，`hashes` 和 `signatures` 都带着。`ask_sha256` 可以没有，见第 4.7 节。

没有上架、解散或者关闭了、只能邀请加入、不是这台服务器的社群，都答 404 `USIR_DIRECTORY_NOT_LISTED`。不要区分是哪一种，不然外人问得出一个空间在不在这台服务器上。

### 4.4 核对建房事件

从房间版本 12 起，房间的 ID 就是它建房事件的哈希，事件里又写着是谁建的。所以一个空间是哪台服务器建的，谁都能自己算出来，不用相信任何人；只有用户在里面的服务器，不能拿自己的名义上架别人的社群。

目录按顺序核对，有一条不符就拒绝，括号里是 `reason`：

1. `type` 是 `m.room.create`，`state_key` 是空字符串，`content` 是一个对象（`not_create_event`）。
2. 事件里没有 `room_id`（`create_event_has_room_id`）。
3. `content.room_version` 是 `"12"`（`unsupported_room_version`）。
4. `content.type` 是 `m.space`（`not_a_space`）。
5. `sender` 是被问的服务器上的账号，有 `content.additional_creators` 时里面的每一个也是（`creator_not_on_server`）。
6. 由事件算出的房间 ID 等于 `space_id`（`create_event_hash_mismatch`）。事件写不成规范 JSON，例如含有小数时，是 `create_event_not_canonical`。

房间 ID 的算法是 Matrix 规范里的参考哈希（reference hash）：

1. 只留下事件的这些键：`event_id`、`type`、`room_id`、`sender`、`state_key`、`content`、`hashes`、`depth`、`prev_events`、`auth_events`、`origin_server_ts`。`content` 整个留下。
2. 写成规范 JSON：[signing.md](../../contracts/formats/signing.md) 的“规范 JSON”一节。
3. 取 SHA-256，写成不带填充的 base64url，前面加上 `!`，一共 44 个字符。

上面例子里的事件，第 2 步得到：

```text
{"auth_events":[],"content":{"room_version":"12","type":"m.space"},"depth":1,"hashes":{"sha256":"NAsrkOYSr2kF4X3ESi1Ea5oOFw4pR3GYtMeXEoqgbtg"},"origin_server_ts":1765900000000,"prev_events":[],"sender":"@usir-service:hs1.usir.test","state_key":"","type":"m.room.create"}
```

第 3 步得到 `!aKRpQnmpLwVVu0chNx_wTdjlIUG6fyNDS8ijCpjjnv0`。

事件的签名不用核对：内容已经由 `space_id` 定死，`signatures` 也不在哈希里。

### 4.5 之后再取，和下架

| 取的结果 | 目录怎么做 |
| --- | --- |
| 核对通过 | 收录，一天以后再取。名片碰到关键词表的留给运营者看，也每天取 |
| 404 或 410 | 马上下架 |
| 200，但是核对不通过 | 马上下架 |
| 别的回答、转向、超时、连不上 | 每小时再取一次。从第一次取不到起满 7 天就下架，然后每天取一次；满 30 天还取不到就不再取 |

以前没有收录过的社群，取不到时隔 10 分钟再取，3 次都取不到就忘掉。下架以后又取得到的重新收录；社群的服务器自己还在提交，也会让它回来。

服务器答 429 时，目录把这台服务器上该取的社群排开，每 2 秒取一个。服务器可以限制次数，但是要让目录 2 秒取得到一个，不然社群多的服务器一天取不完。

运营者在目录里下架的社群不一样：它一直是下架的，提交都答 403，直到运营者恢复它。它自己的服务器问得到为什么，见第 4.7 节。

### 4.6 不收的原因

| `reason` | 意思 |
| --- | --- |
| `server_rejected` | 运营者不收这台服务器的任何东西 |
| `removed` | 运营者下架了这个社群。写给群主的话见第 4.7 节 |
| `not_usir_server` | 第 3 节的回答里没有 `listing` |
| `creator_not_on_server`、`create_event_hash_mismatch`、`not_create_event`、`create_event_has_room_id`、`unsupported_room_version`、`not_a_space`、`create_event_not_canonical` | 建房事件没有通过第 4.4 节 |
| `card_for_other_community` | 名片写的是别的服务器或别的空间 |
| `invite_only` | 只能邀请加入 |
| `card_invalid` | 名片有字段不合第 4.3 节 |
| `listing_invalid`、`listing_invalid_json` | 应答缺了一部分，或者不是严格的 JSON |

以后会有新的原因，不认识的当作不收。

### 4.7 运营者下架的社群，和写给群主的话

目录的运营者下架一个社群时，可以写明违反了哪一条，再给群主写几句话。社群自己的服务器再来提交时，目录在 403 里把它们说出来：

<!-- example: directory.yaml submit 403 -->
```json
{
  "errcode": "USIR_DIRECTORY_REJECTED",
  "error": "the directory refuses this community or server",
  "reason": "removed",
  "removal": {
    "removed_ts": 1797552000000,
    "reason": "scam",
    "message": "“交流”频道里有人卖别人的账号，三个人举报过。"
  }
}
```

| 字段 | 内容 |
| --- | --- |
| `removed_ts` | 什么时候下架的 |
| `reason` | 可以没有。违反了哪一条，用词和举报的 `reason` 一样（第 6.3 节） |
| `message` | 可以没有。运营者写的话，最多 1000 个字符。App 只当作文字显示 |

这些话说的是群主，只给群主和他的服务器的运营者看，而替别人提交是谁都可以的，所以目录要知道来提交的是不是社群自己的服务器。做法还是回头去取：

1. 服务器给每个社群准备一个口令 `ask`：32 个字节，写成 43 个字符的 base64url，谁也猜不出来。每次提交都带着它。
2. 上架的资料里写着 `ask_sha256`，是 `ask` 这 43 个字符的 SHA-256，写成 base64url。上面例子里的两个就是一对。
3. 目录收到运营者下架了的社群的提交，里面有 `ask`，就去那台服务器取一次上架的资料，只看 `ask_sha256`。对得上，才在 403 里加上 `removal`。

对不上、没有取到，或者目录正在取的太多，403 里就只有 `reason`。这时留着以前听到的，不要当作运营者把话收回了：真的收回了的，`removal` 里只有 `removed_ts`。

一个口令只该管一个社群、一个目录，免得一个目录拿着它去问另一个。U社 的服务器自己抽一个 32 字节的随机数，留着不给任何人，再算出每一个口令，所以不用一个一个地存：

```text
ask = HMAC-SHA-256(密钥 = 随机数, 数据 = "usir:directory-ask:v1" ‖ 换行 ‖ 目录的地址 ‖ 换行 ‖ 空间 ID)
```

运营者可以改写给群主的话，下一次提交就听得到，最晚是一天以后。U社 的服务器在群主打开上架的那一页时也提交一次，距离上一次不到 10 分钟的除外。

## 5. 搜索

### 5.1 分类

`GET /v1/categories` 给出兴趣分类。运营者改了分类，`version` 就加一；`key` 的意思不变，名字会改。`names` 里至少有 `zh-Hans` 和 `en`。

<!-- example: directory.yaml getCategories 200 -->
```json
{
  "v": 1,
  "version": 1,
  "categories": [
    {"key": "games", "names": {"zh-Hans": "游戏", "en": "Games"}},
    {"key": "books", "names": {"zh-Hans": "读书", "en": "Books"}}
  ]
}
```

应答带着 `Cache-Control: public, max-age=300`。U社 的服务器留一份副本给自己的用户，每小时更新。

### 5.2 搜索

`POST /v1/search`。条件都可以不写，写了的都要符合：

<!-- example: directory.yaml search request -->
```json
{
  "v": 1,
  "q": "桌游",
  "category": "games",
  "lang": "zh"
}
```

| 字段 | 怎样匹配 |
| --- | --- |
| `q` | 最多 100 个字符，在名字、简介和标签里找。中文、日文和韩文按相邻的两个字找，只有一个字时找这个字；别的文字按词的开头找，至少 2 个字符，`photo` 找得到 `photography` |
| `category` | 分类的 `key` |
| `tag` | 一个完整的标签，最多 32 个字符 |
| `lang` | 语言标签，`zh` 也找得到 `zh-Hans` 和 `zh-Hant` |
| `cursor` | 上一页的 `next_cursor` |

文字先按 NFKC 规范化，再转成小写，繁体字当作对应的简体字，收录和搜索时都这样，所以用哪一种写、用哪一种搜都找得到；应答里还是群主写的样子。名字里就有 `q` 的排在前面，然后是人多的，再然后是最近改过的。

一页有 20 个。下面只写出其中一个：

<!-- example: directory.yaml search 200 -->
```json
{
  "v": 1,
  "items": [
    {
      "server_name": "hs1.usir.test",
      "space_id": "!aKRpQnmpLwVVu0chNx_wTdjlIUG6fyNDS8ijCpjjnv0",
      "name": "周末桌游",
      "description": "每个周六下午在城西，新手也欢迎。",
      "avatar": "mxc://hs1.usir.test/VvUpqgnsFWkYJOLGRnEyLrZM",
      "category": "games",
      "tags": ["桌游", "周末"],
      "lang": "zh-Hans",
      "join_mode": "approval",
      "member_count": 42,
      "updated_ts": 1797465600000
    }
  ],
  "next_cursor": "bzIw"
}
```

没有 `next_cursor` 就是最后一页，最多翻到第 1000 个左右。`cursor` 的内容由目录决定，原样交回去就行。

替用户转发搜索的服务器：

- 只转发上表里的字段，不写是谁在搜，也不转告用户的地址。
- 从结果里去掉自己屏蔽的、不互通的服务器上的社群。所以一页可能不满 20 个，甚至一个也没有，有 `next_cursor` 就接着翻。

## 6. 举报的转交

### 6.1 谁收到，收到什么

运营者处理两种举报：一个社群本身，和私聊里对方的骚扰。举报人的服务器总是自己留一份，另外转交给：

| 举报的是 | 转交给 | 举报人选了不转交时 | 给不给消息的密钥 |
| --- | --- | --- | --- |
| 建在别的服务器上的社群 | 那台服务器 | 不转交 | 给 |
| 私聊里别的服务器的账号 | 那个账号的服务器 | 不转交 | 给 |
| 上架了的社群 | 目录 | 照样转交 | **从不** |

被自己屏蔽的服务器，和自己不互通的服务器，什么也不转交给它。

转交的内容**从不写举报人是谁**，收的一方只知道来自哪台服务器。私聊只有两个人，对方的服务器仍然猜得出是谁举报的。App 在举报之前列出谁会收到，并且说明这一点。

一条消息是不是举报人自己写的，因此只有举报人的服务器查得了。它不收这样的证据，不然谁都能写一条违规的消息再举报社群。

消息的密钥只交给有这个房间的服务器：它本来就存着密文，用密钥核对自己的那一份，就不用相信举报人的服务器。目录没有那个房间，给了也核对不了，所以不给。

### 6.2 通知

举报人的服务器给每个收件方各生成一个口令，只存口令的 SHA-256，然后发通知：给服务器的发到 `POST /_usir/public/v1/reports/inbound`，给目录的发到 `POST /v1/reports`，正文一样。

<!-- example: public-governance.yaml receiveReport request -->
<!-- example: directory.yaml report request -->
```json
{
  "v": 1,
  "report_id": "r_3q2-7wAAAAAAAAAAAAAAAQ",
  "from_server": "hs2.usir.test",
  "pickup_token": "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8"
}
```

| 字段 | 内容 |
| --- | --- |
| `report_id` | 这份举报在举报人服务器上的编号：`r_` 加 16 个随机字节的 base64url，22 个字符 |
| `from_server` | 举报人的服务器 |
| `pickup_token` | 取件的口令：32 个随机字节的 base64url，43 个字符。每个收件方的都不一样 |

收的一方马上回答，之后再去取。服务器答 200，目录答 202：

<!-- example: public-governance.yaml receiveReport 200 -->
<!-- example: directory.yaml report 202 -->
```json
{
  "v": 1,
  "known": false
}
```

它还要这样处理：

- 已经有这份举报的（`from_server` 和 `report_id` 都相同），`known` 是 `true`，不再取。没有的是 `false`，马上就去取。旧的版本不写 `known`，当作 `false`。
- 同一份已经在等着取的，换成这次的口令。取过一次以后，还有举报人的服务器重启以后，口令都会变。
- 屏蔽了那台服务器，或者不和它互通：403 `USIR_GOVERNANCE_SERVER_BLOCKED`。目录是 403 `USIR_DIRECTORY_REJECTED`，`reason` 是 `server_rejected`。
- `from_server` 是自己：400。
- 等着取的太多：429。

发的一方等 10 秒。对方说 `known` 是 `true` 才算送到了，在那以前过一会儿再通知，从举报的时候算起最多 7 天。自己家里的服务器会关机几天；来取的那一次，答复可能断在半路，对方也可能正好存不进去。这些发的一方都看不见，所以对方来取过了也再问一次。

| 上一次怎样 | 过多久再通知 |
| --- | --- |
| 没有得到 200 或 202 | 30 秒，以后每次加倍，最长 10 分钟。举报过了 1 小时以后，每小时一次 |
| 对方收下了，没有来取 | 10 分钟。举报过了 1 小时以后，1 小时 |
| 对方来取了 | 10 分钟。说没有、又来取的，第二次、第三次、第四次以后分别是 1 小时、6 小时和 24 小时；取了 5 次的不再通知 |
| 对方答 400 或 403 | 不再通知，它不收 |

给同一个对方的有好几份在等时，一份没有通知成，别的也等半分钟，下一次先轮到另外一份。

### 6.3 取件

收的一方按 `from_server` 找到举报人的服务器（第 2.1 节），向 `POST /_usir/public/v1/reports/{report_id}/pickup` 交出口令：

<!-- example: public-governance.yaml fetchReport request -->
```json
{
  "v": 1,
  "pickup_token": "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8"
}
```

- 口令从第一次写在通知里的时候起 1 小时有效，只能用一次。应答一发出去就算用过，没有收完也一样，再来通知时会带上新的。
- 口令不对、用过了、过期了，或者没有这份举报，都答 403 `USIR_GOVERNANCE_PICKUP_TOKEN_INVALID`，不区分。
- 收的一方最多等 20 秒，目录连同找服务器一共最多等 30 秒，应答都最多读 6 MiB。
- 取不到就把这个通知丢掉，自己不再试，等对方再来通知（第 6.2 节）。一直没有取走的，举报还在举报人的服务器上，那里的运营者看得到它没有被取走。

应答是举报的内容。下面是社群的服务器取到的一份：

<!-- example: public-governance.yaml fetchReport 200 -->
```json
{
  "v": 1,
  "report": {
    "report_id": "r_3q2-7wAAAAAAAAAAAAAAAQ",
    "from_server": "hs2.usir.test",
    "created_ts": 1797469200000,
    "target": {
      "kind": "community",
      "community": {
        "server_name": "hs1.usir.test",
        "space_id": "!aKRpQnmpLwVVu0chNx_wTdjlIUG6fyNDS8ijCpjjnv0"
      }
    },
    "reason": "scam",
    "comment": "频道里一直有人让大家先交钱。",
    "listed": true,
    "evidence": [
      {
        "type": "megolm",
        "status": "verified",
        "verified_by": "hs2.usir.test",
        "room_id": "!OA75y3FOVoEJ7dW6bQNBwvMDrowdVzIN2KPJW0UCTpg",
        "event_id": "$ocBvLyTZtgGd0z9HJIjzLWPxvN0mP4r4aEWyH5RoprA",
        "sender": "@uavoakkg7ukj2yunv:hs2.usir.test",
        "origin_server_ts": 1797465600000,
        "event_type": "m.room.message",
        "content": {"msgtype": "m.text", "body": "测试消息 0"},
        "message_key": "hWC4AiLRlzbKC3ZM-GNdOLZxjsMmg1M30xewNoTc5-U"
      }
    ]
  }
}
```

| 字段 | 内容 |
| --- | --- |
| `report_id`、`from_server` | 和通知里的一样 |
| `created_ts` | 举报的时间 |
| `target` | 举报的对象。社群是 `{"kind": "community", "community": {"server_name", "space_id"}}`；私聊是 `{"kind": "dm", "room_id", "user_id"}`，`user_id` 是被举报的账号 |
| `reason` | 一个小写的词：`spam`、`scam`、`harassment`、`hate`、`violence`、`sexual`、`minors`、`illegal`、`impersonation`、`other`。以后会有新的，不认识的照样留着，显示成“其他” |
| `comment` | 可以没有。举报人写的话，最多 1000 个字符 |
| `listed` | 可以没有。举报的时候社群上架了没有 |
| `evidence` | 最多 20 条，可以是空的 |

证据有三种：

| 字段 | `megolm`：端到端加密的消息 | `room`：不加密的房间里的消息 | `direct`：私聊里只有举报人的手机上还有的（直连传的，服务器过了保留期已经删掉的，手机没有密钥的） |
| --- | --- | --- | --- |
| `status` | `verified`、`failed` 或 `not_found` | 一样 | 总是 `unverified`：没有一台服务器核对得了，只能当线索 |
| `verified_by` | 核对它的服务器 | 一样 | 没有 |
| `room_id`、`event_id` | 有 | 有 | 没有 |
| `sender`、`origin_server_ts` | 找到了事件时有 | 一样 | 没有 |
| `event_type`、`content` | `verified` 时，解开的类型和内容 | `verified` 时，存着的类型和内容 | 只有 `content`，里面只有 `body`，最多 4000 个字符 |
| `failure` | `failed` 时，哪一项没有通过（第 6.5 节） | `failed` 时，`redacted` 是已经撤回，`encrypted` 是其实加密了 | 没有 |
| `from`、`ts` | 没有 | 没有 | 谁写的（`reported` 是被举报的，`reporter` 是举报人），什么时候 |
| `message_key` | 只给有这个房间的服务器 | 没有 | 没有 |

- `content` 可能没有：举报人的服务器要设了保管证据的密钥，才留着内容。
- `message_key` 也可能没有：它只在内存里，有这个房间的服务器取过一次、举报过了 1 小时，或者举报人的服务器重启过，就没有了。
- 内容是发消息的人写的，什么都可能有。写成紧凑的 JSON 最多 262144 字节，最多 32 层，更深的地方是 `null`。收的一方存不下某一条的内容时，去掉内容，留下举报。

### 6.4 收的一方怎样核对

1. 每个字段都合格式，`report_id` 和 `from_server` 跟通知里的一样，否则整份丢掉。只留认得的字段。
2. 举报和自己有关，否则整份丢掉：
   - 社群的服务器：`target` 是建在自己这里的社群，解散了但是空间还在的也算。
   - 私聊对方的服务器：`user_id` 是自己的账号，而且现在或者以前在那个房间里。
   - 目录：`target` 是社群，而且目录知道它，不管现在有没有收录。
3. 证据来自举报的对象，否则整份丢掉：私聊的证据只能来自那个房间；社群的只能来自它的空间和频道，不能有 `direct` 的。频道要是建空间的那个账号建的，光自称属于这个社群的房间不算。目录没有这些房间，略过这一条。
4. 用自己存着的消息重新核对，用自己的结果和内容，`verified_by` 写自己：`room` 的直接读事件，`megolm` 的用 `message_key` 解开自己存着的密文（第 6.5 节）。
5. 自己核对不了的，留下对方的结果，`verified_by` 写对方：没有 `message_key` 的，和房间在自己这里已经删掉的。目录一律是这样。
6. 密钥核对完就丢掉，不写进数据库，也不写进日志。

### 6.5 一条消息的密钥

Megolm 的每条消息有一个 128 字节的棘轮值。算它的密钥是一次 HKDF-SHA-256（RFC 5869），分成两步，交出去的是第一步的结果：

```text
message_key = HMAC-SHA-256(密钥 = 32 个零字节, 数据 = 棘轮值的 128 字节)
AES-256 密钥（32 字节） ‖ HMAC 密钥（32 字节） ‖ IV（16 字节）
            = HKDF-Expand(message_key, info = "MEGOLM_KEYS", 80 字节)
```

- 它只开这一条消息。从它算不出棘轮值，也就开不了同一个人之前和之后的消息。
- 不交第二步的 80 字节，因为 Megolm 的 MAC 没有盖住 IV：举报人换一个 IV，就能改掉明文的前 16 个字节，没有人看得出来。

它写成 43 个字符的 base64url，最后一个字符没有用到的两位是零。

核对一条 `megolm` 的证据，照下面的顺序，第一项没有通过的就是 `failure`。事件取自己存着的那一份，举报人交来的只有密钥，所以举报人左右不了是谁写的：

| 检查 | `failure` |
| --- | --- |
| 事件没有被撤回 | `redacted` |
| 类型是 `m.room.encrypted` | `not_encrypted` |
| `algorithm` 是 `m.megolm.v1.aes-sha2` | `not_megolm` |
| `session_id` 是一把 Ed25519 公钥，32 字节，不带填充的 base64 | `bad_session_id` |
| `ciphertext` 是 base64，解开是一条 Megolm 消息 | `not_base64`，或者 `message_` 开头的词 |
| 签名在这把公钥下有效 | `bad_signature` |
| MAC 在 HMAC 密钥下有效 | `bad_mac` |
| 密文是整数个 AES 块，解密以后填充正确 | `bad_ciphertext`、`bad_padding` |
| 明文是 JSON | `plaintext_not_json` |
| 明文是一个对象，有 `type` | `plaintext_not_event` |
| 明文里的 `room_id` 是这个房间 | `other_room` |

自己这里没有这个事件时是 `not_found`。以后会有新的词。

读消息要和 App 完全一样，不然有人能写出大家都看得见、却举报不了的消息。字段的顺序、重复的字段、过长的序号怎样读，哪些签名要拒绝，写在 `contracts/http/client-governance.yaml` 的 `MegolmEvidence` 里，每一种情形在 `megolm-evidence.json` 里都有样例。上面例子里的证据就是其中的 `message`。

编辑这类关系（`m.relates_to`）在 Matrix 里不加密，写在密文外面。解开的内容自己没有 `m.relates_to` 时，补上外面的那一个。

## 7. 能用多少

请求里的服务器名谁都能写，所以一个来源能用掉多少，按它的网络地址算。按服务器名算的是所有来源合在一起，比一个来源的多几倍：这样谁也用不光别人那台服务器的份额。IPv6 地址按它的 /64 算，同一个 /48 合起来另有上限。超过的答 429。

服务器的（每个来源地址）：

| 接口 | 上限 |
| --- | --- |
| `GET /_usir/public/v1/version` | 每秒 1 次，最多攒 60 次 |
| `GET /_usir/public/v1/listing/{space_id}` | 每秒 1 次，最多攒 60 次 |
| `POST /_usir/public/v1/reports/inbound` | 每秒 1 次，最多攒 30 次；新的举报每小时一共 100 份，留下的每天一共 64 MiB；同时等着取的 10 份 |
| `POST /_usir/public/v1/reports/{report_id}/pickup` | 每秒 1 次，最多攒 3000 次 |

以一台服务器的名义来的举报，不管是谁发的，每小时一共 2000 份；同时等着取的一共 1000 份。通知和取件的正文最多 4 KiB。

目录的（默认值，运营者可以改）：

| 接口 | 上限 |
| --- | --- |
| 所有接口 | 每个来源地址每分钟 600 次。正文最多 16 KiB，要在 10 秒之内到齐 |
| `POST /v1/submit` | 每个来源地址每小时 240 次，每台服务器每小时 2400 次；一台服务器最多有 200 个社群在等第一次取 |
| `POST /v1/reports` | 每个来源地址每天 300 份，留下的每天一共 64 MiB，同时等着取的 10 份；每台服务器每小时 2000 份；同时等着取的一共 1000 份 |

## 8. 最少要实现什么

| 想做到 | 要实现 |
| --- | --- |
| U社 服务器的用户能加入这里的社群，能和这里的用户私聊 | `GET /_usir/public/v1/version`。社群和私聊本身另有约定，见开头 |
| 社群能上架 | `features` 里有 `listing`，`GET /_usir/public/v1/listing/{space_id}`，向目录提交 |
| 群主看得到目录的运营者为什么下架了他的社群 | 提交时的 `ask`，上架的资料里的 `ask_sha256`（第 4.7 节） |
| 自己的用户能搜社群 | 向目录要分类、转发搜索 |
| 收得到举报 | `features` 里有 `reports`，`POST /_usir/public/v1/reports/inbound`，去取件，照第 6.4 节核对 |
| 交得出举报 | 发通知，`POST /_usir/public/v1/reports/{report_id}/pickup` |
| 自己办一个目录 | `/v1` 下面的四个接口，第 2.1 节的限制，第 4.4、4.5 和 6.4 节 |

每台服务器用哪个目录，由它的运营者配置（U社 模块的 `directory.url`）。没有配置的服务器不上架，也搜不了。

## 9. 各方看得到什么

| 谁 | 看得到 | 看不到 |
| --- | --- | --- |
| 目录 | 上架的社群的名片，它本来就是公开的；哪台服务器在搜什么；对上架社群的举报和证据，来自哪台服务器 | 是谁在搜，是谁举报的；举报里没有的消息 |
| 社群的服务器 | 对它的社群的举报和证据，来自哪台服务器；目录的运营者下架它的社群时写给群主的话 | 是谁举报的 |
| 私聊对方的服务器 | 举报和证据，来自哪台服务器。私聊只有两个人，猜得出是谁举报的 | 证据以外的消息 |
| 举报人的服务器 | 举报和证据，是谁举报的，谁取走了 | 证据以外的加密消息 |

日志里不写请求的正文、口令、密钥、搜索词、账号和网络地址。U社 的模块和目录对举报只记自己的编号、收件方的种类和数目。Synapse 自己会记请求的地址和对方的服务器名，所以地址里只有举报的编号。

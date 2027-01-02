# C4 自定义的 Matrix 事件

每种自定义事件一份 JSON Schema（2020-12 版），按定义方分子目录。Schema 描述的是事件的 `content`，事件类型、状态键、谁可以写、是否加密写在顶层的 `x-usir` 注解里。频道里的普通消息不在此列，它们使用 Matrix 标准的消息、回复、提及和删除。

| 子目录 | 内容 | 定义方 |
| --- | --- | --- |
| `community/` | 社群空间里的状态事件、频道标记、保留期事件，文件消息和对账器事件上的附加字段；账号在一个社群里的昵称 `org.usir.community.profile`；频道的文字消息里 @ 的人在哪几个字上 `org.usir.mentions`；一条频道消息是发送的手机的第几条 `org.usir.number`，往回翻时服务器还补不到消息的地方 `org.usir.missing_after`，撤回和删除的通知 `org.usir.community.recall`；换了手机以后，向写消息的人问密钥的设备间消息 `org.usir.community.key_request` | WP2，昵称 WP6，@ WP8，编号、撤回、问密钥 WP3 |
| `dm/` | 私聊房间里的事件、对方记录和私聊用的设备间消息 | WP5 |
| `p2p/` | 牵线和“上线通知”的设备间消息 | WP5 |
| `report/` | 发给社群管理员的举报和确认 | WP6 |
| `identity/` | 公开资料里的身份声明，更换密钥后的通知，交接记录密钥的设备间消息 | WP4 |
| `push/` | 登记推送时的 `data` 对象 | WP9 |
| `defs.schema.json` | 各事件共用的定义：版本号、时间、账号 ID、房间编号、频道的键等 | WP0 |

## 约定

- 每类载荷带整数字段 `v`，从 1 开始。接收方遇到更高的版本时忽略不认识的字段，遇到不认识的事件类型时忽略整个事件。Matrix 标准事件（`m.room.retention`）没有 `v`。
- Schema 默认允许多出来的字段，这样旧版本的接收方能读新版本的载荷。发送方只写约定里有的字段。
- `x-usir` 注解：`owner` 定义方；`kind` 是 `state`（状态事件）、`room`（房间事件）、`to-device`（端到端加密的设备间消息）、`room-account-data`（房间的账号数据，只下发给自己的设备）、`field`（标准事件上的附加字段）或 `pusher`；`room` 写明放在哪类房间；`state_key` 写明状态键；`writer` 是写入需要的最低身份（`owner` 群主、`admin` 管理员、`service` 只有服务账号、`creator` 建房者）；`encrypted` 是否加密；`status` 目前都是 `draft`。
- 附加字段的文件名以 `field.` 开头，例如 `field.org.usir.file.schema.json`。
- 每份 Schema 至少带一个 `examples`，CI 用它自测。封装成密文的记录另在 `$defs/plaintext` 写明明文，在 `x-usir.plaintext_examples` 给出明文的示例，`x-usir.sealed_ctx` 是封装时的用途。
- Schema 不写 `$id`，文件在仓库里的路径就是它的标识。跨文件的 `$ref` 一律写相对路径，例如 `../defs.schema.json#/$defs/v`，不写绝对地址。这样按规范解析引用的现成工具都能直接读：CI 用 Redocly CLI 打包和检查 OpenAPI 文件，用 json-schema-ref-parser 展开每份 Schema（`tools/ci/check_contracts_tools.sh`），Prism 也能直接用 OpenAPI 文件起模拟服务器。
- `defs.schema.json` 里有格式要求的定义各带一个 `examples`，模拟服务器用它生成合法的值。CI 检查这些例子能通过校验。

## 房间的类别和邀请附带的状态（WP1）

服务器配置把 `org.usir.community`、`org.usir.channel` 和 `org.usir.dm` 加入邀请附带的状态（Synapse 的 `room_prejoin_state.additional_event_types`）。它们只用于显示和初步判断。房间属于哪一类，以建房者和空间的对账结果为准：建房者是服务账号、并且被某个空间的对账结果列为频道的，是社群房间；符合私聊模板（一对一、开启加密、普通账号建立、带 `org.usir.dm`）的，是私聊房间。

私聊房间只有两个账号。App 只向登记的对方账号发送房间密钥，房间里出现其他账号时不发密钥、它发来的事件不进入会话，并在会话里告警，见技术方案的“私聊只有两个人”。登记另有一份加密的副本存在房间的账号数据里，就是对方记录 `org.usir.dm.peer`，用 C7 的 [`usir-sealed-v1`](../formats/sealed-record.md) 封装；只从服务器恢复时靠它认出对方。做不做对方记录由 G1 的安全评审确认。服务器另外拒绝本服务器的用户往私聊房间里邀请或加入第三个账号（错误码见 `contracts/errors/dm.yaml`）。

## 不放在服务器上的设置

用户的设置只存在手机的存档里，不放在服务器的账号数据里。例外有三个：拉黑名单用 Matrix 标准的忽略名单；[免打扰](push/README.md#免打扰)和“叫对方上线”的开关落在推送规则上；群内昵称放在社群空间的账号数据 `org.usir.community.profile` 里，它本来就明文写在空间和各频道的成员资料里，服务器多知道的只是哪一个是用户自己起的。App 不向服务器发送已读回执和输入状态。

账号数据里另外只放两样密文，都不含设置：Matrix 秘密存储的条目，其中有记录密钥 `org.usir.record_key`；每个私聊房间的对方记录 `org.usir.dm.peer`。不加密的有两条，写的都是服务器本来就看得到的：`org.usir.secret_names` 是 App 在秘密存储里放了哪几样（ADR 0010 第 8 条），`org.usir.recovery` 是默认的那把秘密存储密钥恢复得了账号的哪一套身份（C7 [`identity.md`](../formats/identity.md)“账号里记着什么能恢复它”）。

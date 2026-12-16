# 加密记录的封装 `usir-sealed-v1`

存在服务器的账号数据里、只给自己读的小记录，用这种格式加密并带认证。首版只有一种记录：私聊的对方记录，见 C4 的 [`org.usir.dm.peer`](../events/dm/org.usir.dm.peer.schema.json)。定义方是 WP4。设计随“私聊只有两个人”的威胁模型在 G1 评审，格式在 G2 之后冻结。评审不通过时不做对方记录，这份格式也随之撤下。

## 记录密钥

- 32 字节的随机数，注册后建立密钥备份时生成，存在本机的存档里。
- 同时放进 Matrix 的秘密存储，秘密的名字是 `org.usir.record_key`，值是这 32 字节的不带填充的 base64url。恢复密钥、恢复密码和身份备份都能取回它；更换恢复密钥或恢复密码之后重新写入。
- 用旧设备验证新设备时，SDK 不代传自定义的秘密，由旧设备用加密的设备间消息 [`org.usir.device.record_key`](../events/identity/org.usir.device.record_key.schema.json) 交给新设备。只发给自己账号下已经交叉签名的设备，接收方也只认这样的来源。

## 封装

1. 算法是 XChaCha20-Poly1305（IETF 的写法，24 字节随机数，16 字节认证标签），密钥是记录密钥。
2. 每写一次记录都用新的 24 字节随机数，不复用。
3. 认证的附加数据是一段规范 JSON（规则见 [signing.md](signing.md)），恰好有三个字段：`ctx` 是这类记录的用途，`user_id` 是自己的账号 ID，`room_id` 是记录所在房间的编号。所以记录挪不到别的房间或别的账号下。
4. 明文是记录对象的规范 JSON，UTF-8 编码。
5. 结果写成 JSON 对象：

| 字段 | 内容 |
| --- | --- |
| `v` | 1 |
| `format` | 固定为 `usir-sealed-v1` |
| `nonce` | 24 字节的随机数，不带填充的 base64url，32 个字符 |
| `ciphertext` | 密文连同末尾 16 字节的认证标签，不带填充的 base64url |

解封时按顺序检查，任何一步不通过就当作记录读不到：`format` 是 `usir-sealed-v1`；`nonce` 和 `ciphertext` 能严格解码，长度对；用本机算出的附加数据（自己的账号 ID、记录所在的房间）解密并通过认证；明文是合法的规范 JSON，其中的 `room_id` 与记录所在的房间相同。

## 用途

| `ctx` | 记录 | 定义方 |
| --- | --- | --- |
| `usir:dm-peer:v1` | 私聊的对方记录 `org.usir.dm.peer` | WP5 |

用途的值和签名共用 [signing.md](signing.md) 里的登记表，新的用途在那里登记。

## 示例

[`sealed-record.schema.json`](sealed-record.schema.json) 和 `org.usir.dm.peer` 的示例用的记录密钥是字节 0 到 31，随机数是字节 0 到 23，自己的账号是 `@uaaaaaaaaaaaaaaaa:hs1.usir.test`。这两个值只用于示例，真实的记录不能这样取。测试向量（有效的、密文被改动的、换了房间编号的、换了账号的）由 WP4、WP5 在第一阶段补到 `contracts/testvectors/sealed/`。

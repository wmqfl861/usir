# 加密记录的封装 `usir-sealed-v1`

存在服务器的账号数据里、只给自己读的小记录，用这种格式加密并带认证。首版只有一种记录：私聊的对方记录，见 C4 的 [`org.usir.dm.peer`](../events/dm/org.usir.dm.peer.schema.json)。定义方是 WP4。设计随“私聊只有两个人”的威胁模型在 G1 评审，格式在 G2 之后冻结。评审不通过时不做对方记录，这份格式也随之撤下。核心库的接口是 C2 `IdentityProvider` 的 `set_up_record_key`、`seal` 和 `unseal`（`core/usir-types/src/identity.rs`）。

## 记录密钥

- 32 字节的安全随机数。一个账号只有一把在用，只在建立秘密存储的地方写进去（C2 的 `set_up_record_key`）：注册后建立密钥备份时，或者重置秘密存储时。重置时本机存着这把就沿用，写进新的秘密存储；本机也没有，才生成新的。别处都不生成：还没收到它的设备、打不开秘密存储的设备绝不自己生成一把，否则两台设备各有一把，互相读不了对方写的记录。
- 放进 Matrix 的秘密存储，秘密的名字是 `org.usir.record_key`，值是这 32 字节的不带填充的 base64url；本机的存档里也存一份。本机打得开账号现在的秘密存储时，总用其中的那把，存档里的随之更新；打不开时才用存档里的那把，它可能已经旧了（见“解封”的第 5 步）。恢复密钥、恢复密码和身份备份都能取回它；更换恢复密钥或恢复密码之后重新写入。
- 用旧设备验证新设备时，SDK 不代传自定义的秘密，由旧设备用加密的设备间消息 [`org.usir.device.record_key`](../events/identity/org.usir.device.record_key.schema.json) 交给新设备。只发给自己账号下已经交叉签名的设备，接收方也只认这样的来源。重置秘密存储时生成了新的记录密钥的设备，也用这个消息把新的那把发给自己账号下其他已经交叉签名的设备，收到的设备换掉存档里的。
- 更换身份密钥时换一把新的记录密钥，重新封装全部记录（[identity.md](identity.md) 的“更换密钥的做法”第 5 步，有本机登记的设备按本机的登记封装）。更换之前，拿着旧种子的人也持有这把记录密钥，写得出假的记录，重新封装洗不掉那时已经在服务器上的假记录（威胁模型 `docs/threat-models/wp4-identity.md` 的 R16）。
- 本机打不开秘密存储、存档里也还没有账号的记录密钥时，`seal` 和 `unseal` 答 `USIR_SECURITY_RECORD_KEY_PENDING`，等它到；账号的秘密存储里根本没有记录密钥时答 `USIR_SECURITY_NO_RECORD_KEY`，按没有记录处理：已有历史的私聊同样交 `Registration::Lost`，不当作第一次见到（见下文“解封”之后的说明）。

## 派生

记录密钥本身不直接用。从它用 HKDF-SHA256（RFC 5869）派生两样东西，盐为空（零长度），`info` 是标签的 ASCII 字节：

| 标签 | 长度 | 用途 |
| --- | --- | --- |
| `usir-sealed-v1:key` | 32 字节 | 加密密钥 |
| `usir-sealed-v1:kid` | 8 字节 | 密钥编号，写在封装里，读的一方据此分出别的记录密钥封的记录 |

标签以格式名开头。以后的格式用自己的标签，和这一版在密钥上互不相干。密钥编号只是记录密钥的指纹，从它推不出记录密钥。

## 封装

1. 算法是 XChaCha20-Poly1305（IETF 的写法，24 字节随机数，16 字节认证标签），密钥是上面的加密密钥。
2. 每写一次记录都用新的 24 字节随机数，不复用。
3. 认证的附加数据是一段规范 JSON（规则见 [signing.md](signing.md)），恰好有三个字段：`ctx` 是这类记录的用途，`user_id` 是自己的账号 ID，`room_id` 是记录所在房间的编号。所以记录挪不到别的房间或别的账号下，也不能当作别的用途读。
4. 明文是记录对象的规范 JSON，UTF-8 编码。记录必须是对象，`room_id` 是它所在的房间，并且在规范 JSON 的限制之内，否则不封装。
5. 结果写成 JSON 对象，字段不能多也不能少：

| 字段 | 内容 |
| --- | --- |
| `v` | 1 |
| `format` | 固定为 `usir-sealed-v1` |
| `kid` | 密钥编号，8 字节，不带填充的 base64url，11 个字符 |
| `nonce` | 24 字节的随机数，不带填充的 base64url，32 个字符 |
| `ciphertext` | 密文连同末尾 16 字节的认证标签，不带填充的 base64url |

## 解封

按下表的顺序检查，第一项不通过的原因码就是结果。读不到分三种，C2 的 `unseal` 答对应的 `Unsealed`，调用方按最后一列处理：

| 顺序 | 检查 | 不通过时 | `Unsealed` | 调用方 |
| --- | --- | --- | --- | --- |
| 1 | 是 JSON 对象，而且在规范 JSON 的限制之内 | `malformed` | `Unreadable` | 当作没有记录，可以改写 |
| 2 | `v` 不是大于 1 的整数，`format` 也不是 `usir-sealed-v` 开头的别的格式 | `newer_format` | `NewerFormat` | 同账号另一台设备上更新的 App 写的：当作没有记录，绝不改写 |
| 3 | 字段不多不少；`v` 是 1；`format` 是 `usir-sealed-v1`；`kid`、`nonce`、`ciphertext` 是字符串 | `malformed` | `Unreadable` | 可以改写 |
| 4 | `kid` 是严格的 base64url（不带 `=`，不用 `+` 和 `/`，没用到的位是 0），解码成 8 字节 | `bad_encoding` | `Unreadable` | 可以改写 |
| 5 | `kid` 是所用的记录密钥的密钥编号 | `other_record_key` | `Unreadable` 或 `OtherRecordKey`，见表后 | 见表后 |
| 6 | `nonce` 严格解码成 24 字节，`ciphertext` 严格解码成至少 16 字节 | `bad_encoding` | `Unreadable` | 可以改写 |
| 7 | 用本机算出的附加数据（用途、自己的账号 ID、记录所在的房间）解密，通过认证 | `bad_tag` | `Unreadable` | 被改动，或者换了房间、账号、用途：可以改写 |
| 8 | 明文是 UTF-8 的 JSON 对象，在规范 JSON 的限制之内，而且就是它自己的规范形式 | `not_canonical` | `Unreadable` | 可以改写 |
| 9 | 记录的 `room_id` 与记录所在的房间相同 | `room_mismatch` | `Unreadable` | 可以改写 |

第 1 步和身份声明的规则一样（[identity.md](identity.md) 的“对象的通用规则”）：读的是 JSON 原文时，先按 [signing.md](signing.md) 严格解析。解析不通过，或者封装对象超出规范 JSON 的限制（小数，包括 `1.0` 和 `2.0`；超出 ±(2^53−1) 的整数；落单的代理项；嵌套超过 128 层），都是第 1 步的 `malformed`，不是更新的格式。重复的键只有拿到原文时才查得到；经 Matrix SDK 取到的账号数据已经解析过（重复的键通常是后一个覆盖前一个），查其余几条。所以以后的版本也要在这些限制之内，否则旧版本的 App 当作读不到、可以改写。

第 5 步不通过分两种，看所用的那把记录密钥从哪里来：

- 用的是账号现在的秘密存储里的那把：记录是更换或重置记录密钥之前留下的，或者是从别的账号挪来的，谁也读不了。`unseal` 答 `Unreadable`，可以改写。所以重置秘密存储、旧的那把也丢了之后，留下的旧记录会被改写，不会一直占着位置。
- 用的是存档里的那把（本机打不开账号现在的秘密存储）：它可能已经旧了，比如别的设备更换了身份密钥或者重置了秘密存储。`unseal` 答 `OtherRecordKey`：当作没有记录，绝不用这把改写。所以手里是旧密钥的设备不会盖掉用新密钥写的记录。

“当作没有记录”只是说这份登记不能用，不是说第一次见到对方：已有历史的私聊读不到对方记录时（上表的三种 `Unsealed`，以及答 `USIR_SECURITY_NO_RECORD_KEY` 时），核对的结论再好也先问用户，见 [identity.md](identity.md) 的“对方记录”。

第 2 步和第 5 步的结果服务器也造得出来，让设备打不开秘密存储、或者给它看从前的秘密存储也一样，但都只能让记录读不到、不被改写，或者被这台设备按自己知道的重新写一份，和删掉记录一样，没有多给它什么。封装对象里写重复的键也一样：经 SDK 读到的是哪一个，服务器本来就可以只写那一个。

## 用途

| `ctx` | 记录 | 定义方 |
| --- | --- | --- |
| `usir:dm-peer:v1` | 私聊的对方记录 `org.usir.dm.peer` | WP5 |

用途的值和签名共用 [signing.md](signing.md) 里的登记表，新的用途在那里登记。

## 示例和测试向量

[`sealed-record.schema.json`](sealed-record.schema.json) 和 `org.usir.dm.peer` 的示例用的记录密钥是字节 0 到 31，随机数是字节 0 到 23，自己的账号是 `@uaaaaaaaaaaaaaaaa:hs1.usir.test`。这些值只用于示例，真实的记录不能这样取。

测试向量在 `contracts/testvectors/sealed/sealed.json`：`derive` 是记录密钥派生出的加密密钥和密钥编号；`seal` 是给定随机数时封装的结果；`open` 是解封的结果和原因码，包括每一步的反例、被改动的密文、换了房间、账号、用途和记录密钥的情形。`texts` 是按 JSON 原文解封的情形：带空白的原文、`v` 是小数或者超出范围的整数、重复的键、落单的代理项、不是 JSON。参考实现是 `tools/testvectors/wp4/sealed_ref.py`，不依赖它的复核在 `tools/tests/test_testvectors_wp4.py`。

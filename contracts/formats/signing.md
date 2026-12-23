# 签名的通用做法

U社 自己签名的对象都是 JSON 对象，用同一种做法签名和核对：身份声明、更换密钥的声明和持有证明、密钥登录和二次验证的签名、安卓版本清单、服务器版本清单、目录的身份断言。

## 规范 JSON

规范化的规则与 Matrix 相同（Matrix 规范附录的 Canonical JSON）：UTF-8 编码，没有多余的空白，对象的键按 Unicode 码位排序，字符串里非 ASCII 的字符直接写成 UTF-8，只转义引号、反斜杠和 U+0020 以下的控制字符，有两字符转义的控制字符（`\b` `\f` `\n` `\r` `\t`）用它，其余写成小写十六进制的 `\u00XX`。

另有五条限制，签名方和核对方都要执行。前两条本来就是 Matrix 规范 JSON 的规则（Matrix 规范 v1.18 的附录），后三条是 U社 另加的：

- 不允许小数，包括 `1.0` 和指数写法 `1e2`。需要小数的值写成整数或字符串。
- 整数在 ±(2^53−1) 以内。`-0` 就是整数 0。
- 同一个对象里不允许重复的键。核对方解析收到的 JSON 时遇到重复的键直接拒绝。键里有落单的代理项时，按原样的码位比较是否重复，不先换成替换字符。
- 字符串（包括键）必须是合法的 Unicode，不允许单独的代理项。
- 对象和数组最多嵌套 128 层，最外层的对象或数组算第 1 层。更深的按不是 JSON 处理（测试向量的原因码 `invalid_json`）。

重复的键只有拿到 JSON 原文时才查得到：读请求体、文件和二维码的一方必须查；经 Matrix SDK 或 Synapse 拿到的对象已经被解析过一遍（重复的键在那里通常是后一个覆盖前一个），只能查其余四条。所以凡是要核对签名的对象，能拿到原文的地方都按原文核对。

注意排序按码位而不是 UTF-16 码元。JavaScript 默认的字符串比较是按 UTF-16 码元的，键里有 U+FFFF 以上的字符时会排错，测试向量 `signing/canonical-json.json` 的 `key-order-code-points` 专门测这一点。

## 签名

被签名的对象带两个固定字段：

| 字段 | 内容 |
| --- | --- |
| `ctx` | 字符串，表明这个签名的用途，取值见下面的登记表 |
| `sig` | Ed25519 签名，64 字节，不带填充的 base64url |

签名的输入是去掉 `sig` 字段之后整个对象的规范 JSON 的 UTF-8 字节，用途字段 `ctx` 在输入之内。签名方生成对象时如果已经有 `sig` 字段，忽略并替换它。

核对方按顺序检查，任何一步不通过就拒绝：

1. `ctx` 等于本处期望的用途。不同用途的签名因此不能互相冒用。
2. `sig` 是 86 个字符的 base64url，不带填充，不用标准 base64 的 `+` 和 `/`。
3. 去掉 `sig` 后能按上面的规则规范化。
4. Ed25519 严格核对，三条都要满足：
   - S 小于群阶 L。
   - 公钥 A 和签名前 32 字节的 R 都不是小阶点，即乘以 8 得到单位元的那 8 个点。y 坐标写成不小于 p 的非规范编码时，表示的点也照此判断。
   - 核对的等式是 [S]B = R + [k]A，不乘余因子 8，其中 k 是 SHA-512(R ‖ A ‖ 消息) 按小端序得到的整数模 L。

   这就是 libsodium 的 `crypto_sign_verify_detached` 和 ed25519-dalek 的 `verify_strict` 的做法；dalek 的 `verify` 和其他宽松的核对方法不符合要求。OpenSSL 的 Ed25519（Python 的 `cryptography` 也用它）不查第二条，会接受测试向量里的 `small-order-key` 和 `small-order-r`，在它上面实现的核对要自己先拒绝小阶的 A 和 R。服务器模块直接用 PyNaCl（libsodium）最省事，Synapse 经 signedjson 本来就依赖它。换用别的库时以测试向量为准：`non-canonical-s`、`small-order-key` 和 `small-order-r` 必须全部被拒绝。

公钥一律写成 32 字节的不带填充的 base64url。签名用的密钥是哪一把、怎样得到，由各个对象自己的格式规定。

对象的格式可以规定第二个签名字段，比如身份声明的 `master_sig`（[identity.md](identity.md)）。它的输入是去掉 `sig` 和这个字段之后的规范 JSON，编码和严格核对与 `sig` 相同。它先签，`sig` 后签，所以 `sig` 的输入里有它。

## `ctx` 的登记表

新的用途在这里登记一行，值的写法是 `usir:<用途>:v<版本>`。用途的含义改变时升版本，不复用旧值。加密记录（[sealed-record.md](sealed-record.md)）的附加数据也用这张表里的值。

| `ctx` | 对象 | 定义方 |
| --- | --- | --- |
| `usir:identity-declaration:v1` | 身份声明，见 [identity.md](identity.md) | WP4 |
| `usir:key-rotation:v1` | 更换密钥的声明，见 [identity.md](identity.md) | WP4 |
| `usir:key-rotation-proof:v1` | 更换密钥时新密钥的持有证明，见 [identity.md](identity.md) | WP4 |
| `usir:key-login:v1` | 密钥登录对挑战的签名，见 [identity.md](identity.md) | WP4 |
| `usir:key-reauth:v1` | 二次验证时对 `reauth_id` 和用途的签名，见 [identity.md](identity.md) | WP4 |
| `usir:migration:v1` | 面对面迁移时两台手机互相认出来的第一帧，常规账号的由设备自己的 Ed25519 密钥签，见 [wp4-migration.md](../../docs/protocol/wp4-migration.md) | WP4 |
| `usir:android-release:v1` | 安卓版本清单，见 [android-release.md](android-release.md) | WP9 |
| `usir:release-key-rotation:v1` | 安卓发布密钥的更换，见 [android-release.md](android-release.md) | WP9 |
| `usir:server-release:v1` | 服务器版本清单，见 [server-release.md](server-release.md) | WP1 |
| `usir:server-release-keys:v1` | 服务器发布密钥的更换，见 [server-release.md](server-release.md) | WP1 |
| `usir:directory-assertion:v1` | 官方服务器签给治理后台、用于登录目录管理接口的身份断言 | WP10 |
| `usir:dm-peer:v1` | 私聊的对方记录，加密记录的附加数据，不是签名，见 [sealed-record.md](sealed-record.md) | WP5 |
| `usir:test:v1` | 只用于测试向量 | WP0 |

测试向量 `signing/ed25519.json` 用 RFC 8032 第 7.1 节公开的两把测试密钥，包括正确的签名，以及换了用途、改了字段、编码不对、S 不规范、小阶公钥和小阶 R 这些应当拒绝的情况。小阶 R 的签名只有持有私钥的人造得出来，不算伪造；要拒绝它，是为了让所有核对方的结论一致：同一份身份声明或更换链，不能出现服务器接受而联系人的 App 拒绝，或者反过来。

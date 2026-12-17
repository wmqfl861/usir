# 密钥身份

密钥身份的账号没有邮箱、手机号或第三方账号，靠一把 Ed25519 身份密钥证明自己。这一页规定种子和助记词、密钥推导、身份声明、更换密钥的声明和更换链、密钥登录的签名。签名一律按 [signing.md](signing.md) 的做法。测试向量在 `contracts/testvectors/identity/`，见文末。

文中的公钥一律是 32 字节的不带填充的 base64url，解码要严格：不带 `=`，不用标准 base64 的 `+` 和 `/`，解码后再编码必须得到原文。

## 种子和助记词

种子是 16 字节的安全随机数，取自操作系统的安全随机数源。助记词只在 App 里显示和输入，不经过任何服务器。

助记词按 BIP-39 把种子的 128 位编码成 12 个词：种子后面接上 SHA-256(种子) 的前 4 位作为校验，共 132 位，从最高位起每 11 位是一个序号，按序号在词表里取词。U社 只用 BIP-39 的这一步编码，不用 BIP-39 由助记词再算出 512 位种子的那一步（PBKDF2 和口令）：下面的推导直接从这 16 字节的种子开始。

词表用 BIP-39 的英文和简体中文两套，放在 [bip39/](bip39/)：

| 文件 | 语言 | SHA-256 |
| --- | --- | --- |
| `bip39/english.txt` | 英文 | `2f5eed53a4727b4bf8880d8f3f199efc90e58503646d9ff8eff3a2ed3b24dbda` |
| `bip39/chinese_simplified.txt` | 简体中文 | `5c5942792bd8340cb8b27cd592f1015edf56a8c5b26276ee18a482428e7c5726` |

两份文件取自 BIP-39 的参考实现 python-mnemonic 0.21（MIT 许可证，BIP-39 规范本身也是 MIT），并与 Rust 的 bip39 2.2.0 逐词核对过。原项目的许可声明放在 [bip39/LICENSE](bip39/LICENSE)，核心库把词表编进了程序，App 列出第三方许可时要带上它。每行一个词，共 2048 行，行尾是 LF。各端直接读这两个文件，或者用按上面的哈希核对过的副本，不手抄词表。

显示时英文词之间隔一个空格。中文的每个词是一个汉字，显示时也用空格隔开。

读入用户输入的助记词：

1. 先做 Unicode 的 NFKC 规范化，全角字母和全角空格因此变成 ASCII；
2. 按 Unicode 的 White_Space 字符分段（包括全角空格 U+3000），段与段之间可以有任意多个；
3. 只有 ASCII 字符的一段是一个词，其中的大写字母转成小写；有非 ASCII 字符的一段按字符拆开，每个字符是一个词，所以中文的词之间可以不留空格；
4. 不是正好 12 个词：`wrong_word_count`；
5. 第一个词决定用哪张词表（ASCII 是英文，否则是简体中文），有词不在这张表里：`unknown_word`。只认整词，不认前缀；
6. 校验位对不上：`bad_checksum`。

## 密钥推导

用 HKDF-SHA256（RFC 5869）从种子推导两样东西。盐为空（零长度，按 RFC 5869 等同于 32 个零字节），`info` 是标签的 ASCII 字节，输出 32 字节：

| 标签 | 结果 |
| --- | --- |
| `usir:identity:v1` | Ed25519 身份密钥的私钥，就是 RFC 8032 的 32 字节私钥，由它得到身份公钥 |
| `usir:recovery:v1` | Matrix 密钥存储的口令：这 32 字节写成不带填充的 base64url，共 43 个 ASCII 字符 |

口令交给 Matrix SDK 作为密钥存储的口令（passphrase），SDK 按 Matrix 规范用存在账号数据里的盐和迭代次数算出密钥存储的密钥。所以只凭助记词就能取回密钥备份，不需要别的输入。

第一把身份密钥就是根密钥，它的公钥决定账号 ID（见 [account-id.md](account-id.md)）。更换密钥时生成新的种子和助记词，新种子推导出的身份密钥成为当前密钥，根公钥和账号 ID 不变；App 同时把密钥存储的口令换成新种子推导出的口令，旧助记词从此既不能登录，也取不回密钥备份。

## 身份声明

身份声明把身份公钥和这个账号的 Matrix 交叉签名主公钥绑在一起，由当前的身份密钥签名，`ctx` 是 `usir:identity-declaration:v1`。结构见 [identity-declaration.schema.json](identity-declaration.schema.json)。

| 字段 | 内容 |
| --- | --- |
| `v` | 1 |
| `root_key` | 根公钥 |
| `current_key` | 当前公钥。没有更换过时等于 `root_key` |
| `chain` | 更换链：从根公钥开始的全部更换声明，按先后排列，最多 64 份。没有更换过时是空数组 |
| `user_id` | 账号 ID，必须是密钥身份的账号 ID |
| `cross_signing_master_key` | Matrix 交叉签名主公钥，32 字节，不带填充的 base64url |
| `ts` | 生成时间，毫秒，0 到 2^53−1 的整数。只用于显示，同一个根 ID 的几份声明谁新谁旧按更换链判断 |

声明只有这些字段加上 `ctx` 和 `sig`，不能多也不能少。

交叉签名建好之后才生成和发布，放在账号公开资料的 `org.usir.identity` 字段里（C4）。注册时不提交。

联系人的 App 核对四点，都不依赖服务器诚实：

1. `user_id` 里的 32 个字符等于按 `root_key` 算出的值；
2. 更换链首尾相接：第一份的 `prev_key` 是 `root_key`，每一份的 `prev_key` 是上一份的 `new_key`，最后一份的 `new_key` 是 `current_key`，每一份的签名都由它的 `prev_key` 核对通过；
3. 声明的签名用 `current_key` 核对通过；
4. `cross_signing_master_key` 与对方实际使用的交叉签名主密钥一致。

核对的输入有三样：声明本身、从哪个账号的资料里取到它（期望的账号 ID），以及这个账号实际使用的交叉签名主公钥。Matrix 把公钥写成不带填充的标准 base64，比较之前都换成字节。按下表的顺序检查，第一项不通过的原因码就是结果：

| 顺序 | 检查 | 不通过时 |
| --- | --- | --- |
| 1 | 是 JSON 对象 | `malformed` |
| 2 | `ctx` 是 `usir:identity-declaration:v1` | `wrong_ctx` |
| 3 | 字段不多不少；`v` 是 1；`root_key`、`current_key`、`cross_signing_master_key` 能解码成 32 字节；`user_id` 是密钥身份的账号 ID（[account-id.md](account-id.md)）；`ts` 合法；`sig` 是字符串；`chain` 是数组 | `malformed` |
| 4 | `chain` 不超过 64 份 | `chain_too_long` |
| 5 | `chain` 的每一份都符合下一节的结构：字段不多不少，`v` 是 1，`ctx` 是字符串，两把公钥合法且不相同，`ts` 合法，`sig` 是字符串 | `malformed` |
| 6 | `sig` 是 86 个字符的 base64url，解码成 64 字节 | `bad_sig_encoding` |
| 7 | `user_id` 就是期望的账号 ID | `user_id_mismatch` |
| 8 | `user_id` 的 32 个字符等于按 `root_key` 算出的值 | `root_key_mismatch` |
| 9 | 从 `root_key` 开始逐份核对更换链。每一份：`prev_key` 是前一把密钥（第一份是 `root_key`），否则 `chain_broken`；`new_key` 不是链上已经出现过的密钥，否则 `chain_repeats_key`；签名由 `prev_key` 按 `usir:key-rotation:v1` 核对通过，否则 `chain_bad_signature` | 见左 |
| 10 | 链上最后一把密钥（没有更换过时是 `root_key`）等于 `current_key` | `chain_broken` |
| 11 | 声明的签名由 `current_key` 核对通过 | `bad_signature` |
| 12 | `cross_signing_master_key` 等于期望的交叉签名主公钥 | `master_key_mismatch` |

结果不是 `valid` 时，App 不把这份声明当作本人的，并按原因显示。

三份 JSON Schema（声明、更换声明、登录签名）写的是结构，可以先拿来筛一遍：通过了 Schema 不等于有效；Schema 不收的一定无效，但原因码仍按上表的顺序判断，比如更换链里 `ctx` 不对的一份，Schema 不收，原因码是 `chain_bad_signature`。Schema 写不出两个字段不相同，`prev_key` 和 `new_key` 相同要另外检查。

## 更换密钥的声明

由上一把密钥签名，`ctx` 是 `usir:key-rotation:v1`，结构见 [key-rotation.schema.json](key-rotation.schema.json)：`v`、`prev_key`、`new_key`、`ts`、`sig`，不能多也不能少。`v` 是 1，`prev_key` 和 `new_key` 是不同的两把公钥。`ts` 是生成时间，只用于显示：更换的先后由链的顺序决定，核对时不看 `ts`。声明不绑定服务器，换服务器之后联系人仍然可以顺着链核对。

单独收到一份更换声明时（比如服务器的 `POST /_usir/client/v1/auth/key/rotate`，或者发给私聊对象的 `org.usir.identity.rotated`），按顺序检查：是 JSON 对象（`malformed`）；`ctx` 对（`wrong_ctx`）；结构如上（`malformed`）；`sig` 的编码（`bad_sig_encoding`）；签名由 `prev_key` 核对通过（`bad_signature`）。

## 更换链的记忆

联系人的 App 为每个根 ID（账号 ID 里的 32 个字符）记住见过的最长的一条链，只认链上最末的那把密钥。一份核对通过的声明，取它的链：`root_key`，接着依次是每一份的 `new_key`。和记住的链比较：

| 结果 | 条件 | App 的做法 |
| --- | --- | --- |
| `new` | 这个根 ID 还没有记录 | 记下这条链 |
| `same` | 和记住的链相同 | 照常 |
| `extended` | 记住的链是它开头的一段 | 对方更换了密钥：记下这条更长的链，提示用户 |
| `shorter` | 它是记住的链开头的一段 | 显示警告，不当作本人 |
| `forked` | 两条链谁也不是谁开头的一段 | 显示警告，不当作本人 |

所以由链上较早的密钥签出的声明（`shorter`）、和已知的链分叉的声明（`forked`），一律显示警告，不当作本人。

根 ID 在所有服务器上都相同，所以记录按根 ID，不按完整的账号 ID。同一个根 ID 出现在另一台服务器上时，结果是 `same` 或 `extended` 才当作本人换了服务器。有人拿已经换掉的旧根密钥在别的服务器上注册，得到的声明比记住的链短，结果是 `shorter`，同样显示警告。

## 密钥登录的签名

`POST /_usir/client/v1/auth/key/verify` 提交的签名对象，由身份密钥签名，`ctx` 是 `usir:key-login:v1`，结构见 [key-login.schema.json](key-login.schema.json)：`v`、`server_name`、`challenge`（服务器下发的 32 字节随机数）、`ts`、`sig`，不能多也不能少，`v` 是 1。注册时用根密钥签，登录时用当前密钥签。签名绑定服务器名，对一台服务器的应答不能拿到另一台重放。

服务器按顺序检查，任何一项不通过都答 `USIR_AUTH_KEY_SIGNATURE_INVALID`。测试向量给出更细的原因码，只供测试比对：

1. 是 JSON 对象（`malformed`），`ctx` 对（`wrong_ctx`）；
2. 字段不多不少，`v` 是 1，`server_name` 是字符串，`challenge` 能解码成 32 字节，`ts` 合法，`sig` 是字符串（`malformed`）；
3. `sig` 的编码（`bad_sig_encoding`）；用这个账号的当前密钥（注册时是根密钥）核对签名（`bad_signature`）；
4. `server_name` 是自己（`wrong_server`）；
5. `challenge` 是自己下发的（`wrong_challenge`），而且没有用过；
6. `ts` 与服务器的时间相差不超过 10 分钟，正好 10 分钟仍然接受（`ts_out_of_range`）。

二次验证（`POST /_usir/client/v1/auth/reauth/verify`）用同一种签名对象，`challenge` 换成服务器给的 `reauth_id`。登录的挑战和 `reauth_id` 不能互换，由服务器分开保存来保证。

注册时提交根公钥和对挑战的签名，不提交身份声明。

## 测试向量

| 文件 | 内容 |
| --- | --- |
| `identity/mnemonic.json` | 种子和英文、中文助记词的互换；读入助记词的各种写法和三种错误 |
| `identity/derive.json` | 每份种子推导出的私钥、公钥、账号 ID 和密钥存储的口令，附 HKDF 的中间值 |
| `identity/declarations.json` | 身份声明的核对：有效的、每个字段改动后的、更换链的各种错误；单独的更换声明；链的比较 |
| `identity/chain-limit.json` | 64 份更换声明的链通过，65 份的不通过 |
| `identity/key-login.json` | 登录和二次验证的签名，以及各种应当拒绝的情况 |

参考实现是 `tools/testvectors/wp4/identity_ref.py`，不依赖它的复核在 `tools/tests/test_testvectors_wp4.py`。向量里的种子都是公开的测试值，不能用于任何真实的用途。

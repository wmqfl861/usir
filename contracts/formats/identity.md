# 密钥身份

密钥身份的账号没有邮箱、手机号或第三方账号，靠一把 Ed25519 身份密钥证明自己。这一页规定种子和助记词、密钥推导、身份声明、更换密钥的声明和更换链、更换密钥的做法、联系人一侧的记忆、密钥登录和二次验证的签名，以及恢复。签名一律按 [signing.md](signing.md) 的做法。测试向量在 `contracts/testvectors/identity/`，见文末。威胁模型在 `docs/threat-models/wp4-identity.md`。

文中的公钥一律是 32 字节的不带填充的 base64url，解码要严格：不带 `=`，不用标准 base64 的 `+` 和 `/`，解码后再编码必须得到原文。

## 对象的通用规则

这一页的签名对象（身份声明、更换声明、持有证明、登录签名、二次验证签名）都按下面三条读：

- **解析**：核对的输入是 JSON 文本时，先按 [signing.md](signing.md) 严格解析。解析不通过，或者对象超出规范 JSON 的限制（小数，包括 `1.0`；超出 ±(2^53−1) 的整数；落单的代理项；嵌套超过 128 层），一律是检查顺序第 1 步的 `malformed`。重复的键只有拿到原文时才查得到：服务器模块读请求体、App 读密钥文件和备份时必须查；经 Matrix SDK 或 Synapse 取到的对象已经解析过，查其余几条。
- **版本**：`v` 是大于 1 的整数时，原因码是 `unsupported_version`，不是 `malformed`。App 据此提示用户把 App 更新到最新版，不把对方显示成冒充。`v` 是 0、负数或者不是整数时是 `malformed`。
- **字段**：每种对象的字段不能多也不能少。身份声明另有一个可有可无的扩展字段 `ext`，见下文。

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

1. 去掉看不见的格式字符：软连字符 U+00AD，零宽连接和方向标记 U+200C–U+200F，方向嵌入 U+202A–U+202E，U+2060–U+2064，方向隔离 U+2066–U+2069，字节序标记 U+FEFF。零宽空格 U+200B 不去掉，下面当作空白；
2. 做 Unicode 的 NFKC 规范化，全角字母和全角空格因此变成 ASCII；
3. 按 Unicode 的 White_Space 字符和 U+200B 分段（包括全角空格 U+3000），段与段之间可以有任意多个；
4. 只有 ASCII 字符的一段是一个词，其中的大写字母转成小写；有非 ASCII 字符的一段按字符拆开，每个字符是一个词，所以中文的词之间可以不留空格；
5. 不是正好 12 个词：`wrong_word_count`；
6. 第一个词决定用哪张词表（ASCII 是英文，否则是简体中文），有词不在这张表里：`unknown_word`。只认整词，不认前缀；
7. 校验位对不上：`bad_checksum`。

英文的 12 个词和加密货币钱包的助记词看起来一样，误输钱包的助记词通常是 `bad_checksum`，校验位碰巧对上时是一个新的种子：所以恢复时找不到账号也不自动注册（见“恢复”）。

## 密钥推导

用 HKDF-SHA256（RFC 5869）从种子推导两样东西。盐为空（零长度，按 RFC 5869 等同于 32 个零字节），`info` 是标签的 ASCII 字节，输出 32 字节：

| 标签 | 结果 |
| --- | --- |
| `usir:identity:v1` | Ed25519 身份密钥的私钥，就是 RFC 8032 的 32 字节私钥，由它得到身份公钥 |
| `usir:recovery:v1` | Matrix 密钥存储的口令：这 32 字节写成不带填充的 base64url，共 43 个 ASCII 字符 |

口令交给 Matrix SDK 作为密钥存储的口令（passphrase），SDK 按 Matrix 规范用存在账号数据里的盐和迭代次数算出密钥存储的密钥。所以只凭助记词就能取回密钥备份，不需要别的输入。口令的算法和迭代次数是 App 设置密钥存储时用的固定值；恢复时账号数据里的不是这个值就中止，免得服务器拿极大的迭代次数拖住恢复。

第一把身份密钥就是根密钥，它的公钥决定账号 ID（见 [account-id.md](account-id.md)）。更换密钥时生成新的种子和助记词，新种子推导出的身份密钥成为当前密钥，根公钥和账号 ID 不变。换口令只是给密钥存储里的秘密换一层包装，所以更换密钥时把种子保护的东西一起换掉，见“更换密钥的做法”。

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
| `ts` | 生成时间，毫秒，0 到 2^53−1 的整数。链相同的两份声明按它分新旧（见“更换链的记忆”），所以每次发布新声明时，`ts` 取当前时间，但必须大于这个账号资料里现有那份声明的 `ts` |
| `ext` | 可有可无。扩展字段，JSON 对象，和别的字段一样在签名之内。这一版没有定义任何键：写的一方不写它，读的一方不认识的键一律忽略。以后的版本在这里登记新的键 |

声明只有这些字段加上 `ctx` 和 `sig`，不能多也不能少（`ext` 可有可无）。

交叉签名建好之后才生成和发布，放在账号公开资料的 `org.usir.identity` 字段里（C4）；重置交叉签名之后重新发布。注册时不提交。

联系人的 App 核对四点，都不依赖服务器诚实：

1. `user_id` 里的 32 个字符等于按 `root_key` 算出的值；
2. 更换链首尾相接：第一份的 `prev_key` 是 `root_key`，每一份的 `prev_key` 是上一份的 `new_key`，最后一份的 `new_key` 是 `current_key`，每一份的签名都由它的 `prev_key` 核对通过；
3. 声明的签名用 `current_key` 核对通过；
4. `cross_signing_master_key` 与对方实际使用的交叉签名主密钥一致。

核对的输入有三样：声明本身、从哪个账号的资料里取到它（期望的账号 ID），以及这个账号实际使用的交叉签名主公钥。Matrix 把公钥写成不带填充的标准 base64，比较之前都换成字节。按下表的顺序检查，第一项不通过的原因码就是结果：

| 顺序 | 检查 | 不通过时 |
| --- | --- | --- |
| 1 | 是 JSON 对象，而且在规范 JSON 的限制之内（见“对象的通用规则”） | `malformed` |
| 2 | `ctx` 是 `usir:identity-declaration:v1` | `wrong_ctx` |
| 3 | `v` 不是大于 1 的整数 | `unsupported_version` |
| 4 | 字段不多不少（`ext` 可有可无）；`v` 是 1；`root_key`、`current_key`、`cross_signing_master_key` 能解码成 32 字节；`user_id` 是密钥身份的账号 ID（[account-id.md](account-id.md)）；`ts` 合法；`sig` 是字符串；`chain` 是数组；`ext` 有的话是对象 | `malformed` |
| 5 | `chain` 不超过 64 份 | `chain_too_long` |
| 6 | `chain` 从第一份起逐份：是对象，否则 `malformed`；`v` 是大于 1 的整数时 `unsupported_version`；符合下一节的结构（字段不多不少，`v` 是 1，`ctx` 是字符串，两把公钥合法且不相同，`ts` 合法，`sig` 是字符串），否则 `malformed` | 见左 |
| 7 | `sig` 是 86 个字符的 base64url，解码成 64 字节 | `bad_sig_encoding` |
| 8 | `user_id` 就是期望的账号 ID | `user_id_mismatch` |
| 9 | `user_id` 的 32 个字符等于按 `root_key` 算出的值 | `root_key_mismatch` |
| 10 | 从 `root_key` 开始逐份核对更换链。每一份：`prev_key` 是前一把密钥（第一份是 `root_key`），否则 `chain_broken`；`new_key` 不是链上已经出现过的密钥，否则 `chain_repeats_key`；签名由 `prev_key` 按 `usir:key-rotation:v1` 核对通过，否则 `chain_bad_signature` | 见左 |
| 11 | 链上最后一把密钥（没有更换过时是 `root_key`）等于 `current_key` | `chain_broken` |
| 12 | 声明的签名由 `current_key` 核对通过 | `bad_signature` |
| 13 | `cross_signing_master_key` 等于期望的交叉签名主公钥 | `master_key_mismatch` |

结果不是 `valid` 时，App 不把这份声明当作本人的，并按原因显示；`unsupported_version` 显示为“请更新 App”。

五份 JSON Schema（声明、更换声明、持有证明、登录签名、二次验证签名）写的是结构，可以先拿来筛一遍：通过了 Schema 不等于有效；Schema 不收的一定无效，但原因码仍按上表的顺序判断，比如更换链里 `ctx` 不对的一份，Schema 不收，原因码是 `chain_bad_signature`；`v` 是 2 的声明 Schema 不收，原因码是 `unsupported_version`。Schema 写不出两个字段不相同，`prev_key` 和 `new_key` 相同要另外检查。

## 没有声明的密钥身份

声明放在服务器保管的公开资料里，服务器可以不给，再换上自己的交叉签名主公钥。所以对 `@k` 账号：

- 它的交叉签名身份只有被一份有效的声明绑定、而且下面“更换链的记忆”的比较通过时，才算按账号 ID 核对过；
- 资料里没有声明是单独的一种状态（“没有绑定”）。界面上和已绑定的看得出区别，不当作按账号 ID 核对过，也不像常规账号那样悄悄退回到第一次见到就信任；
- 这个根 ID 见过有效的声明，之后声明没了或者无效，一律警告；
- 用户链接和二维码带着 `@k` 账号 ID 和主公钥扫进来时，没有有效声明的不标为已核对（[links.md](links.md)）。

## 更换密钥的声明

由上一把密钥签名，`ctx` 是 `usir:key-rotation:v1`，结构见 [key-rotation.schema.json](key-rotation.schema.json)：`v`、`prev_key`、`new_key`、`ts`、`sig`，不能多也不能少。`v` 是 1，`prev_key` 和 `new_key` 是不同的两把公钥。`ts` 是生成时间，只用于显示：更换的先后由链的顺序决定，核对时不看 `ts`。链是公开的，所以生成时 `ts` 取 UTC 当天的零点，不透露更换的确切时间。声明不绑定服务器，换服务器之后联系人仍然可以顺着链核对。

单独收到一份更换声明时（比如私聊对象收到的 `org.usir.identity.rotated`，或者持有证明里的那一份），按顺序检查：是 JSON 对象，而且在规范 JSON 的限制之内（`malformed`）；`ctx` 对（`wrong_ctx`）；`v` 不是大于 1 的整数（`unsupported_version`）；结构如上（`malformed`）；`sig` 的编码（`bad_sig_encoding`）；签名由 `prev_key` 核对通过（`bad_signature`）。

## 更换密钥的做法

更换密钥是给“密钥可能已经泄露”用的。只换口令不够：交叉签名的私钥、密钥备份的解密密钥、记录密钥本身没有变，拿到旧种子又见过更换之前那份密钥存储密文的人仍然持有它们。所以 App 更换密钥时按顺序：

1. 生成新的种子，推导出新的身份密钥。用当前密钥签出更换声明，再用新密钥签出持有证明（下面），一起提交给服务器（C3 的 `POST /_usir/client/v1/auth/key/rotate`，WP1）。服务器接受之后，旧密钥不能再登录；
2. 把种子保护的东西一起换掉：重置交叉签名（得到新的主公钥），新建密钥备份的版本，换一把新的记录密钥并重新封装对方记录，把密钥存储的口令换成新种子推导出的口令，删掉旧口令下的密文条目；
3. 发布新的身份声明：新的链，新的主公钥；
4. 给私聊对象发更换通知（`org.usir.identity.rotated`）。

联系人看到的是链 `extended` 加上主公钥换了（`changed`），算同一次更换，按“对方更换了密钥”提示一次，用户确认之后一起接受（见“更换链的记忆”）。

旧种子从此既不能登录，也解不开之后的备份和记录；它在更换之前已经能解开的东西（旧版本的密钥备份、旧的记录）收不回来，见威胁模型。

链满 64 份之后不能再更换，只能新建一个密钥身份（新的账号 ID）。

### 持有证明

证明提交更换的人持有 `new_key`，`ctx` 是 `usir:key-rotation-proof:v1`，由 `new_key` 签名，结构见 [key-rotation-proof.schema.json](key-rotation-proof.schema.json)：

| 字段 | 内容 |
| --- | --- |
| `v` | 1 |
| `server_name` | 提交到的服务器的名字，规则同“密钥登录的签名” |
| `rotation` | 这次的更换声明，原样带着它自己的 `sig` |
| `ts` | 生成时间，毫秒，0 到 2^53−1 的整数 |

字段不能多也不能少。服务器按顺序检查：

1. 是 JSON 对象，而且在规范 JSON 的限制之内（`malformed`），`ctx` 对（`wrong_ctx`），`v` 不是大于 1 的整数（`unsupported_version`）；
2. 字段不多不少，`v` 是 1，`server_name` 是字符串，`rotation` 是对象，`ts` 合法，`sig` 是字符串（`malformed`）；
3. `rotation` 按上一节单独的更换声明检查，任何一项不通过都是 `bad_rotation`；
4. `sig` 的编码（`bad_sig_encoding`）；签名由 `rotation` 的 `new_key` 核对通过（`bad_signature`）；
5. `server_name` 是自己（`wrong_server`）；
6. `rotation` 的 `prev_key` 是这个账号现在的当前密钥（`wrong_prev_key`）；
7. `ts` 与服务器的时间相差不超过 10 分钟（`ts_out_of_range`）。

另外，服务器拒绝本服务器已经记录过的 `new_key`（任何账号的根密钥、当前密钥或者换掉的密钥），拒绝链上已经有 64 份的账号再更换，每把密钥只接受第一份更换声明。错误码由 C3 定（WP1）。测试向量只覆盖上面 7 步。

## 更换链的记忆

联系人的 App 为每个根 ID（账号 ID 里的 32 个字符）记住：

- 见过的最长的一条链，只认链上最末的那把密钥。一份核对通过的声明，它的链是 `root_key`，接着依次是每一份的 `new_key`；
- 这条链来自哪个账号（下面叫原账号）；
- 接受的交叉签名主公钥：第一次见到时声明绑定的那一把，之后只在用户确认时更换；
- 接受过的声明里最大的 `ts`，只算绑定接受的主公钥的声明。

根 ID 在所有服务器上都相同，所以记录按根 ID，不按完整的账号 ID。

一份核对通过的声明，先和记住的链比较：

| 结果 | 条件 | App 的做法 |
| --- | --- | --- |
| `new` | 这个根 ID 还没有记录 | 记下这条链、这个账号、主公钥和 `ts` |
| `same` | 和记住的链相同 | 照常 |
| `extended` | 记住的链是它开头的一段 | 对方更换了密钥：记下这条更长的链，提示用户 |
| `shorter` | 它是记住的链开头的一段 | 显示警告，不当作本人 |
| `forked` | 两条链谁也不是谁开头的一段 | 显示警告，不当作本人；并提醒用户，链分叉说明链上某把旧密钥已经泄露，记住的那一条也不一定就是本人 |

再看它绑定的主公钥（链是 `new`、`same` 或 `extended` 时）：

| 结果 | 条件 | App 的做法 |
| --- | --- | --- |
| `accepted` | 就是接受的主公钥，或者这个根 ID 还没有记录 | 照常，记下更大的 `ts` |
| `changed` | 不是接受的主公钥，而链是 `extended`，或者 `ts` 大于接受过的最大 `ts` | 请用户确认，确认之前按身份变了处理，不自动接受。确认之后记下这把主公钥和这份声明的 `ts` |
| `replayed` | 不是接受的主公钥，链是 `same`，而 `ts` 不大于接受过的最大 `ts` | 显示警告：一份旧的声明被重新拿了出来 |

链相同而主公钥变了，一律要用户确认，不自动接受。

只有原账号的声明才更新记录：同一个根 ID 出现在另一个账号上时（本人换了服务器，或者有人拿旧根密钥在别处注册），App：

1. 先重新取一次原账号的声明并核对，按上面的规则以原账号为准更新记录。原账号取不到时（比如服务器停了），记录不变，照下面判断，并告诉用户核对不了原账号；
2. 再核对这个账号的声明，和记录比较，但不更新记录：`shorter`、`forked` 显示警告；`same`、`extended` 也只是认出“可能是本人换了服务器”，请用户确认；
3. 用户确认之后，这个账号成为原账号，它的链、主公钥和 `ts` 成为记录。确认只是识别：不转移已核对的状态，也不改私聊的登记（对方记录）。

只从服务器恢复的 App 没有记忆，读出对方记录里的链末端和登记的主公钥（C4 `org.usir.dm.peer`）补进记录，原账号是这个私聊的对方。对方记录没有 `ts`，所以之后看到别的主公钥一律是 `changed`。

有人拿已经换掉的旧根密钥在别的服务器上注册，得到的声明比记住的链短，结果是 `shorter`，同样显示警告。旧密钥泄露、原服务器又不诚实，或者冒充者抢在本人之前更换，这些情形分辨不了，见威胁模型。

## 密钥登录的签名

`POST /_usir/client/v1/auth/key/verify` 提交的签名对象，由身份密钥签名，`ctx` 是 `usir:key-login:v1`，结构见 [key-login.schema.json](key-login.schema.json)：`v`、`server_name`、`challenge`（服务器下发的 32 字节随机数）、`ts`、`sig`，不能多也不能少，`v` 是 1。注册时用根密钥签，登录时用当前密钥签。签名绑定服务器名，对一台服务器的应答不能拿到另一台重放。

签名里的 `server_name` 由 App 自己确定，不取服务器自报的名字，否则一台别人运营的服务器自称是另一台，就能把签名转去登录那一台：

- 取用户选定或输入的服务器名，官方服务器取 App 里的常量。接口地址由这个名字经 Matrix 的服务器发现得到，连接时 TLS 校验的就是发现出的地址；
- 服务器名一律小写：App 把用户输入的转成小写，签名里写的和账号 ID 冒号后面的一段逐字节相同；
- C3 `server_info` 报的 `server_name` 只用来核对：和自己确定的不一致就中止，不签名，也不计算第三方登录的随机数（[oidc-nonce.md](oidc-nonce.md)）；
- 用户输入的是接口地址而不是服务器名时，先取 `server_info` 报的名字，对这个名字做一次服务器发现，结果必须指回正在用的地址，否则不签；
- 只签 App 自己经上面的地址从这台服务器取到的挑战。

服务器按顺序检查，任何一项不通过都答 `USIR_AUTH_KEY_SIGNATURE_INVALID`。测试向量给出更细的原因码，只供测试比对：

1. 是 JSON 对象，而且在规范 JSON 的限制之内（`malformed`），`ctx` 对（`wrong_ctx`），`v` 不是大于 1 的整数（`unsupported_version`）；
2. 字段不多不少，`v` 是 1，`server_name` 是字符串，`challenge` 能解码成 32 字节，`ts` 合法，`sig` 是字符串（`malformed`）；
3. `sig` 的编码（`bad_sig_encoding`）；用这个账号的当前密钥（注册时是根密钥）核对签名（`bad_signature`）；
4. `server_name` 是自己（`wrong_server`）；
5. `challenge` 是自己下发的（`wrong_challenge`），而且没有用过；
6. `ts` 与服务器的时间相差不超过 10 分钟，正好 10 分钟仍然接受（`ts_out_of_range`）。

本机时钟偏差太大时签名会因为第 6 步被拒。App 可以拿挑战应答里的 `expires_ts` 估计服务器的时间，偏差超过 10 分钟时先提示用户校准时间。

注册时提交根公钥和对挑战的签名，不提交身份声明。

## 二次验证的签名

用密钥确认注销账号、移除设备、重置加密身份这些收不回来的操作时，`POST /_usir/client/v1/auth/reauth/verify` 提交的签名对象。它和登录的签名分开：`ctx` 是 `usir:key-reauth:v1`，签名里带着这次确认的用途。结构见 [key-reauth.schema.json](key-reauth.schema.json)：

| 字段 | 内容 |
| --- | --- |
| `v` | 1 |
| `server_name` | 服务器名，规则同“密钥登录的签名” |
| `reauth_id` | `POST /_usir/client/v1/auth/reauth/start` 给的 `reauth_id`：32 字节的随机数，不带填充的 base64url |
| `purpose` | `reauth/start` 时的用途：`matrix_uia`（Matrix 的交互式认证，移除设备和重置交叉签名）或者 `deactivate`（注销账号）。以后的用途在 C3 里加，名字同样写进这里 |
| `ts` | 生成时间，毫秒，0 到 2^53−1 的整数 |

字段不能多也不能少。用当前密钥签。App 签名之前向用户说明这次确认的是什么（按 `purpose`），只签自己认得的用途。`reauth_id` 不是 App 自己从服务器取到的时候（比如扫网页上显示的二维码确认注销），还要显示服务器名，用户确认之后才签。

服务器按顺序检查，任何一项不通过都答 `USIR_AUTH_KEY_SIGNATURE_INVALID`：

1. 是 JSON 对象，而且在规范 JSON 的限制之内（`malformed`），`ctx` 对（`wrong_ctx`），`v` 不是大于 1 的整数（`unsupported_version`）；
2. 字段不多不少，`v` 是 1，`server_name` 是字符串，`reauth_id` 能解码成 32 字节，`purpose` 是字符串，`ts` 合法，`sig` 是字符串（`malformed`）；
3. `sig` 的编码（`bad_sig_encoding`）；用这个账号的当前密钥核对签名（`bad_signature`）；
4. `server_name` 是自己（`wrong_server`）；
5. `reauth_id` 是自己为这个账号发出的（`wrong_reauth_id`），而且没有用过、没有过期；
6. `purpose` 和 `reauth/start` 时的用途相同（`wrong_purpose`）；
7. `ts` 与服务器的时间相差不超过 10 分钟，正好 10 分钟仍然接受（`ts_out_of_range`）。

登录的签名和二次验证的签名互不通用：`ctx` 不同，拿一种当另一种提交，结果是 `wrong_ctx`。

## 恢复

- 凭助记词恢复时，App 用助记词推导出的密钥向服务器证明身份。更换过密钥的用户，这把密钥推导不出账号 ID，所以 `POST /_usir/client/v1/auth/key/verify` 不带 `user_id` 时，服务器先按这把公钥查它是哪个账号的当前密钥：查到就登录那个账号；是某个账号已经换掉的密钥，答 `USIR_AUTH_KEY_SUPERSEDED`（C3）；都查不到才算注册。
- App 在恢复的流程里永远不注册：找不到账号就告诉用户，请他核对助记词和服务器。
- 更换链存在本机，并写进密钥文件和备份（[key-file.md](key-file.md)、[backup.md](backup.md)）：原服务器不在了以后，只有带着链才能向别的服务器和联系人证明根 ID。

## 测试向量

| 文件 | 内容 |
| --- | --- |
| `identity/mnemonic.json` | 种子和英文、中文助记词的互换；读入助记词的各种写法（包括看不见的字符）和三种错误 |
| `identity/derive.json` | 每份种子推导出的私钥、公钥、账号 ID 和密钥存储的口令，附 HKDF 的中间值 |
| `identity/declarations.json` | 身份声明的核对：有效的、带扩展字段的、每个字段改动后的、版本更高的、更换链的各种错误；按 JSON 原文核对的情形（`texts`）；单独的更换声明；链的比较 |
| `identity/chain-limit.json` | 64 份更换声明的链通过，65 份的不通过 |
| `identity/key-login.json` | 登录的签名，以及各种应当拒绝的情况，包括按原文核对的情形 |
| `identity/key-reauth.json` | 二次验证的签名，以及各种应当拒绝的情况，包括拿登录签名来充数 |
| `identity/rotation-proof.json` | 更换密钥的持有证明 |

参考实现是 `tools/testvectors/wp4/identity_ref.py`，不依赖它的复核在 `tools/tests/test_testvectors_wp4.py`。向量里的种子都是公开的测试值，不能用于任何真实的用途。

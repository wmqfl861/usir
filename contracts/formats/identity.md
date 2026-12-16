# 密钥身份

密钥身份的账号没有邮箱、手机号或第三方账号，靠一把 Ed25519 身份密钥证明自己。这一页规定种子、推导、身份声明、更换链和密钥登录的签名。签名一律按 [signing.md](signing.md) 的做法。

## 种子和助记词

种子是 16 字节的安全随机数，按 BIP-39 编码成 12 个词。词表有英文和简体中文两套，用 BIP-39 官方仓库里的词表文件。助记词只在 App 里显示和输入，不经过任何服务器。

## 密钥推导

用 HKDF-SHA256 从种子推导两样东西：

| 标签 | 结果 |
| --- | --- |
| `usir:identity:v1` | Ed25519 身份密钥的 32 字节私钥种子 |
| `usir:recovery:v1` | Matrix 密钥存储的口令 |

待定方定：HKDF 的盐（建议为空）、标签放在 `info` 里、输出长度（建议 32 字节）、口令的编码。WP4 定下后补测试向量 `identity/derive.json`。

第一把身份密钥就是根密钥，它的公钥决定账号 ID（见 [account-id.md](account-id.md)）。更换密钥后生成新的种子和助记词，新种子推导出的身份密钥成为当前密钥，根公钥不变。

## 身份声明

身份声明把身份公钥和这个账号的 Matrix 交叉签名主公钥绑在一起，由当前的身份密钥签名，`ctx` 是 `usir:identity-declaration:v1`。结构见 [identity-declaration.schema.json](identity-declaration.schema.json)。

| 字段 | 内容 |
| --- | --- |
| `v` | 1 |
| `root_key` | 根公钥 |
| `current_key` | 当前公钥。没有更换过时等于 `root_key` |
| `chain` | 更换链：从根公钥开始的全部更换声明，按先后排列。没有更换过时是空数组 |
| `user_id` | 账号 ID |
| `cross_signing_master_key` | Matrix 交叉签名主公钥，32 字节，不带填充的 base64url |
| `ts` | 生成时间 |

交叉签名建好之后才生成和发布，放在账号公开资料的 `org.usir.identity` 字段里（C4）。注册时不提交。

联系人的 App 核对四点，都不依赖服务器诚实：

1. `user_id` 里的 32 个字符等于按 `root_key` 算出的值；
2. 更换链首尾相接：第一份的 `prev_key` 是 `root_key`，每一份的 `prev_key` 是上一份的 `new_key`，最后一份的 `new_key` 是 `current_key`，每一份的签名都由它的 `prev_key` 核对通过；
3. 声明的签名用 `current_key` 核对通过；
4. `cross_signing_master_key` 与对方实际使用的交叉签名主密钥一致。

## 更换密钥的声明

由上一把密钥签名，`ctx` 是 `usir:key-rotation:v1`，结构见 [key-rotation.schema.json](key-rotation.schema.json)：`v`、`prev_key`、`new_key`、`ts`、`sig`。声明不绑定服务器，换服务器之后联系人仍然可以顺着链核对。

更换链的核对规则：联系人的 App 为每个根 ID（账号 ID 里的 32 个字符）记住见过的最长的一条链，只认链上最末的那把密钥。由链上较早的密钥签出的声明、和已知的链分叉的声明、比已知的链短的声明，一律显示警告，不当作本人。

## 密钥登录的签名

`POST /_usir/client/v1/auth/key/verify` 提交的签名对象，由身份密钥签名，`ctx` 是 `usir:key-login:v1`，结构见 [key-login.schema.json](key-login.schema.json)：`v`、`server_name`、`challenge`（服务器下发的随机数）、`ts`、`sig`。签名绑定服务器名，对一台服务器的应答不能拿到另一台重放。服务器核对 `server_name` 是自己、`challenge` 是自己下发且没有用过的、`ts` 在允许的偏差之内。

注册时提交根公钥和对挑战的签名，不提交身份声明。

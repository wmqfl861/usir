# 测试向量

跨语言的约定用同一批样例对齐：Rust、Python 和网页端的测试读这里的文件，不各写各的预期值。定义方是 WP4，直连协议的样例（`p2p/`）归 WP5，举报证据的样例（`report/`）归 WP10，服务器版本清单的样例（`server-release/`）归 WP1，安卓版本清单的样例（`android-release/`）归 WP9，错误应答的样例（`errors/`）归 WP0。

| 文件 | 内容 | 格式说明 |
| --- | --- | --- |
| `account-id/regular.json` | 常规账号 ID 的生成和解析 | [account-id.md](../formats/account-id.md) |
| `account-id/key.json` | 密钥身份 ID 的推导和解析 | [account-id.md](../formats/account-id.md) |
| `signing/canonical-json.json` | 规范 JSON，包括应当拒绝的输入 | [signing.md](../formats/signing.md) |
| `signing/ed25519.json` | 签名和核对，包括应当拒绝的签名 | [signing.md](../formats/signing.md) |
| `identity/` | 密钥身份：助记词、密钥推导、身份声明和更换链、更换链的长度上限、更换密钥的持有证明、密钥登录的签名、二次验证的签名、读自己的更换链，八个文件逐个列在格式说明末尾的“测试向量”一节（WP4，#165、#250） | [identity.md](../formats/identity.md) |
| `oidc-nonce/nonce.json` | 第三方登录的随机数 | [oidc-nonce.md](../formats/oidc-nonce.md) |
| `oidc-nonce/reauth.json` | 第三方登录二次验证的随机数（WP4，#250） | [oidc-nonce.md](../formats/oidc-nonce.md) |
| `links/links.json` | 用户链接、社群链接、迁移二维码和第三方登录的回调：链接的写出和解析，包括应当拒绝的链接，见格式说明末尾的“测试向量”一节（WP4，#181） | [links.md](../formats/links.md) |
| `sealed/sealed.json` | 加密记录：记录密钥派生出的加密密钥和密钥编号、给定随机数时的封装、解封的结果和原因码，包括每一步的反例（WP4） | [sealed-record.md](../formats/sealed-record.md) |
| `sealed/record-key.json` | 记录密钥连同它属于的主公钥：秘密存储里的写法、读出来的结果和原因码，设备之间交接的消息哪些算数（WP4） | [sealed-record.md](../formats/sealed-record.md) |
| `backup/` | 备份文件：密码的规范化和派生（`password.json`）、文件头和分块（`file.json`）、tar 的写法（`tar.json`）、各项内容和读出来的结果（`body.json`），包括每一层应当拒绝的（WP4） | [backup.md](../formats/backup.md) |
| `migration/` | 两台手机面对面迁移时互相说什么：签过名的第一帧和核对的结果、原因码（`hello.json`），六位数字（`digits.json`），每一种帧的写法、读法和应当拒绝的（`frames.json`），图片和文件的名字（`files.json`）（WP4） | [wp4-migration.md](../../docs/protocol/wp4-migration.md) |
| `p2p/frames.json` | 直连协议控制通道的帧：proto3 JSON 的写法和字节互相对应，以及收的一方应当跳过的帧（WP5，#238） | [wp5-session.md](../../docs/protocol/wp5-session.md) |
| `p2p/handshake.json` | 直连协议的握手和之后每一帧的加密，包括两边绑定的内容不一致、被改过和重放的消息（WP5，#238） | [wp5-session.md](../../docs/protocol/wp5-session.md) |
| `report/megolm-evidence.json` | 举报端到端加密的消息：从会话的导出得出每条消息自己的密钥，以及服务器拿它核对自己那份密文的结果和原因词，包括应当拒绝的密钥（WP10） | [client-governance.yaml](../http/client-governance.yaml) 的 `MegolmEvidence` |
| `report/attachments.json` | 被举报的消息指着哪些文件：每个位置、每种写法，包括不算地址的（WP10） | [admin-governance.yaml](../http/admin-governance.yaml) 的 `viewMedia` |
| `server-release/manifest.json` | 服务器版本清单：签名的结果，信任某两把公钥的人读一份文件的结果，包括换过密钥和应当拒绝的（WP1） | [server-release.md](../formats/server-release.md) |
| `android-release/list.json` | 安卓版本清单：签名的结果，信任某一把公钥的 App 读一份文件的结果，包括换过一次和两次密钥、应当拒绝的（WP9） | [android-release.md](../formats/android-release.md) |
| `errors/callback.json` | 模块经 Synapse 回调拒绝请求时客户端收到的应答，服务器和核心库各有一个测试钉住它 | [errors/README.md](../errors/README.md) |

## 文件的写法

每个文件是一个 JSON 对象：`format` 固定为 `usir-testvectors-v1`，`name`、`spec`（对应的格式说明）、`description`，再加若干组样例。每个样例有 `id`。会成功的样例给出中间结果和最终结果；应当失败的样例给出 `error` 或 `result` 里的原因码，实现方至少要做到“该拒绝的拒绝”，原因码对得上更好。

## 生成和检查

第一批样例由 [`tools/testvectors/generate.py`](../../tools/testvectors/generate.py) 按参考实现 `usir_ref.py` 生成，不手改。CI 检查文件与生成结果一致：

```sh
python3 tools/testvectors/generate.py          # 改了样例清单或参考实现之后重新生成
python3 tools/testvectors/generate.py --check
```

已有样例的预期值变了，就是格式发生了不兼容的改动，按约定的变更流程处理。签名用的密钥是 RFC 8032 第 7.1 节公开的测试密钥，不能用于任何真实的用途。

联系人和社群清单没有样例：首版只写不读（[contacts.md](../formats/contacts.md)）。各工作包的参考实现和样例清单放在自己的包 `tools/testvectors/<wpN>/` 里，其中的 `generators.py` 像 `generate.py` 一样列出它生成的文件（`GENERATORS`），可以从 `generate.py` 引用 `vector_file` 这样的辅助函数，`generate.py` 自动把它们并进来，生成和检查的命令不变；不依赖参考实现的复核放在 `tools/tests/test_testvectors_<wpN>.py`，用 `CHECKED_FILES` 列出它复核的文件。这两处在 `OWNERS.yaml` 里登记给各工作包。

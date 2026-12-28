# C7 数据格式

各端必须一致解析的数据格式。定义方是 WP4，安卓版本清单归 WP9，服务器版本清单归 WP1。每份格式一个文件，能写成 JSON Schema 的另附一份 `.schema.json`。跨语言的实现用 [`../testvectors/`](../testvectors/) 里的测试向量对齐。

冻结分两步。账号 ID、密钥推导、签名的通用做法、身份声明和更换链、链接和二维码的写法在 G1 冻结，冻结之前经过设计级的安全评审。其余格式在 G2 之后冻结。冻结之前的改动按 [CONTRIBUTING.md](../../CONTRIBUTING.md) 的“接口约定”一节处理。

| 文件 | 格式 | 冻结 | 测试向量 |
| --- | --- | --- | --- |
| [account-id.md](account-id.md) | 常规账号和密钥身份的账号 ID | G1 | `account-id/` |
| [signing.md](signing.md) | 规范 JSON、签名的通用做法、`ctx` 的登记表 | G1 | `signing/` |
| [identity.md](identity.md) | 身份种子和助记词、密钥推导、身份声明、更换密钥的声明和更换链、更换密钥的持有证明、密钥登录的签名、二次验证的签名 | G1 | `identity/` |
| [oidc-nonce.md](oidc-nonce.md) | 第三方登录和二次验证的随机数 | G1 | `oidc-nonce/` |
| [links.md](links.md) | 用户链接、社群链接、迁移二维码，第三方登录的回调页 | G1 | `links/` |
| [backup.md](backup.md) | 备份文件和密钥文件 `usir-backup-v1`：密码、分块、正文里的各项，导入之前怎样认出是谁写的 | G2 之后 | `backup/` |
| [contacts.md](contacts.md) | 联系人和社群清单 `usir-contacts-v1` | G2 之后 | 首版只写不读，没有 |
| [sealed-record.md](sealed-record.md) | 加密记录的封装 `usir-sealed-v1`，记录密钥和从它派生的加密密钥、密钥编号 | G2 之后（设计在 G1 评审） | `sealed/` |
| [android-release.md](android-release.md) | 安卓版本清单（WP9） | G2 之后 | `android-release/` |
| [server-release.md](server-release.md) | 服务器版本清单（WP1） | 第一次签名之前 | `server-release/` |

这一版是 0A 按开发计划“接口约定”页写出的初版。标着“待定方定”的细节由定义方在第一阶段补齐，补齐时更新测试向量。

# 安卓版本清单

定义方是 WP9。官网上的一份 JSON，官网版的 App 据此检查更新。结构见 [android-release.schema.json](android-release.schema.json)，签名按 [signing.md](signing.md)，`ctx` 是 `usir:android-release:v1`。

| 字段 | 内容 |
| --- | --- |
| `version_code`、`version_name` | 版本号和版本名 |
| `url` | 安装包的下载地址 |
| `sha256`、`size` | 安装包的 SHA-256（十六进制）和字节数 |
| `min_version_code` | 最低可用版本，低于它的 App 必须更新 |
| `notes` | 中英文更新说明，键是语言标签 |
| `ts` | 发布时间 |
| `next_key` | 可选。更换发布密钥时带上新公钥，由旧发布密钥签名，`ctx` 是 `usir:release-key-rotation:v1` |
| `sig` | 用项目方的发布密钥签名，公钥写在 App 里 |

App 用内置的公钥核对 `sig`。清单带着 `next_key` 并且它的签名用内置公钥核对通过时，App 记住新公钥，此后用新公钥核对。

待定方定：清单的地址、`notes` 必须有哪些语言、`next_key` 生效的时机。WP9 第一阶段补测试向量。

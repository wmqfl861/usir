# 密钥文件 `usir-identity-v1`

密钥身份的种子用用户设置的密码加密后导出成文件。文件是 JSON，结构见 [key-file.schema.json](key-file.schema.json)。

| 字段 | 内容 |
| --- | --- |
| `format` | `usir-identity-v1` |
| `kdf` | Argon2id 的参数：`m_kib`（内存，KiB）、`t`（迭代次数）、`p`（并行度）和 16 字节以上的 `salt` |
| `cipher` | XChaCha20-Poly1305：24 字节的 `nonce` 和 `ciphertext`（含 16 字节的认证标签）。明文是 16 字节的种子 |
| `server_name` | 注册时的服务器名，恢复时不用另外记 |
| `key_id` | 账号 ID 里的那 32 个字符，用户据此分辨是哪个身份 |

二进制字段都是不带填充的 base64url。密码的最短长度与恢复密码相同，暂定 12 个字符。

更换过密钥的身份，更换链（[identity.md](identity.md) 的“恢复”）随种子一起放在认证加密的明文里，不放在密文外面：恢复时自己的链就取自这里，放在外面的话，改过的文件能带进别人拼出来的链（威胁模型 `docs/threat-models/wp4-identity.md` 的 T29）。读的一方把链从根密钥接到种子推导出的当前密钥，逐份核对。明文的具体写法随测试向量一起定。

待定方定：Argon2id 参数的下限、密钥长度，以及把 `format`、`server_name`、`key_id` 作为附加认证数据绑定进密文的写法（建议这样做，防止有人改写文件里的服务器名）。WP4 第一阶段补测试向量 `key-file/*.json`。

# WP4 身份、加密与迁移恢复

- 阶段：第一阶段（到 G1）
- 更新时间：2026-12-17

## 做到哪一步

- 开工：WP0 的 #150 去掉了 `OWNERS.yaml` 里 WP4 的代管行。测试向量的生成器按工作包拆分（#151，WP0 合并，#153 补了循环导入和 core 流水线的触发），WP4 的参考实现和样例清单放在 `tools/testvectors/wp4/`，不依赖它的复核放在 `tools/tests/test_testvectors_wp4.py`。转给 WP4 的 5 个约定变更 issue（#14、#36、#57、#67、#126）已对照关闭：WP4 还没有调用这些接口的代码，之后按现在的约定写。
- C7 的密钥身份（`contracts/formats/identity.md`）写定了 G1 冻结项的细节，附 Rust 实现和测试向量：
  - 助记词：只用 BIP-39 把 16 字节种子编码成 12 个词的那一步，不用它算 512 位种子的那一步。英文和简体中文词表放在 `contracts/formats/bip39/`，取自 BIP-39 的参考实现 python-mnemonic 0.21，和 Rust 的 bip39 2.2.0 逐词核对过，约定里钉住 SHA-256。读入时先 NFKC、按 White_Space 分词、中文可以不留空格，错误只有三种：词数不对、词不在表里、校验位不对。
  - 推导：HKDF-SHA256，盐为空，标签放在 `info`，输出 32 字节。密钥存储的口令是派生字节的 base64url（43 个字符），交给 SDK 当口令；更换密钥时口令随之换成新种子的。
  - 身份声明和更换声明：字段不能多也不能少，`v` 是 1，更换链最多 64 份；写明 12 步核对的顺序和原因码。更换链的比较有五种结果（`new`、`same`、`extended`、`shorter`、`forked`），后两种显示警告；记录按根 ID，所以旧根密钥在别的服务器上重新注册也是 `shorter`。
  - 密钥登录的签名：检查顺序和 WP1 的 `auth/keys.py` 一致，`ts` 正好差 10 分钟仍然接受；二次验证用同一种签名，挑战换成 `reauth_id`。
  - `core/usir-security`：规范 JSON（严格解析，错误的先后和 Python 参考实现一致）、带用途的 Ed25519 签名（严格核对，另外拒绝非规范编码的公钥）、账号 ID、种子和助记词、推导、身份声明、更换声明、链的比较、密钥登录的签名。种子和身份密钥用完清零，`Debug` 不显示。
  - 测试向量 `contracts/testvectors/identity/` 的 5 个文件，由 `tools/testvectors/wp4/` 生成。三份 Schema（声明、更换声明、登录签名）按约定收紧，测试检查样例里有效的对象都通过 Schema、结构不对的都被拒收。
  - 以上在 #165 合并。G1 冻结前的设计级安全评审已经由审核线程开始，意见写在 #165 上。
- C7 的链接和二维码（`contracts/formats/links.md`）写定了 G1 冻结项的细节，附 Rust 实现和测试向量：
  - 用户链接、社群链接：各段的写法和编码，解析的顺序和四个原因码（`not_a_usir_link`、`too_long`、`malformed`、`unsupported_version`）；查询参数不看（聊天软件会加），协议和域名不区分大小写，路径整段匹配。
  - 迁移二维码：只有 App 内的 `usir://m#` 写法，内容是版本、新手机的账号 ID 和设备 ID、32 字节的一次性密钥、1 到 4 个局域网地址（二进制拼接后写成一段 base64url）。旧手机只在迁移流程里、对着服务器报告的正在接管的设备接受它。
  - 第三方登录的回调：官网静态页 `/oidc`，登录服务把结果放在井号后面，页面原样经 `usir://oidc#` 交还 App；App 只认自己这次登录的 `state`。
  - `core/usir-security::links`：读写四种链接，迁移的一次性密钥和身份令牌用完清零、`Debug` 不显示。
  - 测试向量 `contracts/testvectors/links/links.json`：12 条写法、118 条读法；`tools/tests/test_testvectors_wp4.py` 用 `urllib.parse` 和正则表达式另写了一套读法复核。

## 下一步

1. `IdentityProvider` 的方法和 `usir_testkit::identity` 的替身，先交付给 WP3、WP5；再接真实实现（链的记忆存进存档）。要 WP3 在 `CryptoGateway` 里补的方法（验证状态、恢复密钥、密钥存储里的自定义密钥、身份变化的事件）随签名一起发给 WP3。
2. 举报证据的会话导出：WP3 在 `CryptoGateway` 里加按事件导出的 `export_room_keys`，WP4 包一层转成 C3 的 `MegolmEvidence`（ADR 0003）。
3. 密钥文件、加密记录、联系人清单的格式细节和样例。
4. 验证 09（换手机时的迁移与恢复）：两台命令行客户端在开发环境里试备份文件、从服务器恢复（恢复密钥、恢复密码、旧设备）、只读导入和面对面迁移的可行性，写报告。
5. 威胁模型、协议说明、需求追踪表里 WP4 牵头的行，命令行客户端的密钥身份注册和登录（和 WP3 一起）。

## 已经达到的验收标准

- 第 1 条：Rust（`core/usir-security/tests/vectors.rs`）和 Python（参考实现，以及 `tools/tests/test_testvectors_wp4.py` 另写的复核）对账号 ID、签名、身份声明、更换链和链接的同一组样例给出相同的结果。还差官网：WP10 的跳转页要跑 `links/links.json` 里 `web` 为 true 的那些。
- 第 4 条的格式部分：任何一个字段改动、主公钥不符、链断开都核对失败并给出原因（样例 `identity/declarations.json` 的 `changed-*`、`master-key-mismatch`、`chain-*`）。App 里的显示还没做。

## 没有解决的问题

- 更换密钥之后换服务器：注册只认根密钥的签名，根密钥换掉之后到新服务器注册需要带上更换链，C3 的 `key/verify` 现在不收链。等 WP1 第三阶段做更换接口时一起定。
- 第三方登录回调页的路径（暂定 `/oidc`）和页面的做法要 WP10 确认；迁移二维码的内容要 WP5 对照 `LocalInvite` 确认。确认之前若有改动，按约定试行期的规则改。

## 正在等什么

- 审核线程对 C7 冻结项（#165 和链接）的安全评审意见。
- WP10 确认回调页，WP5 确认迁移二维码，WP3 的 `export_room_keys`。

## 需要的真实凭据

无。

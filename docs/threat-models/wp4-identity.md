# WP4 威胁模型：密钥身份、身份声明和更换链

- 负责方：wp4
- 范围：密钥身份的种子、助记词和推导，身份声明和更换链，联系人一侧的记忆，密钥登录和二次验证的签名，更换密钥和它的持有证明，凭助记词恢复。设备验证、备份文件、密钥文件、链接和二维码、面对面迁移在第一阶段之内补进来（见文末）。登录、接管和服务器一侧的检查见 [WP1 的威胁模型](wp1-login.md)，私聊协议见 WP5 的。
- 依据：C7 的 [identity.md](../../contracts/formats/identity.md)、[signing.md](../../contracts/formats/signing.md)、[account-id.md](../../contracts/formats/account-id.md)、[oidc-nonce.md](../../contracts/formats/oidc-nonce.md)；C2 的 `IdentityProvider`（`core/usir-types/src/identity.rs`）；C3 的密钥接口（`contracts/http/client-auth.yaml`）；审核线程对 #165 和 #205 的设计级评审
- 日期：2026-12-17

## 要保护的资产

| 编号 | 资产 | 为什么要紧 |
| --- | --- | --- |
| S1 | 种子和身份私钥（根密钥和当前密钥） | 拿到就能以这个身份登录、签声明、更换密钥；种子还推导出密钥存储的口令 |
| S2 | 账号 ID 和身份的绑定：账号 ID 里的 32 个字符（根 ID）由根公钥算出 | R04-09：联系人的 App 不依赖服务器就能核对身份 |
| S3 | 身份声明的绑定：身份公钥和这个账号的交叉签名主公钥 | 联系人据此认定对方的加密身份，防止服务器调包主公钥 |
| S4 | 联系人一侧的记忆：每个根 ID 的链、原账号、接受的主公钥和时间 | 记忆错了，本人会被当作冒充，冒充者反而一直显示一致 |
| S5 | 种子保护的秘密：密钥存储里的交叉签名私钥、密钥备份的解密密钥、记录密钥 | 能签设备、解开备份里的房间密钥、读出私聊的对方记录 |
| S6 | 一次性的授权：对登录挑战的签名、对二次验证的签名、Google 和 Apple 的身份令牌 | 二次验证授权的是注销、移除设备、重置加密身份这些收不回来的操作 |
| S7 | 隐私：更换密钥的时间，同一个根 ID 在不同服务器上的账号 | 声明和更换链是公开的 |

## 参与方和信任边界

```text
用户的 App（核心库：usir-security 持有种子，SecretStore 里存种子，存档里存记忆）
   │  TLS，服务器名由 App 自己确定
   ▼
用户的服务器（Synapse + U社 模块）── 联邦 ──> 联系人的服务器 ──TLS──> 联系人的 App
   │  公开资料 org.usir.identity（身份声明）、账号数据（密钥存储的密文、私聊的对方记录）
   └─ 密钥登录、二次验证、更换密钥的检查（WP1）
Google、Apple（第三方登录和二次验证的身份令牌）
```

- App 和核心库：可信。种子只在 App 里，助记词只在 App 里显示和输入。
- Matrix SDK：同一进程，可信；它对交叉签名和设备的判断是另一层，WP4 的核对在它之上。
- 服务器（用户自己的、联系人的、联邦路上的）：对账号的可用性可信（服务器封号、删号，身份随之失效，R04-08），对身份不可信。声明、交叉签名主公钥、账号数据都由服务器保管和转交，它可以不给、换掉、重放旧的，也决定什么时候给。
- 别人运营的服务器：同一把密钥可以拿到任何服务器上注册（R04-09），所以用户登录一台恶意服务器是正常情形，它看得到用户签给它的东西。
- Google 和 Apple：对自己账号的认定可信（WP1 的 R11）。

## 攻击者和他们的能力

| 编号 | 攻击者 | 能做什么 | 假设做不到的 |
| --- | --- | --- | --- |
| A | 服务器运营者，包括联系人的服务器和联邦路上的服务器 | 给出任意的资料和账号数据：扣下声明、换上自己的交叉签名主公钥、摆出旧声明和旧主公钥、决定联系人先看到什么；保存密钥存储的密文；拒绝服务 | 伪造 Ed25519 签名，从密文或口令的哈希推出种子 |
| B | 网络上的攻击者 | 窃听、篡改 App 和服务器之间的流量 | 破解 TLS |
| C | 别人运营的服务器（用户登录或注册到它） | 自报任意的服务器名，把别的服务器的挑战转给 App 签，收集 App 签给它的东西 | 伪造签名 |
| D | 拿到旧密钥或旧备份的人：更换之前泄露的种子、旧的密钥存储密文、旧的密钥文件 | 以旧密钥签更换声明和声明，在别的服务器上用旧根密钥注册 | 拿到更换之后的种子 |
| E | 其他用户 | 注册账号、发布自己的声明，在别的服务器上开账号 | — |
| F | 能看到用户屏幕或剪贴板的人 | 看到显示或粘贴的助记词 | — |

## 威胁、应对和测试

Rust 的测试在 `core/usir-security`（`tests/vectors.rs` 和各模块的单元测试），Python 的复核在 `tools/tests/test_testvectors_wp4.py`，样例在 `contracts/testvectors/identity/`，替身的测试在 `core/usir-testkit/src/identity/tests.rs`。

| 编号 | 威胁 | 攻击者 | 应对 | 测试 |
| --- | --- | --- | --- | --- |
| T1 | 伪造一个账号的声明，或者改动声明的任何一个字段 | A、E | 声明由当前密钥签名，`ctx` 在签名之内；账号 ID 的 32 个字符由根公钥算出，更换链首尾相接、每份由上一把密钥签名；按 13 步的顺序核对 | `declarations.json` 的 `changed-*`、`chain-*`；Rust `declaration_verification`；Python `test_declaration_results_agree_with_a_second_verifier`、`test_every_field_of_a_declaration_is_covered` |
| T2 | 把一个账号的声明搬到别的账号上 | A、E | `user_id` 在签名之内，必须等于取到声明的账号 | `declarations.json` 的 `other-account`、`other-server`、`claims-another-account` |
| T3 | 服务器换掉账号的交叉签名主公钥 | A | 声明绑定主公钥，和实际的不一致是 `master_key_mismatch`；链相同而主公钥变了一律要用户确认 | `declarations.json` 的 `master-key-mismatch`；替身 `another_master_key_needs_a_confirmation_and_an_old_one_warns` |
| T4 | 服务器扣下声明，再换上自己的主公钥 | A | 没有声明是单独的一种状态（“没有绑定”），界面上和已绑定的分开，不当作按账号 ID 核对过；见过有效声明的根 ID，声明没了或无效一律警告；链接扫进来的 `@k` 账号没有有效声明不标为已核对 | 替身 `a_missing_declaration_warns_only_when_a_chain_is_remembered`；没有绑定时能不能私聊和邀请见 R4 |
| T5 | 链相同的旧声明连同旧主公钥一起被摆回来 | A、D | 声明的 `ts` 给链相同的声明分新旧，每次发布都大于现有的；按根 ID 记住接受过的最大 `ts`，链相同、`ts` 不更大而主公钥不同的是 `replayed`，警告且不能确认 | 替身 `another_master_key_needs_a_confirmation_and_an_old_one_warns`；只从服务器恢复的 App 见 R8 |
| T6 | 拿到旧密钥的人出示一条从旧密钥延长出去的链 | D | 记录除了链还记原账号；同一个根 ID 出现在别的账号上时先重新核对原账号，别的账号给出的内容不进记忆；`forked` 时提醒用户链上的旧密钥已经泄露。记忆在用户确认之前不该变，按 #205 的评审还要改（见文末） | 替身 `the_root_id_on_another_account_is_only_recognised`、`contacts_are_checked_against_the_remembered_chain`；分辨不了的情形见 R1、R2 |
| T7 | 拿已经换掉的旧根密钥在别的服务器上注册，冒充本人换了服务器 | D、E | 记录按根 ID，它的链比记住的短，结果是 `shorter`；`same` 和 `extended` 也只是认出“可能是本人”，请用户确认，确认不转移已核对的状态，也不改私聊的登记 | `chain_compare` 的样例；替身 `the_root_id_on_another_account_is_only_recognised` |
| T8 | 恶意服务器自称是另一台，把那台的挑战转给 App 签，拿去那台登录并接管账号；第三方登录的令牌同理 | C | 签名和随机数里的服务器名由 App 自己确定（用户选定或输入的、官方的常量），`server_info` 报的名字只用来核对，不一致就中止；输入的是接口地址时反向核对；一律小写；只签 App 自己经这个地址取到的挑战 | `key-login.json` 的 `other-server`；Rust `the_app_signs_only_lower_case_server_names`；App 一侧“自报另一个名字时不签”的测试在 WP3 的 `AuthApi` |
| T9 | 把登录的签名当二次验证的用，或者反过来 | C、A | 二次验证用单独的 `ctx`（`usir:key-reauth:v1`），互相核对都是 `wrong_ctx` | `key-login.json` 的 `reauth-signature`、`key-reauth.json` 的 `login-signature`；Rust `logins_and_second_verifications_do_not_pass_for_each_other`；Python 同名测试 |
| T10 | 让用户签下一个他不知道用途的二次验证，比如网页上显示的二维码其实是注销 | A、C | 签名里带用途（`purpose`），服务器比对 `reauth/start` 时的用途；App 先向用户说明用途，只签认得的用途；`reauth_id` 不是 App 自己取到的时候还显示服务器名，确认后才签 | `key-reauth.json` 的 `other-purpose`、`unknown-purpose`、`other-reauth-id`、`tampered-purpose` |
| T11 | 把登录得到的 Google 或 Apple 身份令牌拿去做二次验证，或者反过来 | A、C | 二次验证的随机数用另一个标签 `usir:oidc-reauth:v1`，由 `reauth_id` 和服务器名算出 | `oidc-nonce/reauth.json`（每条都和同样输入的登录随机数不同）；Rust `oidc_nonces`；Python `test_oidc_reauth_nonces` |
| T12 | 更换密钥之后，旧种子仍然解得开密钥存储里的秘密：用旧的自签名私钥给塞进来的设备签名、用旧的备份密钥解开以后的房间密钥、读出对方记录 | D 加 A | 更换密钥时把种子保护的东西一起换掉：重置交叉签名、新建密钥备份的版本、换记录密钥并重新封装对方记录、换口令、删掉旧口令下的密文条目，再发布新的声明；联系人把 `extended` 加主公钥变了当作同一次更换，提示一次 | 更换密钥在第三阶段实现，测试随之补上；收不回来的部分见 R3 |
| T13 | 提交一份换到别人公钥的更换声明（抢先占住受害者还没注册的根公钥），或者换到链上出现过的密钥 | E | 更换要带新密钥签的持有证明（`usir:key-rotation-proof:v1`，绑定服务器名和时间）；服务器拒绝本服务器记录过的任何密钥、已满 64 份的链、每把密钥的第二份更换声明 | `rotation-proof.json`；Rust `rotation_proofs`；Python `test_rotation_proofs_agree_with_a_second_verifier`；服务器一侧在 WP1 第三阶段的更换接口 |
| T14 | 利用解析的歧义：重复的键、小数、超出范围的整数、落单的代理项、极深的嵌套，让两个实现得出不同的结论 | A | 按原文核对时先严格解析（signing.md 的五条限制，最多 128 层），不通过一律是第 1 步的 `malformed`；能拿到原文的地方都按原文核对；Rust 和 Python 逐条比对原因码 | `declarations.json`、`key-login.json`、`key-reauth.json` 的 `texts`；Rust `declarations_read_from_their_text`、`deep_nesting_is_refused`、`keys_are_compared_as_written`；Python `test_the_strict_reader_refuses_what_signing_md_refuses`；审核线程的差分测试（各 8000 到 4 万例，0 条差别） |
| T15 | 更新的格式被旧版本的 App 当成冒充 | — | `v` 是大于 1 的整数时给单独的原因码 `unsupported_version`，App 提示更新；声明留一个签了名、读不懂可以忽略的 `ext` | `declarations.json` 的 `version-2`、`chain-item-version-2`、`ext-*`；Rust `versions_and_limits_come_first` |
| T16 | 更换过密钥的用户凭新助记词恢复，被当成注册，得到一个新账号 | — | `key/verify` 不带 `user_id` 时服务器先按公钥找它是哪个账号的当前密钥，换掉的密钥答 `USIR_AUTH_KEY_SUPERSEDED`（WP1，#229）；App 在恢复流程里永远不注册 | WP1 的 `test_keys.py`；App 一侧随 WP3 的恢复流程补 |
| T17 | 粘贴来的助记词带着看不见的字符；误输加密货币钱包的助记词 | — | 读入时先去掉看不见的格式字符，U+200B 当作空白；钱包助记词通常是 `bad_checksum`，碰巧对上时恢复找不到账号也不注册（T16） | `mnemonic.json` 的 `english-invisible-characters`、`english-every-invisible-character` 等；Python `test_every_invisible_character_and_separator_is_typed_somewhere` |
| T18 | 种子、私钥或助记词留在内存里或进日志 | F，以及读得到进程内存的人 | 种子、身份密钥、助记词的文字和读入时的中间结果用完清零，`Debug` 不显示内容；私钥不出 `usir-security` | Rust `seed::tests::debug_hides_secrets`；C2 的 `debug_hides_the_mnemonic`（`usir-types`） |
| T19 | 服务器在账号数据里放极大的 PBKDF2 迭代次数，拖住恢复 | A | 口令的算法和迭代次数是 App 设置时用的固定值，账号数据里的不是这个值就中止 | 随 WP3 的密钥存储接口补 |
| T20 | 从公开的更换链看出这个账号什么时候换过密钥 | A、E | 更换声明的 `ts` 取 UTC 当天的零点 | Rust `writers_refuse_what_would_not_verify`；Python `test_rotation_statements_are_dated_to_the_day` |
| T21 | Ed25519 的边界情形：小阶公钥和 R、非规范编码、S 加上群的阶、只满足带余因子等式的签名 | A、E | 严格核对（`verify_strict`），另外拒绝非规范编码的公钥；Python 参考实现用 libsodium | `signing/ed25519.json`；Rust `signature_verification`、`non_canonical_public_keys_are_refused`；审核线程的差分测试 4000 例 |
| T22 | 写出一份自己都核对不过的东西：更换到同一把密钥、时间超出范围、链接不上当前密钥 | — | 生成更换声明、声明、签名和持有证明时先检查，不合格就报错，不签 | Rust `writers_refuse_what_would_not_verify`、`only_the_new_key_proves` |

## 接受的剩余风险

- R1 拿到旧密钥的人，在联系人还没见过本人的新密钥之前，给他看一条从旧密钥延长出去的链：没有见过新密钥的人分辨不了（R04-13）。App 在备份和更换密钥的界面说明这一点。
- R2 旧密钥泄露，同时原账号的服务器不诚实，或者冒充者抢在本人之前用泄露的密钥更换：重新核对原账号也分辨不了。
- R3 更换密钥收不回旧种子在更换之前已经能解开的东西：旧版本的密钥备份、旧的对方记录，以及更换之前登录过的人手里的密文。旧种子从此不能登录，也解不开之后的备份和记录。更换密钥的界面说明这一点（R04-13 要求说明的两点之外的第三点）。
- R4 服务器扣下声明时，对方第一次联系看到的是“没有绑定”，强度取决于 App 怎样对待这种状态。能不能直接私聊和邀请由 Ak 决定，定了之后写进 identity.md 和这里。App 发布声明之后自查一次读得到，减少正常情况下的“没有绑定”。
- R5 根 ID 是 160 位，抗碰撞是 80 位。碰撞只能撞出攻击者自己的两把根密钥，而链的比较看整条公钥序列，结果是 `forked`，没有实际影响。
- R6 显示和输入助记词时，看得到屏幕或剪贴板的人（攻击者 F）就拿到了种子。界面上的防护（不进剪贴板、截屏提示）归 WP7。
- R7 服务器可以拒绝更换密钥、拒绝登录、删号：服务器对可用性是可信的（R04-08），身份随之失效。
- R8 只从服务器恢复的 App 没有自己的记忆，从对方记录补回链末端和主公钥，记录里没有声明的 `ts`，所以恢复之后被摆回来的旧声明只算 `changed`（要用户确认），不是 `replayed`（不能确认）。按 #205 的评审给对方记录加上 `ts`（和 WP5 一起），见文末。

## 第一阶段之内补进来的部分

- #205 的评审（替身和接口）：声明只在本机持有主公钥的私钥、登录的是密钥身份的账号时发布，只由本机自己的动作触发；记住的链、主公钥和原账号只在第一次见到、用户确认、当面核对时变，`extended` 一律要确认；主公钥和 `ts` 按账号记；确认带上用户看到的内容；当面核对通过后按这个账号重新记；`verdict`、主公钥和登记是否一致、是否当面核对过三者的总表；加密记录分清“读不到”的几种情形。改完之后这里的 T4 到 T7、R8 随之更新。
- 链接和二维码（#181 的评审）：按入口区分能做什么，迁移二维码的地址只限同一网段、连接前确认、带上新手机的公钥，第三方登录回调页的保护范围。
- 设备验证、备份文件、密钥文件、面对面迁移和从服务器恢复：随各自的格式和验证报告 09 一起写。

# WP4 威胁模型：密钥身份、身份声明和更换链

- 负责方：wp4
- 范围：密钥身份的种子、助记词和推导，身份声明和它的发布，更换链，联系人一侧的记忆和核对的结论，密钥登录和二次验证的签名，更换密钥和它的持有证明，凭助记词恢复。设备验证、备份文件、密钥文件、面对面迁移在第一阶段之内补进来（见文末）；链接、二维码和它们的入口见 [wp4-links.md](wp4-links.md)。登录、接管和服务器一侧的检查见 [WP1 的威胁模型](wp1-login.md)，私聊协议见 WP5 的。
- 依据：C7 的 [identity.md](../../contracts/formats/identity.md)、[signing.md](../../contracts/formats/signing.md)、[account-id.md](../../contracts/formats/account-id.md)、[oidc-nonce.md](../../contracts/formats/oidc-nonce.md)；C2 的 `IdentityProvider`（`core/usir-types/src/identity.rs`）；C3 的密钥接口（`contracts/http/client-auth.yaml`）；C4 的对方记录（`org.usir.dm.peer`）；审核线程对 #165、#205 的设计级评审，对 #250、#294 的复核和对后续三组修改（加密记录、链接、#294 复核的修改）的复核；停工期间接续的审核代理对这一版的复核（2026-12-19）；Ak 对“没有绑定”的决定（2026-12-17）和项目方“只认当面扫码，比对表情不算”的决定（2026-12-19）
- 日期：2026-12-19

## 要保护的资产

| 编号 | 资产 | 为什么要紧 |
| --- | --- | --- |
| S1 | 种子和身份私钥（根密钥和当前密钥） | 拿到就能以这个身份登录、签声明、更换密钥；种子还推导出密钥存储的口令 |
| S2 | 账号 ID 和身份的绑定：账号 ID 里的 32 个字符（根 ID）由根公钥算出 | R04-09：联系人的 App 不依赖服务器就能核对身份 |
| S3 | 身份声明的绑定：身份公钥和这个账号的交叉签名主公钥 | 联系人据此认定对方的加密身份，防止服务器调包主公钥 |
| S4 | 联系人一侧的记忆：每个根 ID 接受的链和它的来源、没有确认的延长、争议，每个账号接受的主公钥和 `ts` | 记忆错了，本人会被当作冒充，冒充者反而一直显示一致 |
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
| A | 服务器运营者，包括联系人的服务器和联邦路上的服务器 | 给出任意的资料和账号数据：扣下声明、换上自己的交叉签名主公钥、摆出旧声明和旧主公钥、换回旧的对方记录、决定联系人先看到什么；保存密钥存储的密文；拒绝服务 | 伪造 Ed25519 签名，从密文或口令的哈希推出种子 |
| B | 网络上的攻击者 | 窃听、篡改 App 和服务器之间的流量 | 破解 TLS |
| C | 别人运营的服务器（用户登录或注册到它） | 自报任意的服务器名，把别的服务器的挑战转给 App 签，收集 App 签给它的东西 | 伪造签名 |
| D | 拿到旧密钥或旧备份的人：更换之前泄露的种子、旧的密钥存储密文、旧的密钥文件 | 以旧密钥签更换声明和声明，在别的服务器上用旧根密钥注册；更换之前已经登录或者正在接管的，手里还有访问令牌 | 拿到更换之后的种子 |
| E | 其他用户 | 注册账号、发布自己的声明，在别的服务器上开账号；为任何 `@k` 账号要一个二次验证的 `reauth_id` | — |
| F | 能看到用户屏幕或剪贴板的人 | 看到显示或粘贴的助记词 | — |

## 威胁、应对和测试

Rust 的测试在 `core/usir-security`（`tests/vectors.rs` 和各模块的单元测试），Python 的复核在 `tools/tests/test_testvectors_wp4.py`，样例在 `contracts/testvectors/identity/`，替身的测试在 `core/usir-testkit/src/identity/tests.rs`，核对结论的总表在 `core/usir-types/src/identity.rs` 的单元测试。

| 编号 | 威胁 | 攻击者 | 应对 | 测试 |
| --- | --- | --- | --- | --- |
| T1 | 伪造一个账号的声明，或者改动声明的任何一个字段 | A、E | 声明由交叉签名主密钥（`master_sig`）和当前密钥先后签名，`ctx` 在签名之内；账号 ID 的 32 个字符由根公钥算出，更换链首尾相接、每份由上一把密钥签名；按 14 步的顺序核对 | `declarations.json` 的 `changed-*`、`chain-*`、`master-sig-*`、`missing-master-sig`；Rust `declaration_verification`、`only_the_named_master_key_binds_it`；Python `test_declaration_results_agree_with_a_second_verifier`、`test_every_field_of_a_declaration_is_covered`、`test_the_declaration_examples_pass_every_check` |
| T2 | 把一个账号的声明搬到别的账号上 | A、E | `user_id` 在签名之内，必须等于取到声明的账号 | `declarations.json` 的 `other-account`、`other-server`、`claims-another-account` |
| T3 | 服务器换掉账号的交叉签名主公钥 | A | 声明绑定主公钥，和实际的不一致是 `master_key_mismatch`；主公钥按账号记，链相同而主公钥变了一律要用户确认；本人的 App 自查，账号的主公钥不是本机持有私钥的那一把时是 `not_held`：警告，绝不为它发布声明，当面核对的二维码里也不放它；资料里有本机没做的更换时是 `leaked` 或 `foreign`，立刻重新发布 | `declarations.json` 的 `master-key-mismatch`、`bound-to-another-master-key`；替身 `a_new_master_key_needs_a_confirmation_and_an_old_one_warns`、`only_a_device_holding_the_cross_signing_keys_publishes`、`the_own_declaration_is_checked_against_the_chain_and_cross_signing` |
| T4 | 服务器扣下声明，再换上自己的主公钥 | A | 没有声明而根 ID 没有记忆是“没有绑定”：界面上和已绑定的分开，不当作按账号 ID 核对过，不能私聊，不能邀请，它发来的私聊邀请也不接受，确认不了，当面扫过它手机上的二维码之后才可以（Ak 决定；只认当面扫码，Matrix 的用户验证隔着网络比对表情不算，项目方 2026-12-19 定），只对那一把主公钥有效；扫到的当前密钥记下，之后第一次见到的声明拿它比较，链上没有它是 `forked`；账号没有主公钥时不能私聊；根 ID 有记忆时，声明没了或无效一律警告，当面核对代替不了；取不到资料是错误，不当作没有声明；链接扫进来的 `@k` 账号没有有效声明不标为已核对 | 替身 `a_missing_declaration_warns_only_when_the_root_id_is_known`、`the_key_scanned_from_an_unbound_key_identity_waits_for_its_first_declaration`、`a_profile_that_cannot_be_fetched_is_not_a_missing_declaration`；`usir-types` 的 `verdicts_and_actions` |
| T5 | 链相同的旧声明连同旧主公钥一起被摆回来 | A、D | 声明的 `ts` 给链相同的声明分新旧，每次发布都比以前的大；上一份只取本机记下的和资料里同一条链、核对通过的声明，服务器推不动；每个账号记住接受的 `ts`，链相同、`ts` 不更大而主公钥不同的是 `replayed`，警告且不能确认；对方记录带着 `declaration_ts`，只从服务器恢复的 App 也认得出 | 替身 `a_new_master_key_needs_a_confirmation_and_an_old_one_warns`、`a_declarations_ts_follows_only_the_key_identitys_own`、`a_restored_phone_recognises_an_old_declaration_from_the_record` |
| T6 | 拿到旧密钥的人出示一条从旧密钥延长出去的链，或者先摆出来让记忆跟着变 | D | 记忆只在第一次见到、用户确认显示给他的内容、当面核对、读到对方记录时变；`extended` 一律要确认，确认之前什么都不接受，主公钥没变的 `extended` 一律警告（App 每次更换都先重置交叉签名）；见过的延长记下来，比它短的是 `shorter`，和它走向不同的是 `forked`，从此有争议，只有当面核对能结束；同一份声明每次读出的结论相同；`forked` 时提醒用户链上的密钥已经泄露 | 替身 `contacts_are_checked_against_what_is_remembered`、`an_unconfirmed_extension_moves_nothing_and_a_second_one_is_forked`、`the_same_declaration_reads_the_same_each_time`、`verifying_in_person_is_the_way_past_a_wrong_memory`、`a_rotation_is_declared_only_after_cross_signing_is_reset`；分辨不了的情形见 R1、R2 |
| T7 | 拿已经换掉的旧根密钥在别的服务器上注册，冒充本人换了服务器 | D、E | 链按根 ID 记，它的链比接受的短，结果是 `shorter`；同一个根 ID 出现在别的账号上时，先重新核对记忆里的账号，让那里的更换先算数，核对不了或者结论是警告就告诉用户没能核对（`rechecked` 是 false）；`same` 和 `extended` 也只是认出“可能是本人”，请用户确认，确认不转移已核对的状态，也不改私聊的登记 | `chain_compare` 的样例；替身 `the_root_id_on_another_account_is_only_recognised`、`a_retired_key_on_another_account_warns_whoever_saw_the_rotation`；他在那里再更换造成的争议见 R12 |
| T8 | 恶意服务器自称是另一台，把那台的挑战转给 App 签，拿去那台登录并接管账号；第三方登录的令牌同理 | C | 签名和随机数里的服务器名由 App 自己确定（用户选定或输入的、官方的常量），`server_info` 报的名字只用来核对，不一致就中止；输入的是接口地址时反向核对，整体比较协议、主机和端口，带用户名的地址拒绝；一律小写；只签 App 自己经这个地址取到的挑战 | `key-login.json` 的 `other-server`；Rust `the_app_signs_only_lower_case_server_names`；替身 `key_logins_are_signed_for_the_accounts_server_with_the_current_key`；App 一侧“自报另一个名字时不签”的测试在 WP3 的 `AuthApi` |
| T9 | 把登录的签名当二次验证的用，或者反过来 | C、A | 二次验证用单独的 `ctx`（`usir:key-reauth:v1`），互相核对都是 `wrong_ctx` | `key-login.json` 的 `reauth-signature`、`key-reauth.json` 的 `login-signature`；Rust `logins_and_second_verifications_do_not_pass_for_each_other`；Python 同名测试；替身 `second_verifications_are_signed_apart_from_logins` |
| T10 | 让用户签下一个别人起头的二次验证，比如网页上显示的二维码其实是注销 | A、C、E | 签名里带用途（`purpose`），服务器比对 `reauth/start` 时的用途；App 先向用户说明用途，只签认得的用途；只签 App 自己从 `reauth/start` 取到的 `reauth_id`，服务器名取密钥身份的账号 ID 里的；这一版没有扫码确认，以后要做单独定格式、单独评审 | `key-reauth.json` 的 `other-purpose`、`unknown-purpose`、`other-reauth-id`、`tampered-purpose`；只签自己取到的由 WP3 的 `AuthApi` 测 |
| T11 | 把登录得到的 Google 或 Apple 身份令牌拿去做二次验证，或者反过来 | A、C | 二次验证的随机数用另一个标签 `usir:oidc-reauth:v1`，由 `reauth_id` 和服务器名算出 | `oidc-nonce/reauth.json`（每条都和同样输入的登录随机数不同）；Rust `oidc_nonces`；Python `test_oidc_reauth_nonces` |
| T12 | 更换密钥之后，拿着旧种子的人仍然解得开新的秘密，或者还留在账号里 | D 加 A | 新的秘密只写在新口令的密钥下面：先建新的密钥存储密钥，再提交更换，接受之后立刻设为默认，然后重置交叉签名、紧接着发布新声明（重置之前不发布：`CROSS_SIGNING_NOT_RESET`、自查的 `not_reset`），新建备份版本、删掉旧版本，换记录密钥并重新封装对方记录，最后删掉旧密钥的描述和密文；服务器接受更换时登出这个账号的其他设备、取消进行中的接管（C3，WP1）。中断不会把人锁在外面：新种子先存进本机、新助记词先备份核对，记下做到哪一步，同一份更换声明重试，任何时候都有一套助记词既能登录又能打开密钥存储。联系人把 `extended` 加主公钥变了当作同一次更换，提示一次。第 2 步复制到新口令密钥下面的旧秘密（旧主密钥的私钥、旧的备份密钥、旧的记录密钥），服务器能再摆出来，读密钥存储的设备都会用上：拿旧主公钥配新链的声明由 T28 的规则挡住，重置通过之前这一套交叉签名还在用；自查是 `not_reset` 的手机把更换做完，备份和记录密钥也换新的，做完之前不读对方记录；只摆回备份密钥和记录密钥的还没有挡住（U1） | 替身 `a_rotation_is_declared_only_after_cross_signing_is_reset`、`the_own_declaration_is_checked_against_the_chain_and_cross_signing`；服务器一侧登出其他设备、取消接管：WP1 的 `test_rotation.py` 和 `server/synapse-modules/tests/integration/test_synapse.py::test_a_key_rotation_logs_the_other_devices_out`；App 一侧的更换在第三阶段实现，测试随之补上；收不回来的部分见 R3，没有挡住的见 U1 |
| T13 | 提交一份换到别人公钥的更换声明（抢先占住受害者还没注册的根公钥），或者换到链上出现过的密钥 | E | 更换要带新密钥签的持有证明（`usir:key-rotation-proof:v1`，绑定服务器名和时间）；服务器拒绝本服务器记录过的任何密钥、已满 64 份的链、每把密钥的第二份更换声明 | `rotation-proof.json`；Rust `rotation_proofs`；Python `test_rotation_proofs_agree_with_a_second_verifier`；服务器一侧 WP1 的 `server/synapse-modules/tests/auth/test_rotation.py`（`rotation-proof.json` 经接口逐条一致，`chain-limit.json` 的 64 份） |
| T14 | 利用解析的歧义：重复的键、小数、超出范围的整数、落单的代理项、极深的嵌套，让两个实现得出不同的结论 | A | 按原文核对时先严格解析（signing.md 的五条限制，最多 128 层），不通过一律是第 1 步的 `malformed`；能拿到原文的地方都按原文核对；Rust 和 Python 逐条比对原因码 | `declarations.json`、`key-login.json`、`key-reauth.json` 的 `texts`；Rust `declarations_read_from_their_text`、`deep_nesting_is_refused`、`keys_are_compared_as_written`；Python `test_the_strict_reader_refuses_what_signing_md_refuses`；审核线程的差分测试（#250 的复核共 76 万例，0 条差别） |
| T15 | 更新的格式被旧版本的 App 当成冒充；或者反过来，服务器把一份声明换成“版本更高”，让警告变成“请更新” | A | `v` 是大于 1 的整数时给单独的原因码 `unsupported_version`；它在任何签名检查之前，谁都造得出来，所以在安全上和无效一样：警告，不算核对过，不接受新的主公钥，只是文字里同时说“也可能有人动了手脚”，App 已经是最新版时按无效显示。声明留一个签了名、读不懂可以忽略的 `ext`，只放忽略了也安全的内容 | `declarations.json` 的 `version-2`、`chain-item-version-2`、`ext-*`；Rust `versions_and_limits_come_first`；`usir-types` 的 `verdicts_and_actions`（无效一律是警告） |
| T16 | 凭助记词恢复时被当成注册，得到一个新账号：更换过密钥的用户，或者输了钱包助记词的用户 | — | `key/verify` 不带 `user_id` 时服务器先按公钥找它是哪个账号的当前密钥，换掉的密钥答 `USIR_AUTH_KEY_SUPERSEDED`（WP1，#229）；App 在恢复流程里永远不注册：请求带 `login_only`（C3 0.4.0），服务器见到它绝不注册，查不到账号答 404 `USIR_AUTH_KEY_NOT_REGISTERED` | WP1 的 `test_keys.py`、`test_rotation.py` 的 `test_login_only_never_registers`；App 一侧随 WP3 的恢复流程补 |
| T17 | 粘贴来的助记词带着看不见的字符；把加密货币钱包的助记词当成 U社 的 | — | 读入时先去掉看不见的格式字符，U+200B 当作空白。钱包的 12 个词用同一种编码，没输错就一定通过校验，读出来是别人的种子：注册只用 App 生成的种子，恢复永远不注册（T16），界面提醒不要用钱包的助记词 | `mnemonic.json` 的 `english-invisible-characters`、`english-every-invisible-character` 等；Python `test_every_invisible_character_and_separator_is_typed_somewhere` |
| T18 | 种子、私钥或助记词留在内存里或进日志 | F，以及读得到进程内存的人 | 种子、身份密钥、助记词的文字和读入时的中间结果用完清零，`Debug` 不显示内容；私钥不出 `usir-security`。交叉签名主密钥的私钥只在签 `master_sig` 时从密钥存储读出，解码到清零的缓冲区，`Debug` 只显示公钥 | Rust `seed::tests::debug_hides_secrets`、`master_keys_from_secret_storage`；C2 的 `debug_hides_the_mnemonic`（`usir-types`） |
| T19 | 服务器在账号数据里放极大的 PBKDF2 迭代次数，拖住恢复 | A | 读到的参数必须是 `m.pbkdf2`、迭代 1 到 1000000 次、`bits` 没有或 256、盐不超过 256 字节，否则中止；口令本身有 256 位，迭代次数低不影响安全 | 随 WP3 的密钥存储接口补 |
| T20 | 从公开的更换链和声明看出这个账号什么时候换过密钥 | A、E | 更换声明和身份声明的 `ts` 都取到 UTC 当天的零点 | Rust `writers_refuse_what_would_not_verify`；Python `test_rotation_statements_are_dated_to_the_day`；替身 `a_declarations_ts_follows_only_the_key_identitys_own` |
| T21 | Ed25519 的边界情形：小阶公钥和 R、非规范编码、S 加上群的阶、只满足带余因子等式的签名 | A、E | 严格核对（`verify_strict`），另外拒绝非规范编码的公钥；Python 参考实现用 libsodium | `signing/ed25519.json`；Rust `signature_verification`、`non_canonical_public_keys_are_refused`；审核线程的差分测试 4000 例 |
| T22 | 写出一份自己都核对不过的东西：更换到同一把密钥、时间超出范围、链接不上当前密钥 | — | 生成更换声明、声明、签名和持有证明时先检查，不合格就报错，不签 | Rust `writers_refuse_what_would_not_verify`、`only_the_new_key_proves` |
| T23 | 在用户看到核对结果和按下确认之间换掉声明或主公钥，让他确认没看到的东西 | A | 确认带着显示的主公钥、链末端和 `ts`，和最近一次核对不一致就拒绝（`CHECK_CHANGED`），重新显示；警告不能确认，只有当面核对能结束 | 替身 `a_confirmation_is_of_what_the_user_saw` |
| T24 | 服务器换掉或换回对方记录，让只从服务器恢复的 App 记住别的链和主公钥 | A | 记录用记录密钥加密，绑定房间、账号和用途，服务器改不了也搬不走（持有记录密钥的人写得出，更换之前拿着旧种子的人就是，见 R16）；整份比较链末端的位置、主公钥和 `ts`，记忆来自用户确认或当面核对时不让位，两份不一致的记录按 `updated_ts` 取较新的；比记录长的第一次见到让位给记录，多出来的一段算没有确认的延长，先核对还是先读记录结果都一样 | 替身 `peer_records_are_compared_in_full`、`sealed_records_open_only_for_the_same_account_room_purpose_and_key`；样例 `sealed/sealed.json` 的 `other-room`、`other-account`、`other-ctx`、`changed-*`、`plaintext-other-room`；`tools/tests/test_examples.py` 的密封样例；换回同一房间更早的记录见 R8 |
| T25 | 同一个根 ID 在几台服务器上都有账号，只在一台上更换，拿着旧密钥的人在另一台上换到别的密钥 | D | 每一台各提交一次（同一份更换声明，各自的持有证明）；联系人看到两条走向不同的链是 `forked`，警告 | 替身 `an_unconfirmed_extension_moves_nothing_and_a_second_one_is_forked`；更换的流程随第三阶段补 |
| T26 | 服务器删掉或弄坏对方记录（或者删掉记录密钥那个秘密），再换上自己的主公钥：只从服务器恢复的 App 当作第一次见到，悄悄接受，还按它写一份新记录 | A | 已有历史的私聊读不到记录（没有，或者 `Unreadable`、`NewerFormat`、`OtherRecordKey`，`NO_RECORD_KEY`，本机做完更换之前的 `ROTATION_UNFINISHED`），或者读到的记录 `source` 是 `membership` 时，把 `Registration::Lost` 交给 `IdentityCheck::action`：结论再好也先问用户，主公钥已由用户自己的交叉签名核对过的除外；用户确认之后才重写，`NewerFormat` 和 `OtherRecordKey` 的不改写 | `usir-types` 的 `verdicts_and_actions`、`regular_and_other_accounts_depend_on_the_registration`；私聊一侧由 WP5 测 |
| T27 | 当面核对时，服务器摆出拿旧密钥签、绑定本人**真实**主公钥的分叉声明，让当面核对把它当作本人的链接受下来，之后本人自己的声明反而成了 `forked`（#294 复核的重要 1） | D 加 A | 声明另由交叉签名主密钥签名（`master_sig`，先于主公钥的比较核对），拿着旧密钥的人没有主密钥的私钥，绑不了本人的主公钥，只能让服务器换上自己的，当面核对时和本人手机上的对不上；二维码还带着本人的当前密钥，`verify_in_person` 只接受以它结尾的链，所以更换做到一半、拿着旧种子的人持有旧的主密钥时也签不出来 | `declarations.json` 的 `forked-with-the-real-master-key`、`master-sig-*`；替身 `an_unconfirmed_extension_moves_nothing_and_a_second_one_is_forked`、`verifying_in_person_is_the_way_past_a_wrong_memory` |
| T28 | 更换做到一半（第 3 步之后、第 5 步之前），拿着旧种子的人持有旧的主密钥，签一条延长的链配旧的主公钥，或者手机在这时恢复，自己发布了这样一份；或者服务器删掉、弄坏秘密 `org.usir.identity_chain`，再摆出更换做到一半时的账号数据（旧主密钥的私钥已经复制到新口令的密钥下面，交叉签名公钥摆回旧的），让更换完成之后凭新助记词恢复的手机自己发布这样一份（审核线程对后续修改复核的重要 1） | D 加 A | 链不为空时，App 只在确知主公钥是链到了现在这个长度之后建立的才发布：秘密 `org.usir.identity_chain` 里记着的就是这条链和这把主公钥（或者本机以前读到过它这样记着），或者主公钥是本机在这条链上自己新生成的（建立或者重置时，从密钥存储取回的不算）。秘密不存在、解不开、`master_key` 是空的、记着别的主公钥或者别的链，一律先重置交叉签名（`not_reset`、`CROSS_SIGNING_NOT_RESET`），秘密没了也算，自己没有更换过的恢复的手机也算；本机读到过的担保记下，只留在本机，秘密没了照样算，所以服务器删掉或者弄坏秘密只能让还没读到过它的手机把更换再做一遍（第 4 到第 7 步），每台最多一遍，只影响可用性（U2）；每次发布之前把主公钥连同链记进秘密；自查是 `not_reset` 时不出示当面核对的二维码，先把更换做完（复核的建议 1）；本机没有在做更换的手机遇到 `not_reset` 时把更换做完，第 4 到第 7 步一步不少，不看密钥存储里是什么样子，备份和记录密钥也换新的；换上新的记录密钥之前对方记录一概不读，不按它登记、不补记忆，之前读过的作废（`ROTATION_UNFINISHED`；接续的复查 N1），做完时也不原样重新封装；联系人看到链 `extended` 而主公钥没变一律警告，不能确认。这条规则只管主公钥：一起摆回、或者单独摆回的备份密钥和记录密钥见 U1 | 替身 `a_phone_restored_without_the_chain_secret_resets_cross_signing_first`（重放复核的攻击：秘密删掉、解不开、更早的值、别的主公钥、别的链，恢复的手机和更换了一半的手机都答 `not_reset`；规则改回“没和更短的链一起发布过”时这一例不通过）、`a_vouch_read_once_outlasts_the_next_rotation`、`a_vouch_is_for_its_own_chain_only`、`publishing_writes_the_vouch_back`（接续的复核第 2、3 条：读到过的担保记下，担保只对它的那条链，发布时把主公钥写回秘密）、`a_vouch_read_once_is_for_its_own_master_key_only`、`a_later_vouch_replaces_the_one_remembered`（接续的复查 N4：担保也只对它的那把主公钥，后读到的替换先前的；规则的八个变异各有一例不通过）、`a_phone_that_finishes_a_rotation_takes_nothing_from_peer_records`（复查 N1 的探测反过来：恢复的手机自查之前从摆回来的记录密钥封的记录记下的东西，自查是 `not_reset` 时作废，做完之前读写记录都答 `ROTATION_UNFINISHED`，换上新的记录密钥之后之前的记录读不到、什么也没留下；这一条的十一个变异都由它抓到）、`a_rotation_is_declared_only_after_cross_signing_is_reset`、`the_key_scanned_from_an_unbound_key_identity_waits_for_its_first_declaration`；`usir-types` 的 `verdicts_and_actions` |
| T29 | 凭新的助记词恢复的手机用上别人拼出来的链：拿着某把旧密钥的人签“旧密钥到自己的密钥”“自己的密钥到本人当前的密钥”两份，得到另一条以本人当前密钥结尾的有效的链，之后本人发布的声明在联系人那里都是 `forked` | D 加 A | 自己的链只取本机、密钥文件、备份、秘密 `org.usir.identity_chain`（只加密在新口令的密钥下面）和资料里由当前密钥签名的声明；发布之前同 T28：秘密里没有记着这条链和账号现在的主公钥（包括秘密没了、解不开、`master_key` 是空的），照 T28 把更换做完，先重置交叉签名再发布 | 更换和恢复的流程在第三阶段实现，测试随之补上；替身的 `copy_key_identity_from` 代表从这几处取回，`a_phone_restored_without_the_chain_secret_resets_cross_signing_first` 是恢复的手机遇到被删掉或者弄坏的秘密 |

## 没有解决的问题

- U1（重要，还没有挡住；停工期间接续的审核代理对这一版的复核，第 1 条，2026-12-19。请 WP3、WP4、WP5 和审核线程一起定）更换密钥的第 2 步把密钥存储里现有的秘密都复制到新口令的密钥下面（C2 的 `add_recovery_key`）：旧主密钥的三把私钥、旧的密钥备份密钥、旧的记录密钥。密钥存储没有版本，每个秘密是一条账号数据，服务器能把它们单独或者一起摆回第 2 步时的样子，连同旧的备份版本；读密钥存储的设备读到的就是这些旧值，而拿着旧种子的人（D 加 A）都有。这不只是凭新助记词恢复的手机：照 sealed-record.md“总用秘密存储里的那把”，每一台设备都跟着用上摆回来的记录密钥，做了这次更换的那台也在内，不用等它恢复，它之后的记录旧种子读得到、写得出；密钥备份也一样，正在用的手机看到服务器给出另一个当前版本、密钥又在密钥存储里时该怎么做，约定里还没有写。T28 的规则只管主公钥。已经写进约定的：自查是 `not_reset`、本机没有在做更换的手机把更换做完，第 4 到第 7 步一步不少，不看密钥存储里是什么样子，备份和记录密钥都换新的；换上新的记录密钥之前对方记录一概不读，不按它登记、不补记忆，也不用那把记录密钥封装（`seal`、`unseal`、`remember_peer_record`、`set_up_record_key` 答 `ROTATION_UNFINISHED`），自查之前已经读过的，按记录做的登记和补进的记忆一并作废，已有历史的私聊交 `Registration::Lost`；做完时也不原样重新封装，之前的记录读不到，照样交 `Lost`（identity.md 的自查表和“更换密钥的做法”最后一条；接续的复查 N1，替身 `a_phone_that_finishes_a_rotation_takes_nothing_from_peer_records` 演示了记忆的一半，登记的一半在 WP5，替身没有登记）；更换停在第 5 步之前、更换的手机又丢了的情形，也因此换得掉旧的备份密钥和记录密钥。还没有挡住的：
  - 混合的重放：交叉签名和 `org.usir.identity_chain` 留在最后的样子，只把 `m.megolm_backup.v1`、`org.usir.record_key` 和当前的备份版本摆回第 2 步时的样子。自查是 `published`，手机没有办法看出来，做了这次更换的那台也一样：之后的房间密钥传进旧种子打得开的备份；记录密钥用的是旧种子也有的那把，读得到他写的假登记，更换之后开的私聊也一样（对方是常规账号时服务器再把对方的主公钥换成假登记里的，私聊不提示地继续，同 R16），真的记录反而读不到、可以改写。
  - 重置通过之前：自查表里 `not_reset` 排在 `not_held` 之后，手机这时持有旧主密钥的私钥、由它签过。服务器用旧的自签名密钥签进来的设备算本账号交叉签名过的设备，收得到房间密钥（`KeyRecipients::CrossSignedDevices`）和记录密钥；旧的用户签名密钥签过的主公钥算 `verified`，`Registration::Lost` 不问用户。这段时间里手机自己也在用旧的：C2 的 `recover` 取回交叉签名私钥的同一次调用就取回备份密钥、打开备份（WP3），所以从恢复起房间密钥就传进旧种子打得开的备份，做完更换之后这些也收不回来；别的设备给的记录密钥，只要那台设备由旧的自签名密钥签过，手机也收（sealed-record.md）。重置要经服务器的二次验证，拖多久由服务器定。
  - 替身没有备份密钥，记录密钥一个账号只有一个值，第 4 到第 7 步也不在替身里，演示不了这几种重放。
  做法要盖住的，除了上面两样：第 4 到第 7 步做完之前，不往本机没有建的备份版本上传，不收别的设备给的记录密钥（复查 N2）。请各线程考虑：新的备份版本和新的记录密钥不需要二次验证，可以挪到重置之前，这一段就不由服务器拖了。复核建议的做法：`org.usir.identity_chain` 在主公钥之外记下这条链上建立的密钥备份的公钥和记录密钥的 `kid`，第 5 步建立它们时、用之前写进去；手机只用这个秘密和本机的链一起记着的，或者本机自己在这条链上建立的，别的都算更换之前的东西。另一种做法：更换之前的秘密不按原名留在新密钥下面，只放进一个做完更换就删掉的过渡秘密。恢复时先读这个秘密，再让 `recover` 导入；没有担保的交叉签名身份不导入、不签名，手机直接去重置，重置做完之前不发房间密钥和记录密钥、不算 `verified`（C2 的 `recover` 要跟着改，WP3）。替身要有按账号的备份密钥和摆得回去的记录密钥，重放测试改成恢复的手机最后用的备份密钥和记录密钥都不是摆回来的，另加一例混合的重放。

- U2（一般，只影响可用性；同一复核的第 2 条留下的部分。请 WP4 和 WP3 定）更换的第 2 步把新的链只写在新口令的密钥下面（`set_secret_under`：那就是这个秘密唯一的一份），还用旧口令的设备从此读不到 `org.usir.identity_chain`，服务器接受更换（第 3 步）之前，或者第 3 步一直不成时（链满了、手机在那之前丢了），都是这样。读到过担保的设备记着它，照常发布，不为此重置交叉签名（发布的第 4 个条件，替身 `a_vouch_read_once_outlasts_the_next_rotation`）。还剩两处：
  - 没读到过担保的设备（这段时间里凭旧助记词刚恢复的）自查是 `not_reset`，照自查表把更换再做一遍（第 4 到第 7 步：重置交叉签名，换备份版本和记录密钥，已有历史的私聊逐个问用户），联系人多看到一次“对方重置了加密身份”。它要删的“旧密钥的描述和密文”，在它看来唯一的另一把就是更换的手机新口令的那把：删掉之后，更换的手机第 4 步发现新密钥下面缺了副本（`USIR_MATRIX_RECOVERY_INCOMPLETE`），要回到第 2 步重做。服务器删掉或者弄坏这个秘密，也能让刚恢复的手机这样，每台最多一遍：做完之后它自己就有担保了。两台都没读到过担保的设备同时答 `not_reset` 时谁去做，也还没有定。
  - 这段时间里还用旧口令的设备一发布，就把主公钥连同自己的链写进这个秘密（`set_secret`：写在默认的、还是旧的那把密钥下面，同时删掉别的密钥下面的副本），新口令的密钥下面那份新的链就没了；更换的手机要是在第 5 步之前丢了，凭新助记词恢复的手机取不到自己的链。服务器扣下声明，就能让那台设备在这段时间里发布。
  可以考虑的做法：一条链一个秘密名（比如 `org.usir.identity_chain.<n>`，n 是更换的次数），第 2 步写新的名字，旧的那个照样留在旧密钥下面；或者 C2 加一种只写在一把密钥下面、别的密钥下面的副本照留的写法（WP3）。`org.usir.identity_chain` 的 Schema 还没定（进度页下一步第 4 条），改名字的代价现在最小。替身的 `known_gap_the_next_rotation_hides_the_vouch_from_a_device_that_never_read_it` 写的是该有的结果，现在不通过，标成 `ignore`。

## 接受的剩余风险

- R1 拿到旧密钥的人，在联系人还没见过本人的新密钥之前，给他看一条从旧密钥延长出去的链：没有见过新密钥的人分辨不了（R04-13）。App 在备份和更换密钥的界面说明这一点。
- R2 旧密钥泄露，同时原账号的服务器不诚实，或者冒充者抢在本人之前用泄露的密钥更换：重新核对原账号也分辨不了。
- R3 更换密钥收不回旧种子在更换之前已经能解开的东西：旧版本的密钥备份、旧的对方记录，以及更换之前登录过的人手里的密文。旧备份里已有的 Megolm 会话，在各自轮换之前，之后的消息也解得开，所以更换时 App 丢弃自己的外发会话，别人的会话按各自的规则轮换。旧种子在更换之前不只解得开对方记录，也写得出（见 R16）。更换之后旧种子不能登录；之后的备份和记录它本来解不开、写不出，但服务器能把第 2 步复制到新口令密钥下面的旧备份密钥和旧记录密钥再摆出来，读密钥存储的设备都会用上，凭新助记词恢复的手机和做了这次更换的那台都一样，这一处还没有挡住（U1）。更换密钥的界面说明这一点（R04-13 要求说明的两点之外的第三点）。
- R4 服务器扣下声明时，对方第一次联系看到的是“没有绑定”。Ak 定了不能私聊和邀请，当面扫过对方手机上的二维码之后才可以，所以剩下的是可用性：扣下声明的服务器让第一次联系必须当面核对。App 建好交叉签名之后立刻发布声明，写完读一遍，并定期自查，减少正常情况下的“没有绑定”。
- R5 根 ID 是 160 位，抗碰撞是 80 位。碰撞只能撞出攻击者自己的两把根密钥，而链的比较看整条公钥序列，结果是 `forked`，没有实际影响。
- R6 显示和输入助记词时，看得到屏幕或剪贴板的人（攻击者 F）就拿到了种子。界面上的防护（不进剪贴板、截屏提示）归 WP7。
- R7 服务器可以拒绝更换密钥、拒绝登录、删号：服务器对可用性是可信的（R04-08），身份随之失效。
- R8 只从服务器恢复的 App 没有自己的记忆。对方记录带着 `declaration_ts`，恢复之后摆回来的旧声明是 `replayed`。剩下的是：服务器可以把对方记录换回同一个房间更早的一份（密封绑定房间、账号和用途，不绑定时间），只从服务器恢复的 App 分辨不了；之后看到的新链和新主公钥是 `extended`、`changed`，要用户确认，不会悄悄接受。
- R9 同一个根 ID 在不同服务器上的账号，谁都认得出是同一个人：账号 ID 里的根 ID 相同。这是设计要的（换了服务器联系人要认得出），App 在用同一个身份注册另一台服务器时说明。
- R10 更换过密钥之后，只凭新的 12 个词到不了别的服务器：新密钥推导不出账号 ID，要带着链证明根 ID，而 C3 的注册现在还不收链。换服务器靠密钥文件或备份里的链，等注册收链之后才做得到。
- R11 服务器把整个私聊藏起来（不同步这个房间），App 就看不到已有的历史，新开的私聊按第一次见到处理（T26 管不到）。这时对方的主公钥被换掉，只有用户自己的交叉签名核对过的和当面核对能发现。
- R12 拿着已经换掉的根密钥的人不需要服务器配合就能制造争议：在别的服务器上注册，再换到自己的密钥，没有确认过本人那次更换的联系人只要核对他一次（一个邀请就够），本人的账号对这个联系人就是 `forked`，只有当面核对能结束（#294 复核的建议 8）。冒充不了本人；对只在网上认识的联系人，争议实际上结束不了。Matrix 的用户验证拿不到对方的当前密钥，所以结束不了争议。
- R13 当面核对的结果只记在本机。“没有绑定，已当面核对”的私聊在换了手机或者只从服务器恢复之后要重新见面，争议也一样（#294 复核的建议 6）。以后可以考虑让它跟着对方记录走，或者同时用交叉签名给对方的主公钥签名；后者恢复之后只看得出主公钥核对过，看不出是不是当面，要另外定。
- R14 重置交叉签名和发布新声明之间，记得这个根 ID 的联系人看到 `master_key_mismatch`。App 显示“对方正在更新”，一分钟后再核对，这期间按警告处理（#294 复核的建议 7）。服务器可以把这个状态拖长（不给新声明），那就和扣下声明一样是警告。
- R15 更换密钥第 5 步，从 `reset_key_backup` 到 `delete_other_key_backups` 返回之间丢了这台设备，还没传进新版本的密钥备份的会话别的设备就取不回了：恢复只认服务器上当前版本的备份密钥，新版本一建好，旧版本就不是当前版本（WP3）。窗口是上传本机会话的时间，一万个会话大约十几到几十秒；同一台设备重启之后接着传。另外，移得过去的只是这台设备同步过的房间的会话，它登录之前就离开的房间的会话随旧版本删掉。
- R16 更换密钥救不回更换之前被改写的对方记录（审核线程对后续修改复核的一般 1）。更换之前，拿着旧种子的人也持有记录密钥（它就在旧口令的密钥存储里），附加数据里的用途、账号和房间又都是公开的，他能给任何一个私聊封出一份假的登记，由服务器放进账号数据，或者趁接管还没完成时自己用访问令牌写进去。更换第 5 步换了记录密钥，旧密钥封的记录从此读不到，但那一刻已经在服务器上的假记录会被读出来、用新密钥重新封装：只从服务器恢复的手机只有记录可用，有本机记忆的手机里来自第一次见到的记忆也早已让位给它，之后它和真的登记分不出来。对方是常规账号或者其他服务器的账号时，登记的主公钥就是全部的依据：假登记写服务器控制的主公钥，服务器再把对方的主公钥换成它，核对是“没有异议”，登记也对得上，私聊不提示地继续；对方是密钥身份时好一些，声明要对方的当前密钥签名，假登记只能让它对不上，或者配合对方泄露过的旧密钥。应对：有本机记忆的手机按本机的登记重新封装，不拿服务器上的记录覆盖（identity.md 第 5 步）；更换密钥的界面说明，更换之前登记的联系人可能被拿到旧助记词的人改过，重要的联系人请当面核对。还可以再加固两层，由 WP4 和 WP5 再定，这一版不做：有本机记忆的手机收到一份不是自己写的、又和记忆不一致的记录时，不直接让第一次见到的记忆让位，先问用户；更换之后，把来自记录、本机没有确认过的登记标成要重新确认一次。
- R17 只从服务器恢复时，服务器可以摆回同一把口令密钥下面更早的密钥存储内容（和 R8 是同一类，对象换成了自己的交叉签名身份；审核线程对后续修改复核的建议 9）。更换过密钥的账号，摆回更换之前的那一套交叉签名，它的声明由 T28 的规则挡住（秘密里没有记着这条链和这把主公钥就先重置），重置通过之前这一套还在用；一起摆回的备份密钥和记录密钥还没有挡住（U1）。更换之后又在同一条链上重置过交叉签名的账号（比如自查是 `foreign` 之后），和没有更换过、只重置过交叉签名的账号一样：恢复出来的会是重置之前的那一套，联系人看到一次变更；那次重置要是因为主密钥的私钥泄露了（`foreign`），摆回来的正是泄露的那一把。联系人一侧记下被换掉的主公钥、之后它回来按警告处理的那一层（复核重要 1 末尾的建议）这一版没有做，做的话要把“换掉的主公钥”记得宽一点，不只是更换时换掉的，这两种都一并挡住。

## 第一阶段之内补进来的部分

- 停工期间接续的审核代理对上面那一批修改的复查（2026-12-19）：N1，自查是 `not_reset`、本机没有在做更换的手机换上新的记录密钥之前不读对方记录，之前从记录得来的作废（T28、U1）；N2，摆回来的记录密钥和备份密钥每台读密钥存储的设备都会用上，重置之前手机自己也在用旧的（U1、T12、R3、R17）；N3，秘密没了的代价是把更换再做一遍（T28、U2）；N4，担保只对它的那把主公钥（T28 的测试）。
- 停工期间接续的审核代理对这一版的复核（2026-12-19）：第 1 条，第 2 步复制过去的旧秘密不只有主密钥的私钥，`not_reset` 的手机把更换做完、备份和记录密钥换新的，R3、R17、T12、T28 改了说法，没有挡住的写成 U1；第 2 条，本机读到过的担保记下（T28），剩下的写成 U2；第 3 条，替身补了钉住发布规则的两例测试。
- 审核线程对后续三组修改的复核（重要 1 条、一般 2 条、建议 10 条）：重要 1 写成发布的正面规则，秘密 `org.usir.identity_chain` 没了也先重置交叉签名（T28、T29，替身的重放测试）；一般 1 是 R3 和 R16；建议 1 是 T28 里不出示二维码的一条，建议 9 是 R17；一般 2 见 [wp4-links.md](wp4-links.md) 的 T5、R1、R2。
- #294 复核的重要 1 用两层一起堵住（T27）：声明加主密钥的签名（`master_sig`），当面核对按二维码里的当前密钥核对链；一般 2、3、6 和建议 1、2、5、9 落实在替身和 C2 里，建议 3 和一般 7 写进了“更换密钥的做法”（T28、T29），建议 6、7、8 是 R13、R14、R12。
- 链接和二维码（#181 的评审）已经写成 [wp4-links.md](wp4-links.md)：按入口区分能做什么，迁移二维码的地址限制、连接前确认和新手机的公钥，第三方登录回调的保护范围，服务器名只认小写（#250 复核的建议 7），密钥身份的用户二维码带当前密钥（T17）。
- 持有证明和单独的更换声明的按原文核对样例，Rust 的 `verify_rotation_proof_text`（#250 复核的建议 6）。
- 真实的 `IdentityProvider` 和替身共用的一致性测试：上表里替身的测试随之也对真实实现跑。
- 设备验证、备份文件、密钥文件、面对面迁移和从服务器恢复：随各自的格式和验证报告 09 一起写。

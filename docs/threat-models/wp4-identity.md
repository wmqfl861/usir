# WP4 威胁模型：密钥身份、身份声明和更换链

- 负责方：wp4
- 范围：密钥身份的种子、助记词和推导，身份声明和它的发布，更换链，联系人一侧的记忆和核对的结论，密钥登录和二次验证的签名，更换密钥和它的持有证明，凭助记词恢复。备份文件和密钥文件见 [wp4-backup.md](wp4-backup.md)；设备验证、面对面迁移在第一阶段之内补进来（见文末）；链接、二维码和它们的入口见 [wp4-links.md](wp4-links.md)。登录、接管和服务器一侧的检查见 [WP1 的威胁模型](wp1-login.md)，私聊协议见 WP5 的。
- 依据：C7 的 [identity.md](../../contracts/formats/identity.md)、[signing.md](../../contracts/formats/signing.md)、[account-id.md](../../contracts/formats/account-id.md)、[oidc-nonce.md](../../contracts/formats/oidc-nonce.md)、[sealed-record.md](../../contracts/formats/sealed-record.md)；C2 的 `IdentityProvider`（`core/usir-types/src/identity.rs`）；C3 的密钥接口（`contracts/http/client-auth.yaml`）；C4 的对方记录（`org.usir.dm.peer`）；审核线程对 #165、#205 的设计级评审，对 #250、#294 的复核，对后续三组修改（加密记录、链接、#294 复核的修改）的复核，和 2026-12-22 与 WP3、WP4 一起定下的更换密钥的做法；停工期间接续的审核代理的复核（2026-12-19）；评审线程对 #521、#551 的意见（2026-12-22）；Ak 对“没有绑定”的决定（2026-12-17）和“只认当面扫码，比对表情不算”的决定（2026-12-19）
- 日期：2026-12-22

## 要保护的资产

| 编号 | 资产 | 为什么要紧 |
| --- | --- | --- |
| S1 | 种子和身份私钥（根密钥和当前密钥） | 拿到就能以这个身份登录、签声明、更换密钥；种子还推导出密钥存储的口令 |
| S2 | 账号 ID 和身份的绑定：账号 ID 里的 32 个字符（根 ID）由根公钥算出 | R04-09：联系人的 App 不依赖服务器就能核对身份 |
| S3 | 身份声明的绑定：身份公钥和这个账号的交叉签名主公钥 | 联系人据此认定对方的加密身份，防止服务器调包主公钥 |
| S4 | 联系人一侧的记忆：每个根 ID 接受的链和它的来源、没有确认的延长、争议，每个账号接受的主公钥和 `ts`；常规账号和其他账号里用户认可过的主公钥 | 记忆错了，本人会被当作冒充，冒充者反而一直显示一致 |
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
| T3 | 服务器换掉密钥身份的交叉签名主公钥（常规账号见 T32） | A | 声明绑定主公钥，和实际的不一致是 `master_key_mismatch`；主公钥按账号记，链相同而主公钥变了一律要用户确认；本人的 App 自查，账号的主公钥不是本机持有私钥的那一把时是 `not_held`：警告，绝不为它发布声明，当面核对的二维码里也不放它；资料里有本机没做的更换时是 `leaked` 或 `foreign`，不管它绑定哪把主公钥、本机这时能不能发布都最先报出来，告诉用户，再重新发布：发布会把它盖掉，过后查不出来 | `declarations.json` 的 `master-key-mismatch`、`bound-to-another-master-key`；替身 `a_new_master_key_needs_a_confirmation_and_an_old_one_warns`、`only_a_device_holding_the_cross_signing_keys_publishes`、`the_own_declaration_is_checked_against_the_chain_and_cross_signing` |
| T4 | 服务器扣下声明，再换上自己的主公钥 | A | 没有声明而根 ID 没有记忆是“没有绑定”：界面上和已绑定的分开，不当作按账号 ID 核对过，不能私聊，不能邀请，它发来的私聊邀请也不接受，确认不了，当面扫过它手机上的二维码之后才可以（Ak 2026-12-17 定；只认当面扫码，Matrix 的用户验证隔着网络比对表情不算，Ak 2026-12-19 定），只对那一把主公钥有效；扫到的当前密钥记下，之后第一次见到的声明拿它比较，链上没有它是 `forked`；账号没有主公钥时不能私聊；根 ID 有记忆时，声明没了或无效一律警告，当面核对代替不了；取不到资料是错误，不当作没有声明；链接扫进来的 `@k` 账号没有有效声明不标为已核对 | 替身 `a_missing_declaration_warns_only_when_the_root_id_is_known`、`the_key_scanned_from_an_unbound_key_identity_waits_for_its_first_declaration`、`a_profile_that_cannot_be_fetched_is_not_a_missing_declaration`；`usir-types` 的 `verdicts_and_actions` |
| T5 | 链相同的旧声明连同旧主公钥一起被摆回来 | A、D | 声明的 `ts` 给链相同的声明分新旧，每次发布都比以前的大；上一份只取本机记下的和资料里同一条链、核对通过的声明，服务器推不动；每个账号记住接受的 `ts`，链相同、`ts` 不更大而主公钥不同的是 `replayed`，警告且不能确认；对方记录带着 `declaration_ts`，只从服务器恢复的 App 也认得出 | 替身 `a_new_master_key_needs_a_confirmation_and_an_old_one_warns`、`a_declarations_ts_follows_only_the_key_identitys_own`、`a_restored_phone_recognises_an_old_declaration_from_the_record` |
| T6 | 拿到旧密钥的人出示一条从旧密钥延长出去的链，或者先摆出来让记忆跟着变 | D | 记忆只在第一次见到、用户确认显示给他的内容、当面核对、读到对方记录时变；`extended` 一律要确认，确认之前什么都不接受，主公钥没变的 `extended` 一律警告（App 每次更换都先重置交叉签名）；见过的延长记下来，比它短的是 `shorter`，和它走向不同的是 `forked`，从此有争议，只有当面核对能结束；同一份声明每次读出的结论相同；`forked` 时提醒用户链上的密钥已经泄露 | 替身 `contacts_are_checked_against_what_is_remembered`、`an_unconfirmed_extension_moves_nothing_and_a_second_one_is_forked`、`the_same_declaration_reads_the_same_each_time`、`verifying_in_person_is_the_way_past_a_wrong_memory`、`a_rotation_is_declared_only_after_cross_signing_is_reset`；分辨不了的情形见 R1、R2 |
| T7 | 拿已经换掉的旧根密钥在别的服务器上注册，冒充本人换了服务器 | D、E | 链按根 ID 记，它的链比接受的短，结果是 `shorter`；同一个根 ID 出现在别的账号上时，先重新核对记忆里的账号，让那里的更换先算数，全部核对完再看各自的结论，先核对哪一个都一样；核对不了或者结论是警告就告诉用户没能核对（`rechecked` 是 false）；`same` 和 `extended` 也只是认出“可能是本人”，请用户确认，确认不转移已核对的状态，也不改私聊的登记 | `chain_compare` 的样例；替身 `the_root_id_on_another_account_is_only_recognised`、`a_retired_key_on_another_account_warns_whoever_saw_the_rotation`、`a_rotation_on_one_account_counts_against_the_others`；他在那里再更换造成的争议见 R12 |
| T8 | 恶意服务器自称是另一台，把那台的挑战转给 App 签，拿去那台登录并接管账号；第三方登录的令牌同理 | C | 签名和随机数里的服务器名由 App 自己确定（用户选定或输入的、官方的常量），`server_info` 报的名字只用来核对，不一致就中止；输入的是接口地址时反向核对，整体比较协议、主机和端口，带用户名的地址拒绝；一律小写；只签 App 自己经这个地址取到的挑战 | `key-login.json` 的 `other-server`；Rust `the_app_signs_only_lower_case_server_names`；替身 `key_logins_are_signed_for_the_accounts_server_with_the_current_key`；App 一侧“自报另一个名字时不签”的测试在 WP3 的 `AuthApi` |
| T9 | 把登录的签名当二次验证的用，或者反过来 | C、A | 二次验证用单独的 `ctx`（`usir:key-reauth:v1`），互相核对都是 `wrong_ctx` | `key-login.json` 的 `reauth-signature`、`key-reauth.json` 的 `login-signature`；Rust `logins_and_second_verifications_do_not_pass_for_each_other`；Python 同名测试；替身 `second_verifications_are_signed_apart_from_logins` |
| T10 | 让用户签下一个别人起头的二次验证，比如网页上显示的二维码其实是注销 | A、C、E | 签名里带用途（`purpose`），服务器比对 `reauth/start` 时的用途；App 先向用户说明用途，只签认得的用途；只签 App 自己从 `reauth/start` 取到的 `reauth_id`，服务器名取密钥身份的账号 ID 里的；这一版没有扫码确认，以后要做单独定格式、单独评审 | `key-reauth.json` 的 `other-purpose`、`unknown-purpose`、`other-reauth-id`、`tampered-purpose`；只签自己取到的由 WP3 的 `AuthApi` 测 |
| T11 | 把登录得到的 Google 或 Apple 身份令牌拿去做二次验证，或者反过来 | A、C | 二次验证的随机数用另一个标签 `usir:oidc-reauth:v1`，由 `reauth_id` 和服务器名算出 | `oidc-nonce/reauth.json`（每条都和同样输入的登录随机数不同）；Rust `oidc_nonces`；Python `test_oidc_reauth_nonces` |
| T12 | 更换密钥之后，拿着旧种子的人仍然解得开新的秘密，或者还留在账号里；或者服务器把更换之前的旧值（交叉签名私钥、备份密钥、记录密钥，他都有）摆回密钥存储，让设备接着用 | D 加 A | 旧值从头到尾不写到新口令的密钥下面（identity.md“更换密钥的做法”的总规则）。每份密文绑定加密它的密钥和秘密的名字，没有这把密钥的人造不出新的、也挪不了地方；账号数据没有版本，也没有真正的删除，写过一次的服务器随时能摆回来，从没写过的它摆不出来。所以读密钥存储的设备不用认读到的是新是旧，安全也不靠最后删掉旧密文。做法：先建新的密钥存储密钥，它下面只写过渡秘密 `org.usir.key_rotation`（新的链，和旧的备份密钥，后者只用来下载旧的备份）；服务器接受之后重置交叉签名，只写三把新私钥；重置完成之后才生成新的备份密钥和记录密钥，因为重置之前设备还认旧的自签名密钥签过的设备，会把它们发过去；换私钥时清掉本机以前的信任（T30）。从提交之前到新的声明发布之后，做更换的手机不发加密消息、不往旧的备份上传房间密钥（到新的版本建好为止）、账号的别的设备来要房间密钥也不给、不生成也不收新的备份密钥和记录密钥、不采信旧的用户签名、不核对设备、不出示当面核对的二维码；新的备份密钥和记录密钥等到账号现在的主公钥就是本机这次重置生成的那一把、三把私钥本机也都持有才生成，只看主公钥换了没有、本机有没有它的私钥都不够：那一把可以是服务器编的，也可以是别人生成、再让旧手机把私钥送过来的；本机存着的旧记录密钥记着它属于哪把当前密钥，从接受起就作废。服务器接受更换时登出这个账号的其他设备、取消进行中的接管（C3，WP1）。中断不会把人锁在外面：新种子先存进本机，新助记词先备份核对，记下做到哪一步，每一步都能重做，任何时候都有一套助记词既能登录又能打开密钥存储。重置做成了没有，只看账号现在的主公钥是不是本机自己生成、提交之前就记下的那一把，对不上就从头重置：重置被拒绝之后，SDK 可以从旧手机取来旧的三把私钥，服务器也可以给账号换上别人生成的一套公钥，再让旧手机把私钥送过来。联系人把 `extended` 加主公钥变了当作同一次更换，提示一次 | 替身 `whatever_the_server_shows_nothing_from_before_a_rotation_is_used`（连着更换两次，每一步之后把写过的每一份在它自己的名字下面任意组合摆回去或者藏起来：正在用的手机、刚做完更换的手机和凭新助记词恢复的手机，用上的主密钥、记录密钥和链没有一样是更换之前的）、随机走法 `identity::tests::walk`（同一个操作里两次回答不一样、几台手机互相接手、第一次没做完又换一次）、`the_record_key_from_before_a_rotation_counts_as_none`、`a_phone_restored_halfway_finishes_the_rotation`、`no_user_signature_counts_halfway_through_a_rotation`；替身里没有备份密钥（它归 `CryptoGateway`），新密钥下面的每一份密文解开来都不是旧值这一条，随 WP3 的更换方法用一致性测试补；服务器一侧登出其他设备、取消接管：WP1 的 `test_rotation.py` 和 `server/synapse-modules/tests/integration/test_synapse.py::test_a_key_rotation_logs_the_other_devices_out`；App 一侧的更换在第三阶段实现，测试随之补上；收不回来的部分见 R3 |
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
| T26 | 服务器删掉或弄坏对方记录（或者删掉记录密钥那个秘密），再换上自己的主公钥：只从服务器恢复的 App 当作第一次见到，悄悄接受，还按它写一份新记录 | A | 已有历史的私聊读不到记录（没有，或者 `Unreadable`、`NewerFormat`、`OtherRecordKey`，或者 `NO_RECORD_KEY`，更换之后还没有新的记录密钥时也是它），或者读到的记录 `source` 是 `membership` 时，把 `Registration::Lost` 交给 `IdentityCheck::action`：结论再好也先问用户，主公钥已由用户自己的交叉签名核对过的除外；用户确认之后才重写，`NewerFormat` 和 `OtherRecordKey` 的不改写 | `usir-types` 的 `verdicts_and_actions`、`regular_and_other_accounts_depend_on_the_registration`；私聊一侧由 WP5 测 |
| T27 | 当面核对时，服务器摆出拿旧密钥签、绑定本人**真实**主公钥的分叉声明，让当面核对把它当作本人的链接受下来，之后本人自己的声明反而成了 `forked`（#294 复核的重要 1） | D 加 A | 声明另由交叉签名主密钥签名（`master_sig`，先于主公钥的比较核对），拿着旧密钥的人没有主密钥的私钥，绑不了本人的主公钥，只能让服务器换上自己的，当面核对时和本人手机上的对不上；二维码还带着本人的当前密钥，`verify_in_person` 只接受以它结尾的链，所以更换做到一半、拿着旧种子的人持有旧的主密钥时也签不出来 | `declarations.json` 的 `forked-with-the-real-master-key`、`master-sig-*`；替身 `an_unconfirmed_extension_moves_nothing_and_a_second_one_is_forked`、`verifying_in_person_is_the_way_past_a_wrong_memory` |
| T28 | 更换做到一半（服务器接受之后、重置之前），拿着旧种子的人持有旧的主密钥，签一条延长的链配旧的主公钥；或者让本人的手机自己发布这样一份：手机在这时恢复，或者更换做完之后服务器把交叉签名公钥和账号数据摆回更换做到一半时的样子（审核线程对后续修改复核的重要 1） | D 加 A | 链不为空时，签新的声明之前要从当前种子的口令打得开的密钥下面读出账号现在的主密钥的私钥（发布的第 4 个条件）。旧的主密钥从不写在那里（T12），所以读得到就是这条链上生成的；本机的存档里有没有这把私钥不算数，更换做到一半的手机存着的正是旧的那把。读不到就不发布（`CROSS_SIGNING_NOT_RESET`、自查的 `not_reset`）：正在做更换的手机接着做第 5 步，没有在做的（凭新助记词恢复的）从第 4 步起做完，缺的都新生成；取回交叉签名时的每一种错误怎么办，见 identity.md“恢复”的表。连不上服务器或者服务器报错不算读不到，稍后重试。签好的声明原文留在本机，还合用就原样再写，不重新签，也不读密钥存储：服务器把声明和密文一起藏起来，也逼不动正在用的手机重置，只能让刚恢复的手机多做一次。`not_reset` 时不出示当面核对的二维码（复核的建议 1）。联系人看到链 `extended` 而主公钥没变一律警告，不能确认 | 替身 `a_rotation_is_declared_only_after_cross_signing_is_reset`、`the_own_declaration_is_checked_against_the_chain_and_cross_signing`、`a_phone_restored_halfway_finishes_the_rotation`、`hiding_everything_makes_no_phone_in_use_reset`、`a_rotation_under_way_changes_nothing_for_the_phones_on_the_old_key`（更换还没被接受时，还用旧助记词的手机照常发布，不受影响）、`the_key_scanned_from_an_unbound_key_identity_waits_for_its_first_declaration` 和 T12 的穷举；T12、T28、T29 这些规则的 15 个变异各有测试不通过；`usir-types` 的 `verdicts_and_actions` |
| T29 | 凭新的助记词恢复的手机用上别人拼出来的链：拿着某把旧密钥的人签“旧密钥到自己的密钥”“自己的密钥到本人当前的密钥”两份，得到另一条以本人当前密钥结尾的有效的链，之后本人发布的声明在联系人那里都是 `forked` | D 加 A | 自己的链按顺序只从三处取：秘密 `org.usir.identity_chain`、过渡秘密 `org.usir.key_rotation`（两个都只看当前种子的口令打得开的那一份，别人写不出），和资料里由当前密钥签名的声明；三处都没有才用密钥文件和备份里的，它们在认证加密的明文里。读到的链逐份核对，从根密钥接到本机的当前密钥，不对就当作没有。发布之前同 T28 | 替身 `a_restored_phone_finds_its_chain`（三处的先后，不完整的和别人的链不用）；样例 `identity/own-chain.json`，Rust `own_chains`、`a_chain_is_read_only_for_the_key_identity_it_starts_from`，Python `test_own_chains_agree_with_a_second_reader`；App 的恢复流程在第三阶段实现，测试随之补上 |
| T30 | 重置交叉签名之后，以前比对过表情或者扫过码的旧手机还登录着（被人拿走了，或者服务器没有照办把它登出）：SDK 在本机另外记着对它的信任，它来要就把三把新的私钥和新的备份密钥交给它（评审线程用 matrix-sdk 0.20.1 确认成立）；它也可以先把一把旧的备份密钥放进秘密收件箱，让设备以后接着用 | D 加 A | 每次本机要换一套交叉签名私钥（重置，不论是不是更换密钥；或者凭恢复口令取回），C2 都在换上新私钥的前一刻取消进行中的设备核对、清掉本机对自己其他设备的本机信任，换好之后再看一遍，新写进来的也清掉，并在新建备份之前清空秘密收件箱（identity.md“换私钥时清掉以前的信任”）；之后只认新的自签名密钥签过的设备。收件箱要在换好之后清：换好之前，旧的自签名密钥签过的设备给的备份密钥 SDK 还收。更换期间不核对设备，免得又留下一份。WP4 自己发给别的设备的记录密钥只看自签名密钥的签名，不看本机信任 | 评审线程的 `after_reset.rs`（清掉之后旧手机什么也要不到；换好之前收下的备份密钥留在收件箱里），随 WP3 的重置方法收进 `core/usir-matrix/tests/`；替身的随机走法 `identity::tests::walk`（旧手机和新手机之间互相给私钥） |
| T31 | 服务器造一台设备，写上账号里真设备的 ID，用交接记录密钥的消息（`org.usir.device.record_key`）把自己的记录密钥塞给手机，以后读得到它封的对方记录，也写得出它相信的假记录；或者反过来，把自己的设备摆进设备列表，骗手机把真的记录密钥交给它 | A | 认的是账号的主公钥，不是设备 ID，而且只在本机持有这把主公钥的私钥时才认，这时它不靠服务器就知道哪一把是账号的（[sealed-record.md](../../contracts/formats/sealed-record.md)“交给别的设备”）。发：只发给这把主公钥签过的设备，加密的那一刻由 C2 再核对一次（WP5 的 #433）。收：只收这把主公钥签过的设备发来的，C2 按真正加密用的公钥找出是谁签的（WP3 的 #477、[ADR 0013](../adr/0013-senders-by-device-key.md)）；密钥身份的设备不用消息里的那一把，只重读秘密存储。刚核对过的新设备还没有私钥，分不清该不该收，先存着不用，等有了私钥再认，一把主公钥只留一条，最多 8 把。服务器编记录里的密钥编号让手机一遍遍打开秘密存储：同一个编号只重读一次，启动一次最多 16 个 | 真实实现 `core/usir-security` 的 `a_record_key_from_elsewhere_is_ignored`（用真设备 ID 的假设备、没有签过的设备、别的账号、服务器换上的身份）、`a_record_key_does_not_go_to_devices_of_another_identity`（列设备之前换掉身份）、`a_key_identitys_phone_looks_again_when_it_is_told`、`made_up_key_ids_do_not_open_secret_storage_without_end`、`a_record_key_waits_for_the_private_keys`；C2 的 `made_up_devices_are_told_from_real_ones`、`to_device_messages_need_the_identitys_signature` 和 `core/usir-matrix/tests/swapped_device.rs` |
| T32 | 服务器换掉常规账号（手机号、邮箱、密码、第三方登录）或者其他账号的主公钥。它们没有声明，看不出是本人重置了还是服务器换的；原来用户当面核对过、确认过的人换了主公钥，结论也只是“没有异议”，批准他入群时，保留期内的历史就加密给了换上去的那套身份（评审线程对 #551 的意见） | A | 给每个没有根 ID 的账号记住用户最后认可的主公钥（确认过的，或者当面核对过的），只在用户认可时变。现在用的不是它，结论就是“要确认”，私聊、邀请、批准和补交都先问用户；它们用的是同一个 `IdentityCheck::action`，不用各自记。又用回认可过的那一把时不再问，但是不算当面核对过。读不出这份记忆是错误，不当作没有。它随备份文件和面对面迁移走。没有认可过的见 R18 | 替身和真实实现共用的 `another_master_key_than_the_accepted_one_asks`、`a_master_key_used_again_is_not_verified_in_person`；`usir-types` 的 `regular_and_other_accounts_depend_on_the_registration`；真实实现 `core/usir-security` 的 `what_cannot_be_read_does_not_count_as_nothing`、`what_the_user_accepted_is_kept_by_these_names` |
| T33 | 手机被人拿走，本人重置了加密身份。拿着旧手机的人还持有原来的记录密钥，和服务器一起能给任何一个私聊封出假的对方记录，本人的下一台手机只从服务器恢复时照它登记对方，服务器再把对方的主公钥换成那一把，私聊不提示地继续。服务器也可以把原来的记录密钥摆回秘密存储，或者把重置之前发出的交接消息留到重置之后才送到，让手机接着用它（评审线程对 #521 的意见，用 `demo.rs` 重现） | D 加 A | 记录密钥属于账号的一把主公钥，在秘密存储、交接的消息和本机的存档里都和它写在一起；设备只用属于自己持有的那把主公钥的，持有的是哪一把看本机的私钥，不问服务器（[sealed-record.md](../../contracts/formats/sealed-record.md)“记录密钥”）。重置之后 `set_up_record_key` 生成新的，`RecordKeyChanged` 让私聊引擎按本机的登记重新封装全部记录。常规账号重置时要换新的恢复密钥或恢复密码，不然服务器能把重置之前的整套摆回来（R17）。更新的 App 写的记录密钥不用也不改写 | 替身和真实实现共用的 `the_record_key_from_before_a_reset_counts_as_none`、`a_record_key_of_a_newer_app_is_left_alone`、`another_record_key_is_an_event`；真实实现的 `a_record_key_from_before_a_reset_is_not_taken_from_a_device`、`a_key_identitys_record_key_of_a_newer_app_is_left_alone`；样例 `sealed/record-key.json`，Rust `record_keys_with_their_master_key`、Python `test_record_key_secrets_agree_with_a_second_reader`；私聊引擎的 `the_peer_records_are_written_again_under_another_record_key`、`a_record_that_was_sealed_before_the_key_changed_is_written_again`。App 不收原来的恢复密钥的测试随真实的 `SecurityApi` 写 |

## 接受的剩余风险

- R1 拿到旧密钥的人，在联系人还没见过本人的新密钥之前，给他看一条从旧密钥延长出去的链：没有见过新密钥的人分辨不了（R04-13）。App 在备份和更换密钥的界面说明这一点。
- R2 旧密钥泄露，同时原账号的服务器不诚实，或者冒充者抢在本人之前用泄露的密钥更换：重新核对原账号也分辨不了。
- R3 更换密钥收不回旧种子在更换之前已经能解开的东西：旧版本的密钥备份、旧的对方记录，以及更换之前登录过的人手里的密文。旧备份里已有的 Megolm 会话，在各自轮换之前，之后的消息也解得开：本人的外发会话更换时丢弃。别人的会话分两种：私聊里的，联系人确认“对方更换了密钥”之后，私聊引擎要先按新的主公钥登记这个房间的接收者规则，再存新的登记；规则换成另一条时，C2 丢掉自己在这个房间里的外发会话，之后的消息旧种子才解不开（登记由 WP5 做，还没有做；丢弃是 C2 的 `set_key_rule`，WP3 的 #402；做好之前私聊里的会话只按原来的规则轮换）；共同社群里的不动，仍按原来的规则轮换，轮换之前的消息旧种子还解得开。重置交叉签名通过之前，联系人的设备还认旧的自签名密钥：服务器配合的话，拿着旧种子的人能用它签进一台设备，联系人发来的消息这台设备也解得开；重置要经服务器的二次验证，这一段拖多久由服务器定，本人的手机这时不发消息。旧种子在更换之前不只解得开对方记录，也写得出（见 R16）。更换之后旧种子不能登录，之后的备份和记录它解不开、写不出，服务器怎样重放账号数据都一样（T12）。更换密钥的界面说明这一点（R04-13 要求说明的两点之外的第三点）。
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
- R15 更换密钥第 5 步做完之前丢了这台设备：旧版本备份里的会话，凭新助记词恢复的手机还能用过渡秘密里的旧备份密钥接着取。取不回来的剩四种：这台设备收到、还没传进任何一个版本的会话（窗口是上传的时间，一万个会话大约十几到几十秒；同一台设备重启之后接着传）；过渡秘密满了 8 项时去掉的最旧的那份备份里的，App 告诉用户；只有这台设备登录之前就离开的房间的会话，取回时只取本机同步过的房间，旧版本删掉就没有了（WP3）；服务器藏起过渡秘密或者删掉旧版本时全部取不回，它对可用性本来就是可信的。
- R16 更换密钥救不回更换之前被改写的对方记录（审核线程对后续修改复核的一般 1）。更换之前，拿着旧种子的人也持有记录密钥（它就在旧口令的密钥存储里），附加数据里的用途、账号和房间又都是公开的，他能给任何一个私聊封出一份假的登记，由服务器放进账号数据，或者趁接管还没完成时自己用访问令牌写进去。更换之后旧密钥封的记录谁都读不到了：做更换的手机按本机的登记重新封装，不拿服务器上的记录来覆盖；凭新助记词恢复的手机一份旧记录也读不到，已有历史的私聊逐个先问用户。剩下的是更换之前就有设备读过假登记的：来自第一次见到的记忆让位给记录，这份登记随第 5 步用新的记录密钥重新封装，之后和真的分不出来。对方是常规账号或者其他服务器的账号时，登记的主公钥就是全部的依据：假登记写服务器控制的主公钥，服务器再把对方的主公钥换成它，核对是“没有异议”，登记也对得上，私聊不提示地继续；对方是密钥身份时好一些，声明要对方的当前密钥签名，假登记只能让它对不上，或者配合对方泄露过的旧密钥。应对：更换密钥的界面说明，更换之前登记的联系人可能被拿到旧助记词的人改过，重要的联系人请当面核对。常规账号重置加密身份也一样，重置之前写下、已经被设备读进登记的假记录洗不掉。还可以再加固两层，由 WP4 和 WP5 再定，这一版不做：有本机记忆的手机收到一份不是自己写的、又和记忆不一致的记录时，不直接让第一次见到的记忆让位，先问用户；更换之后，把来自记录、本机没有确认过的登记标成要重新确认一次。
- R17 只从服务器恢复时，服务器可以摆回同一把密钥存储密钥下面更早的内容（和 R8 是同一类，对象换成了自己的交叉签名身份、备份密钥和记录密钥；审核线程对后续修改复核的建议 9）。更换之前的摆不回来，它们从没写在新口令的密钥下面（T12）。常规账号重置加密身份时要换新的恢复密钥或恢复密码，App 不收原来的（`USIR_SECURITY_RECOVERY_SECRET_REUSED`），所以重置之前的也摆不回来。剩下的是密钥身份没有更换密钥、只重置了交叉签名的（比如自查是 `foreign` 之后，或者凭助记词恢复时重建过）：口令由种子推导，没有变，服务器可以把重置之前的私钥、备份密钥和记录密钥整套摆回来，它们互相对得上，只凭助记词恢复的手机会接着用，联系人看到一次变更；那次重置要是因为主密钥的私钥泄露了（`foreign`），摆回来的正是泄露的那一把。有手机还在用时，服务器给账号摆回原来的主公钥，那台手机的自查是 `not_held`，会提醒用户。要彻底挡住，就更换身份密钥，口令随种子换。联系人一侧记下被换掉的主公钥、之后它回来按警告处理的那一层（复核重要 1 末尾的建议）这一版没有做，做的话要把“换掉的主公钥”记得宽一点，不只是更换时换掉的，这两种都一并挡住。
- R18 用户没有认可过的常规账号和其他账号（只在社群里见过，没有确认过，也没有当面核对过），服务器换掉它的主公钥，App 看不出来，也不提示；私聊登记过的由登记发现。审核人批准一个从没核对过的申请人就是这样：这时只能信任服务器（R09-20 的第一个限制，写进隐私说明）。只是见过的不记，理由见 identity.md“核对的结论”。认可过的也有一种看不出来：对方丢了手机，重置了加密身份，用户还没有认可他新的那一把，服务器又摆出原来的那一把，它就是用户认可过的，App 不再问；这时消息加密给原来那套身份，拿着他旧手机的人和服务器一起读得到。认可过的只记在本机，只从服务器恢复之后就没有了，回到第一次见到（R09-20 的第三个限制，和 R13 同类）。

## 第一阶段之内补进来的部分

- 更换密钥的做法（2026-12-22，审核线程、WP3、WP4 一起定）：旧值从不写到新口令的密钥下面，旧的备份密钥只放进做完就删的过渡秘密，新的备份密钥和记录密钥等重置完成之后才生成，从提交之前到发布之后停下几件事（T12、T28、T29，R3、R15 到 R17）。它代替了停工期间写的两版“按秘密里记着的主公钥担保”的规则，那两版留下的两个没有解决的问题（只摆回旧的备份密钥和记录密钥；下一次更换让没读到过担保的设备白白重置）随之没有了：不再需要担保，更换被接受之前旧密钥下面的东西一概不动。
- 审核线程对后续三组修改的复核（重要 1 条、一般 2 条、建议 10 条）：重要 1 是 T28 和 T29，由上一条的做法挡住；一般 1 是 R3 和 R16；建议 1 是 T28 里不出示二维码的一条，建议 9 是 R17；一般 2 见 [wp4-links.md](wp4-links.md) 的 T5、R1、R2。
- #294 复核的重要 1 用两层一起堵住（T27）：声明加主密钥的签名（`master_sig`），当面核对按二维码里的当前密钥核对链；一般 2、3、6 和建议 1、2、5、9 落实在替身和 C2 里，建议 3 和一般 7 写进了“更换密钥的做法”（T28、T29），建议 6、7、8 是 R13、R14、R12。
- 链接和二维码（#181 的评审）已经写成 [wp4-links.md](wp4-links.md)：按入口区分能做什么，迁移二维码的地址限制、连接前确认和新手机的公钥，第三方登录回调的保护范围，服务器名只认小写（#250 复核的建议 7），密钥身份的用户二维码带当前密钥（T17）。
- 持有证明和单独的更换声明的按原文核对样例，Rust 的 `verify_rotation_proof_text`（#250 复核的建议 6）。
- 真实的 `IdentityProvider` 和替身共用的一致性测试：上表里替身的测试随之也对真实实现跑。
- 备份文件和密钥文件已经写成 [wp4-backup.md](wp4-backup.md)：先认出是谁写的，再定导入什么。
- 设备验证、面对面迁移和从服务器恢复：随各自的格式和验证报告 09 一起写。

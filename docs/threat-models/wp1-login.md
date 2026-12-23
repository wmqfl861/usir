# WP1 威胁模型：登录、注册、二次验证和接管

- 负责方：wp1
- 范围：注册和登录（邮箱验证码、手机验证码、密钥身份、Google 和 Apple 账号）、登录的放行、单设备接管、二次验证和注销、密钥身份更换密钥时服务器做的事、恢复时只登录、按地址限速、后台的登录链接、登录保护口令、服务器的备份和从备份恢复（一键部署的 `bin/backup` 和 `install.sh --restore`）。密钥身份本身（私钥的保管、身份声明和更换链）、设备验证、恢复、备份文件和迁移见 WP4 的威胁模型，私聊协议见 WP5 的。
- 依据：C3（`contracts/http/client-auth.yaml`、`contracts/http/admin-auth.yaml`），`server/synapse-modules/README.md`，验证报告 [01 登录架构](../verification/01-login-architecture.md)
- 日期：2026-12-23

## 要保护的资产

| 编号 | 资产 | 为什么要紧 |
| --- | --- | --- |
| S1 | 账号的控制权：以这个账号的身份得到一台设备 | 能收到之后的私聊和社群消息，能以这个账号的名义发言 |
| S2 | 单设备规则 | 同一个账号同时只有一台设备；旧设备被悄悄替换就是被盗号 |
| S3 | 敏感操作：移除设备、重置加密身份、注销账号 | 影响别人对这个账号的信任；注销抹去资料，不能恢复 |
| S4 | 登录身份：邮箱地址、手机号、Google 和 Apple 的账号标识（身份令牌的 `sub`） | 个人数据，需求要求服务器不存明文 |
| S5 | 短期凭据：验证码、人机验证题、登录令牌和放行、密钥登录的挑战、二次验证的编号和凭证、后台的链接和会话 | 拿到就能登录、过二次验证或进后台 |
| S6 | 服务器上的长期秘密：身份哈希密钥 `identity_key`、后台链接密钥 `admin_link_key`、服务器的签名密钥、服务账号的访问令牌；一键安装还生成 WP10 的举报内容密钥 `evidence_key` 和备份的密钥 `backup_key` | 身份哈希密钥泄露后能离线试出地址；链接密钥能伪造后台登录；签名密钥能对别的服务器冒充这台服务器和它的任何账号；服务账号是 Synapse 的管理员，也是社群房间的创建者，它的令牌每次启动都换新的；举报内容密钥能解开数据库里封存的举报内容（威胁分析归 WP10），一键安装和前两把一样只放在文件里、只有 Synapse 的账号读得到；备份的密钥解得开全部备份，只有 root 读得到，运营者另外存一份 |
| S7 | 客户端的网络地址 | 需求承诺不保留 IP |
| S8 | 注册和发信的可用性 | 不能被刷爆，也不能被人借去给别人的邮箱发垃圾邮件 |
| S9 | 服务器的备份（`bin/backup` 做的文件） | 里面是整台服务器：备份那一刻的整个数据库和除备份密钥之外的全部密钥、Synapse 的文件和签名密钥、证书。用它可以把服务器放回那一刻 |
| S10 | 登录保护口令，和库里它的慢哈希 | 加上收得到验证码，就能登录这个账号；很多人在别的地方用同一个口令，泄露了伤到的不只是这里 |

## 参与方和信任边界

```text
应用 / 官网 ──TLS──> 入口代理 ──> Synapse（同一进程里跑 U社 模块）──> PostgreSQL
                       │              │
                       │              ├──SMTP（STARTTLS 或 TLS）──> 邮件服务商 ──> 用户的邮箱
                       │              ├──HTTPS──> 短信服务商（或部署者的网关）──> 运营商 ──> 用户的手机
                       │              └──HTTPS──> Google、Apple 公布公钥的地址（JWKS）
                       └─ 只在 /auth/ 和 /_usir/public/ 带上真实客户端地址，不转发 /_synapse/admin
运营者 ──shell──> 服务器上的 usir-admin ──> 一次性后台链接 ──> 浏览器里的后台
其他 Matrix 服务器 ──联邦──> Synapse（不参与登录）
```

- 用户和应用：持有邮箱、手机号、Google 或 Apple 账号，或密钥身份的私钥，按 C3 调用。Google 和 Apple 的身份令牌由 App 从系统的登录组件或网页流程取得，再交给模块。
- Google 和 Apple：对自己账号的认定完全可信（R11）。模块只认它们在 JWKS 地址公布的密钥。
- 入口代理：可信，终止 TLS。只有它能给出客户端地址：模块只相信 `trusted_proxies` 里的地址发来的 `X-Usir-Client-Address`，入口代理每次都覆盖这个头。Synapse 自己只看到入口代理的地址。
- Synapse 和模块：同一个进程，互相完全信任。模块只用模块接口和本机监听上的管理接口。
- 数据库：在线时和 Synapse 同样可信；数据库的备份另算（攻击者 E）。一键安装的数据库只听 127.0.0.1，经 TCP 要密码，本机的其他程序免密连不上（[wp1-relay](wp1-relay.md) 的 T11）。
- 备份：`bin/backup` 把数据库的导出和密钥、文件打成一个文件，用 age 加密给 `secrets/backup_recipient`，只有 `secrets/backup_key` 解得开；这把密钥不在备份里，由运营者另外保管。备份存在哪里由运营者决定，那里不可信（攻击者 E）。做备份和恢复的是本机的 root，写到的目录只有 root 写得进去（T46）。
- 邮件服务商和用户的邮箱：看得到验证码。邮箱本身就是凭据。
- 短信服务商和运营商：看得到号码和验证码，号码本身就是凭据。服务商按条收费，所以发出去的每一条短信都是运营者的钱。
- 服务器运营者：对这台服务器上账号的控制权完全可信（攻击者 D）。消息内容靠端到端加密，不在本文范围。
- 其他服务器：不可信。签给它们的应答不能在这里登录。

## 攻击者和他们的能力

| 编号 | 攻击者 | 能做什么 | 假设做不到的 |
| --- | --- | --- | --- |
| A | 远程的匿名攻击者 | 任意发 HTTP 请求；手里有很多 IPv4 地址和 IPv6 /64（代理、僵尸网络）；全自动 | 读服务器的内存和数据库，读别人的邮箱 |
| B | 网络上的攻击者 | 窃听、篡改应用到服务器、服务器到邮件服务商之间的流量 | 破解 TLS |
| C | 控制了受害者邮箱或手机号的人，包括邮箱被服务商回收、号码被运营商回收后的新主人，和换卡诈骗（SIM swap）的人 | 收到发往这个地址或号码的所有验证码 | 拿到受害者的设备和私钥；知道登录保护口令（只能猜，T50） |
| D | 服务器运营者 | 读写数据库和配置，读密钥文件，改代码，签发令牌 | 没有假设：对账号控制权完全可信 |
| E | 拿到备份的人，包括很久以前的备份：`bin/backup` 做的加密备份，或者运营者自己导出的数据库 | 离线读、改备份文件；自己导出的数据库直接读得到所有表在备份那一刻的内容 | 拿到备份的密钥 `backup_key`：它不在备份里，由运营者另外保管，服务器上那份只有 root 读得到。自己导出的数据库之外的密钥文件：`identity_key`、`admin_link_key`、`evidence_key` 存在数据库之外 |
| F | 拿到旧密钥的人 | 持有一个已经被更换掉、或者正要被更换的密钥身份私钥（旧种子）；可能已经登录在另一台设备上，或者正处在接管中 | 持有新密钥的私钥 |
| G | 同一台服务器上的其他用户，或者拿到受害者已解锁手机的人 | 有自己的账号和设备，或者能在受害者的设备上操作 | — |
| H | 其他服务器的运营者 | 拿得到用户签给它那台服务器的登录应答 | — |
| I | 本机上没有特权的用户和程序（包括被攻破的容器的进程） | 在自己的目录和所有人可写的目录里放文件和链接，运行自己能运行的程序，读所有人可读的文件 | root 的权限 |

## 威胁、应对和测试

测试路径都相对于 `server/synapse-modules/`；“端到端”指 `tests/e2e/wp1/login_architecture.py`，“冒烟”指 `tools/dev/env.sh smoke`。

| 编号 | 威胁 | 攻击者 | 应对 | 测试 |
| --- | --- | --- | --- | --- |
| T1 | 不经放行拿到设备：密码、别处签发的令牌、JWT、CAS、单点登录、应用服务、模块注册的其他类型、服务账号 | A、G | 每次登录建设备前 Synapse 都调用 `check_login_for_spam`，模块只放过自己签发、有未用放行、账号和设备 ID 都对得上的令牌；配置基线再关掉其余途径 | `tests/auth/test_logins.py`（`test_every_other_login_is_refused`、`test_tokens_issued_by_others_are_refused`、`test_the_service_account_never_logs_in`）；集成 `test_logins_the_module_did_not_grant_are_refused`；端到端的登录检查和其他途径 |
| T2 | 绕过模块注册账号：`/register`、访客、共享密钥注册、管理接口 | A | `enable_registration: false`；不配置 `registration_shared_secret`；入口代理不转发 `/_synapse/admin`；服务器上唯一的管理员是服务账号 | 端到端的其他途径；冒烟的入口一项 |
| T3 | 重放：登录令牌、放行、人机验证的答案、密钥应答、验证码、二次验证的凭证 | A、B | 全部一次性；放行在找到它的同一个事务里用掉；令牌 2 分钟，验证码 10 分钟、最多错 5 次，密钥挑战 5 分钟，凭证 10 分钟 | `test_logins.py::test_the_granted_device_logs_in_once`、`test_pow.py::test_a_solved_puzzle_is_accepted_once`、`test_keys.py::test_an_answer_works_once`、`test_codes.py::test_a_right_code_works_once`、`test_reauth.py::test_a_code_works_once`；端到端的用过的令牌 |
| T4 | 绕过单设备：用别的设备 ID 或不带设备 ID 登录，同时发起多次登录 | A、C、G | 放行绑定设备 ID；已有设备时的登录一律是接管；后来的登录替换等待中的接管。用掉放行和开始接管在一个事务里，接管的每一种结束各是一个事务，所以同时到达的几次登录排成先后，只留一台在等，其余的下线，设备在登录检查之后才建出来的也一样（T59）。账号一台设备都没有时的例外见剩余风险 R27 | `test_logins.py::test_the_device_id_must_be_the_granted_one`；`test_takeover.py` 的 `test_a_newer_login_replaces_a_pending_takeover`、`test_two_logins_at_the_same_moment`、`test_a_device_replaced_before_synapse_created_it`、`test_a_login_right_before_a_takeover_completes`、`test_a_takeover_that_completes_right_before_a_login`、`test_a_takeover_that_times_out_while_it_completes`；端到端的登录检查和三次同时的登录 |
| T5 | 猜验证码 | A | 6 位数字；每个会话最多错 5 次、10 分钟；核对按客户端地址限速（每秒 0.2 次，突发 10 次）；同一个邮箱一天最多 10 封。所以一个邮箱一天最多被猜 50 次，猜中的概率约 5×10⁻⁵ | `test_codes.py::test_wrong_codes_count_down_then_void_the_session`、`test_email.py::test_ten_codes_a_day_per_address` |
| T6 | 探测某个邮箱在这台服务器上有没有账号 | A | `email/start` 和 `reauth/start` 的回答不分有没有账号；只有拿到验证码的人才知道 | `test_email.py::test_starting_looks_the_same_with_and_without_an_account`、`test_reauth.py::test_a_code_goes_to_any_address_and_the_answer_looks_the_same` |
| T7 | 批量注册 | A | Argon2id 人机验证（每次尝试 8 MiB、1 轮；邮箱平均 2⁵ 次尝试，密钥身份 2⁸ 次；可调，改了立即生效）；同一地址每小时最多注册 5 个账号，IPv6 按 /64；紧急时改为要求邀请码或关掉某种方式，不用重启 | `tests/auth/test_pow.py`、`test_keys.py::test_registrations_per_address_are_limited`、`test_closed_registration`、`test_invite_codes`；集成 `test_rate_limit_by_address` |
| T8 | 借服务器给别人的邮箱发信 | A | 每封都要先答一道人机验证题；同一个邮箱一分钟一封、一天 10 封；同一客户端地址先发 10 封、之后每小时 10 封；二次验证的发信和登录合并计数 | `test_email.py::test_every_code_request_needs_a_solved_puzzle`、`test_resending_waits_a_minute`、`test_ten_codes_an_hour_per_client_address`、`test_reauth.py::test_starting_needs_a_puzzle_and_shares_the_sending_limits` |
| T9 | 伪造客户端地址躲过限速 | A | 只相信 `trusted_proxies` 发来的 `X-Usir-Client-Address`；入口代理覆盖这个头，只在 `/auth/` 和 `/_usir/public/` 带上它 | 集成 `test_rate_limit_by_address`；冒烟的入口一项 |
| T10 | 伪造或转用密钥登录的应答 | A、H | Ed25519 签名覆盖 `ctx`、服务器名、挑战和时间；挑战一次性、5 分钟有效；时间误差不超过 10 分钟；账号 ID 由公钥算出，冒充不了别人的账号 | `test_keys.py` 的 `test_an_answer_for_another_server_fails`、`test_the_signature_time_must_be_close`、`test_tampered_signatures_fail`、`test_a_signature_by_another_key_fails`、`test_another_accounts_key_fails`，`test_ids.py`；C7 的 `key-login.json`（23 条样例和 6 段原文，原因码逐条一致，`test_key_login_vectors.py`）；端到端签给 hs2 的应答 |
| T11 | 用更换前的旧密钥登录 | F | 更换之后旧密钥被取代，不能再登录（判断已写好，更换接口在第三阶段）；二次验证只认账号当前的密钥；不带账号 ID 登录时先按公钥找账号，旧密钥答 `USIR_AUTH_KEY_SUPERSEDED`，不会拿它推出的账号 ID 另注册一个账号，当前密钥登录原来的账号 | `test_keys.py::test_a_rotated_key_is_superseded` |
| T12 | 截获登录令牌 | B | TLS；令牌 2 分钟有效、只能用一次、只对放行的设备 ID 有效；邮件里只有验证码，没有链接 | `test_logins.py::test_grants_expire_with_their_token` |
| T13 | 挪用二次验证的凭证：用在别的账号、别的用途、别的 UIA 会话上，或者拿去登录 | A、G | 凭证绑定账号、用途和 UIA 会话（存的是会话的哈希），只能用一次；拿去登录被拒，并随即作废；登录的验证码和挑战不能用于二次验证，反过来也不行 | `test_reauth.py` 的 `test_a_credential_is_bound_to_its_session_account_and_purpose`、`test_a_credential_never_logs_in`、`test_codes_of_login_and_of_the_second_verification_do_not_mix`、`test_a_reauth_signature_is_no_login_answer`；集成 `test_second_verification_and_deactivation`；端到端的二次验证 |
| T14 | 不经二次验证做敏感操作：移除设备、重置加密身份、注销 | G | 密码关闭后，Synapse 的 UIA 只列 `org.usir.reauth`；Synapse 自带的注销被 `check_can_deactivate_user` 挡住，只有管理接口能停用账号 | `test_reauth.py::test_the_auth_type_is_registered`、`test_deactivate.py::test_synapse_deactivates_only_through_the_admin_api`；端到端的二次验证 |
| T15 | 注销绕过“名下有社群不能注销”的检查 | G | 只有 `/auth/deactivate` 能注销，它先调 WP2 的钩子 | `test_deactivate.py::test_an_owner_of_communities_is_refused_and_keeps_the_credential` |
| T16 | 注销后接手原来的身份 | A、C | 密钥身份永远不能再注册；邮箱只能注册一个新账号（新的账号 ID，看不到旧账号的任何东西）；旧账号 ID 不会再分配 | `test_deactivate.py::test_a_key_identity_can_never_register_again`、`test_an_email_account_is_deactivated_and_its_address_is_free`、`test_email.py::test_a_fresh_account_id_that_is_taken_is_never_logged_in_to`；端到端的两种注销 |
| T17 | 地址和验证码留在服务器上 | D（无意）、E | 地址只存带密钥的哈希（HMAC-SHA-256，密钥在数据库之外）；验证码、会话编号、凭证、后台会话只存哈希；日志里没有地址、验证码和令牌 | `test_identities.py::test_the_table_holds_no_address`、`test_codes.py::test_the_table_holds_neither_code_nor_session_id`、`test_reauth.py::test_only_hashes_are_stored`、`test_email.py::test_logs_carry_no_address_or_code`、`test_reauth.py::test_logs_carry_no_code_or_credential`、`test_admin.py::test_the_database_holds_no_cookie`；端到端的 `--database` |
| T18 | 换错身份哈希密钥，已存的身份全部对不上，等于让所有人重新注册 | D（失误） | 存下密钥的指纹，对不上就拒绝服务 | `test_identities.py::test_the_identity_key_cannot_change_under_stored_identities` |
| T19 | 保留客户端地址 | D（无意）、E | 地址只在内存里用来限速，计数的键是每次启动都换的带密钥哈希；不写数据库、不进日志；Synapse 只看到入口代理的地址 | `test_email.py::test_the_client_address_is_not_kept`；冒烟的入口一项；一键部署的自检查数据库里 Synapse 记下的地址和各容器的日志，并先发带编造地址的请求（`selfcheck.py`、`tests/deploy/test_selfcheck.py`）；Synapse 警告里别的服务器的地址由日志过滤器换掉（`tests/common/test_logs.py`） |
| T20 | 冒充运营者进后台 | A、B | 链接由服务器上的命令行离线签发（要有 shell 权限），HMAC-SHA-256 签名、15 分钟、只能用一次、只对本服务器有效，令牌在 `#` 后面不进日志；会话 Cookie 是 HttpOnly、Secure、SameSite=Strict，只在 `/_usir/admin/` 下发送，库里只存散列；别的网站发起的写操作被拒。第一次安装结束时脚本自己签发一个，打印在屏幕上：安装的输出落到别人手里时，15 分钟内谁先打开谁登录。所以它最后才签发，只在第一次安装时有，部署说明写明不要把它给帮忙看输出的人；已经被别人用掉的，运营者自己打不开，看得出来：运行 `bin/logout-all`（刚装好，还没有用户），后台的会话也一起结束 | `tests/auth/test_admin.py`；集成 `test_admin_session_and_its_checks`；`tests/deploy/test_install.py`，`tests/e2e/wp1/two_servers.py`（打印的链接只能用一次） |
| T21 | 用人机验证的核对拖垮服务器 | A | 服务器核对一个答案只算一次 Argon2id（约 4 毫秒）；出题和各个接口按地址限速；题目一次性 | `test_service.py::test_challenges_are_limited_per_address`、`test_keys.py::test_key_challenges_are_limited_per_address` |
| T22 | 控制了邮箱或手机号的人登录并接管账号 | C | 开了登录保护口令的账号，验证码对了还要口令，没有就什么都拿不到。没开的，已有设备时的登录就是接管，旧设备看得到“另一台设备正在登录”和新设备 ID（应用要醒目提示，WP4）；这时在旧设备上设一个口令，接管随即结束、新设备下线。设第一个口令不用验证码，号码已经不在手里的人也做得到 | `test_login_guard.py` 的 `test_a_login_needs_the_passphrase`、`test_a_phone_account_as_well`、`test_setting_it_ends_a_takeover`，`test_takeover.py::test_a_login_on_an_account_with_a_device_is_a_takeover`；集成 `test_a_login_passphrase`；端到端的邮箱和手机号两步；没开口令的见剩余风险 R1 |
| T23 | 控制了邮箱或手机号的人注销账号 | C | 注销要二次验证；开了登录保护口令的账号，用验证码做的这次验证还要口令，错的次数和登录合并计 | `test_login_guard.py` 的 `test_deleting_the_account_by_code_needs_the_passphrase`、`test_logins_and_deletions_share_the_count`；端到端的邮箱注销；没开口令的见剩余风险 R1 |
| T24 | 被暂停的账号（封停的第一步）自己注销，好让邮箱或手机号注册一个不受暂停的新账号 | G | 注销照常进行，但 Synapse 显示账号被暂停时不删身份散列，和运营者停用的账号一样，邮箱和手机号注册不了新账号。这个标记在 Synapse 停用之后读（停用不清除它），所以注销过程中才暂停的也算；中断后由清理任务补做时同样判断。暂停解除之后再注销，邮箱照常释放 | `test_deactivate.py::test_a_suspended_account_keeps_its_address_taken`、`test_a_suspension_during_the_deactivation_counts`、`test_a_lifted_suspension_frees_the_address`、`test_the_sweep_keeps_the_address_of_a_suspended_account` |
| T25 | 短信费用欺诈（短信泵）：借验证码接口给高价号码、或某个国家的大量号码发短信，从话费分成里获利 | A | 只给手机号码发：`phonenumbers` 认定不是手机号码的（增值、免费、共享费用、网络电话、固定电话、号码规划里没有的）答 400，不发；每条都要先答人机验证题；同一地址每小时 10 条，同一号码每分钟 1 条、每小时 5 条、每天 10 条；同一国家每小时 60 条，到了上限每小时记一条警告，写明国家；全天预算 200 条，计数在数据库里，重启不清零，用完停发并记一条错误日志。国家上限和预算只在前面的检查都通过、确实要发时才扣 | `tests/auth/test_sms.py::test_numbers_that_do_not`、`test_one_number_gets_one_sms_a_minute_and_five_an_hour`、`test_one_number_gets_ten_sms_a_day`、`test_one_client_address_gets_ten_sms_then_ten_an_hour`、`test_each_country_has_an_hourly_limit`、`test_the_daily_budget`、`test_limits_are_checked_after_the_puzzle` |
| T26 | 从手机号开始登录的应答看出这个号码在服务器上有没有账号 | A | 和邮箱一样，开始请求对有没有账号的号码回答一样，短信的正文也一样，注册规则在核对验证码时才用 | `tests/auth/test_sms.py::test_starting_looks_the_same_with_and_without_an_account` |
| T27 | 号码、验证码或服务商的令牌进日志 | A、E | 号码只存带密钥的哈希；日志里只有“发了一条”和服务商的 HTTP 状态或异常类型；错误应答里不带号码 | `tests/auth/test_sms.py::test_numbers_and_codes_stay_out_of_the_logs`、`test_a_provider_that_does_not_take_it`；集成 `test_sms_codes_register_and_log_in` |
| T28 | 伪造 Google 或 Apple 的身份令牌：`alg` 写成 `none` 或 `HS256`（拿公钥当共享密钥），用令牌头里自带的密钥或密钥地址（`jwk`、`jku`、`x5u`），用提供方没有公布的密钥签名，签名之后改内容 | A | 只接受 RS256；密钥只从配置的 JWKS 地址取，按 `kid` 选，令牌头里的密钥和地址一概不看，`crit` 一律拒绝；RSA 密钥至少 2048 位；JSON 不许重名、不许 NaN，base64url 只收规范的写法；令牌最长 16384 个字符 | `tests/auth/test_oidc.py::test_tokens_that_are_refused`（`alg none`、`alg HS256`、`a key in the header`、`signed by another key`、`changed after signing`、`a repeated claim` 等 31 种）、`test_parse_jwks_keeps_only_rs256_signing_keys` |
| T29 | 转用发给别处的身份令牌：别的应用（受众不同）、别的签发方，或者过期的 | A、H | `aud` 必须是配置的客户端 ID 之一（受众是列表时每一个都要是），`iss` 是提供方的，`exp` 没过、`iat` 和 `nbf` 不在将来，前后各留 60 秒 | `test_oidc.py::test_tokens_that_are_refused`（`another audience`、`an extra audience`、`another issuer`、`expired`、`issued in the future`、`not valid yet`）、`test_tokens_within_the_leeway` |
| T30 | 把为别的服务器取得的身份令牌拿到这里登录，或者重放一个用过的 | H、A | 令牌的 `nonce` 由本服务器签发的服务器随机数和本服务器名算出（C7 的 `oidc-nonce.md`）；服务器随机数只对一个提供方有效、10 分钟、只能用一次，在登录的所有规则都通过之后才用掉 | `test_oidc.py::test_a_token_made_for_another_server`、`test_a_token_works_once`、`test_nonces_that_do_not_match`、`test_server_nonces_expire`；集成 `test_google_and_apple_register_and_log_in`（签给 hs2 的令牌被拒） |
| T31 | 凭邮箱冒认别人的 Google 或 Apple 账号：在提供方那边换到、或者回收后注册了同一个邮箱的人 | C | 账号只按 `sub` 认，邮箱不看也不存；Google 写明 `sub` 不会变、不会重复使用 | `test_oidc.py::test_register_then_log_in`、`test_each_provider_and_account_has_its_own_account` |
| T32 | 冒充或篡改公布公钥的地址，或者让服务器不停地去取 | B、A | 公钥地址只能是 `https://`，开发服务器名下才允许 `http://`；不认识的 `kid` 每分钟最多重取一次，乱编 `kid` 的令牌不会让服务器一直去取；取不到时用最近一份，最多 24 小时，再久答 502；取到的公钥集合最大 64 KiB | `test_oidc.py::test_http_key_sets_only_on_development_servers`、`test_a_new_key_is_fetched_when_a_token_names_it`、`test_no_keys_answers_502_and_tries_again_after_a_minute`、`test_the_last_keys_serve_for_a_day_when_fetches_fail`、`test_key_sets_that_cannot_be_used` |
| T33 | 身份令牌、账号标识或邮箱进日志或数据库 | A、E | 只存 `sub` 的带密钥哈希；令牌、`sub`、邮箱和姓名都不保存、不进日志；错误信息只带原因词 | `test_oidc.py::test_register_then_log_in`（数据库里找不到 `sub`）、`test_nothing_of_the_token_is_logged`；集成 `test_google_and_apple_register_and_log_in`（日志里没有令牌和 `sub`） |
| T34 | 转用签名或令牌过二次验证：把登录的签名或为登录取得的身份令牌拿来确认注销或移除设备，把为一种用途签的确认拿去做另一种（比如骗用户“确认移除设备”，拿去注销），或者反过来拿二次验证的签名登录 | A、H | 密钥身份签单独的 `usir:key-reauth:v1`，签名里有服务器名、`reauth_id` 和 `start` 时的用途，服务器按 C7 的 7 步核对，`ctx` 不同的一律 `wrong_ctx`；Google 和 Apple 的二次验证随机数用另一个标签 `usir:oidc-reauth:v1` 从 `reauth_id` 算出，登录的随机数不通过，反过来也一样；第三方账号不是这个账号的，答 `USIR_AUTH_REAUTH_WRONG_ACCOUNT` 并作废这次验证；签名对象先要在规范 JSON 的限制之内，请求体有重复的键答 400 | `test_key_reauth_vectors.py`（C7 的 19 条样例和 3 段原文，原因码逐条一致）；`test_reauth.py` 的 `test_key_signatures_that_do_not_verify`、`test_the_purpose_of_the_start_is_signed`、`test_a_login_token_is_no_second_verification`、`test_tokens_that_are_no_second_verification`、`test_another_google_account_ends_the_verification`；`test_oidc.py::test_the_reauth_nonce_matches_the_vectors`；端到端 `login_architecture.py`、`oidc_login.py` 的二次验证 |
| T35 | 拿着旧种子的人在更换之后接着用：已经登录的设备、领到还没用的登录令牌、进行中的接管、开始了或者已经拿到凭证的二次验证（比如拿去注销账号或重置交叉签名） | F | 接受更换在一个事务里：新密钥占下一个位置，旧密钥从此答 `USIR_AUTH_KEY_SUPERSEDED`；这个账号没用过的放行、开始了的二次验证和拿到的凭证一并删掉。提交后登出每台不是用新密钥登录的设备，取消进行中的接管（除非它的新设备是用新密钥登录的），提出更换的设备留着 | `tests/auth/test_rotation.py::test_the_other_devices_are_logged_out`、`test_rotating_from_the_new_device_of_a_takeover`、`test_login_tokens_of_the_old_key_stop_working`、`test_second_verifications_of_the_old_key_stop_working`；集成 `test_a_key_rotation_logs_the_other_devices_out` |
| T36 | 和更换赛跑：拿着旧种子的人在更换提交的同一刻登录或者做二次验证，让放行、凭证或者设备落在更换之后 | F | 旧密钥领到的放行和凭证都在先占住这把密钥那一行的事务里写入（`keys.hold_current_txn`），更换占同一行：要么先写进去、被更换的事务删掉，要么在更换之后因为密钥已经不是当前的被拒。放行用掉时记下设备用的是第几把密钥；放行在更换之前用掉、设备在第一遍登出之后才建出来的，由清理任务一分钟后的第二遍登出 | `test_a_login_verified_with_the_old_key_while_it_rotates`、`test_second_verifications_of_the_old_key_stop_working`（凭证在更换之后才写的那一步）、`test_a_device_created_after_the_first_round`、`test_a_rotation_accepted_meanwhile_wins`；PostgreSQL 下两个事务的先后靠 Synapse 的“可重复读”隔离和对序列化失败的重试，2026-12-23 在开发环境上手动试过：更换的同时有十几次旧密钥的登录，之后没有一台设备还登录着；每晚的测试里没有这一项 |
| T37 | 伪造或者转用更换：只拿着旧种子、没有新密钥的私钥，想换到别人的公钥；把发给别的服务器的持有证明拿来用；用过期的证明；签名之后把证明里的更换声明换成另一份 | F、H、A | 持有证明由新密钥签名，签名覆盖整份更换声明（连同它的签名）、服务器名和时间；按 C7 的 7 步核对，时间前后最多 10 分钟；每把密钥只接受第一份更换（`(user_id, position)` 唯一），同一份再提交答 `USIR_AUTH_KEY_ROTATION_CONFLICT` | `test_the_rotation_proof_vectors`（`contracts/testvectors/identity/rotation-proof.json` 的 18 条样例）、`test_only_the_first_statement_from_a_key_counts` |
| T38 | 换到本服务器已经记录过的密钥：另一个账号的根密钥或者当前密钥，或者这个账号以前换掉的、可能已经泄露的密钥 | F | 新密钥是本服务器任何账号记录过的密钥（根密钥、当前密钥、换掉的密钥）时拒绝（`known_key`）：`usir_auth_keys` 以公钥为主键 | `test_a_key_this_server_recorded_never_comes_back` |
| T39 | 让更换链无限变长，拖慢联系人的核对 | G | 链上已经有 64 份更换声明的账号不能再更换（`USIR_AUTH_KEY_CHAIN_FULL`），和 C7 的上限一致；每个账号的更换请求每 10 秒一次、一次最多 10 个 | `test_a_chain_holds_64_statements`（用 `identity/chain-limit.json` 的链）、`test_rotations_are_limited_per_account` |
| T40 | 更换之后登出失败（Synapse 正在重启），旧设备一直在线 | F | 第一遍登出失败时应答仍是 200（更换已经生效），标记留着，清理任务每 30 秒重试直到成功，标记不过期；注销账号时标记随密钥一起删掉 | `test_the_sweep_logs_out_when_the_first_round_fails`、`test_deactivation_drops_what_rotation_kept` |
| T41 | 凭助记词恢复时误注册出一个新账号（比如输入的是钱包的助记词，或者选错了服务器） | 用户自己 | 恢复的请求带 `login_only`：服务器绝不注册，查不到账号就用掉挑战、答 404 `USIR_AUTH_KEY_NOT_REGISTERED` | `test_login_only_never_registers`、`test_login_only_logs_in_as_a_login_does` |
| T42 | 更换密钥的日志透露是谁换了密钥 | A、E | 日志只写“有一个密钥身份换了密钥”和登出了几台设备，没有账号、公钥和设备 | `test_the_logs_name_no_account_key_or_device` |
| T43 | 读出备份里的东西：整个数据库（访问令牌、身份散列，二次验证和后台会话的散列）和全部密钥文件 | E | 备份用 age 加密给 `secrets/backup_recipient`（X25519 加 ChaCha20-Poly1305），只有 `backup_key` 解得开；打包时排除 `secrets/backup_key*`，`--verify` 和 `--unpack` 也拒绝带着它的备份（root 自己把它复制或者硬链接到要备份的部分里时，它以别的名字进备份，这个备份也只有它解得开；别的用户做不到，它在只有 root 进得去的 `secrets/` 里）；备份文件只有 root 读得到；数据库的导出只在打包时不加密地放在本机的 `backups/.stage.*`（只有 root 读得到），用了 `--to` 也不写到存放备份的地方，做完就删，中途被打断的下一次备份时删 | `tests/deploy/test_backup.py` 的 `test_the_archive_holds_the_dump_settings_secrets_and_files_but_not_the_backup_key`、`test_a_backup_with_stand_ins_for_docker_and_age`、`test_a_directory_of_the_operators_keeps_its_mode`、`test_what_a_run_cut_off_left_is_removed`、`test_a_failed_dump_leaves_nothing_behind`、`test_a_backup_made_and_opened_with_the_real_age`；端到端 `tests/e2e/wp1/backup_restore.sh`（备份文件里找不到明文，解开后没有备份的密钥和 PostgreSQL 自己的文件） |
| T44 | 用改过或者伪造的备份恢复，借恢复写到安装目录之外（链接、设备文件、绝对路径和 `..`），在检查和解开之间换掉文件，或者带进 set-uid 的文件、别的用户的文件和目录、所有人可写的目录和 docker compose 会照办的设置（`COMPOSE_PROJECT_NAME` 之类），让本机的用户借此拿到 root 或者改动安装 | E，借带进来的文件时还要 I | age 的认证加密：改过、截短的文件解不开；`backup --unpack` 解开之前查清单，解开之后再查解出来的文件，只许目录和单链接的普通文件、只许备份该有的路径、不许备份的密钥，缺了恢复要用的文件也不行，`MANIFEST` 和设置要是同一台服务器、要有它的签名密钥，不对就清空解开的目录并停下（`--verify` 查同样的几条）；解开的文件不照搬属主和权限：不是 root 和安装用到的用户、组的改掉，set-uid、set-gid、粘滞位和组、所有人可写的权限去掉；只解到空目录里，这个目录要和 T46 的一样只有 root 改得动，解开之前改成只有 root 进得去，所以改掉之前，别的用户碰不到 set-uid 的文件和备份交给他们的目录，手动运行 `--unpack` 时也一样；`install.sh --restore` 只恢复到空的安装目录，备份文件和密钥不能在里面，`.env` 只取 `install.sh` 自己写的几项设置（镜像和版本不取）、写成一个新文件，`secrets/` 和 `data/caddy/` 改回只有 root 进得去，`data/synapse/` 只有 Synapse 进得去，服务器名不能换 | `test_links_special_files_and_other_paths_fail`、`test_what_a_restore_needs_must_be_there`、`test_what_was_unpacked_holds_no_link_or_special_file`、`test_a_backup_that_changed_between_the_two_reads_is_refused`、`test_a_wrong_key_opens_nothing`、`test_verify_and_unpack_refuse_what_the_restore_would`、`test_unpacking_tames_owners_and_modes`、`test_a_restore_keeps_the_owners_and_groups_install_gives`、`test_a_restore_goes_into_an_empty_home`、`test_the_backup_and_its_key_stay_out_of_the_home`、`test_what_a_restore_refuses`、`test_a_restore_takes_only_the_settings_install_writes`、`test_a_restore_keeps_every_setting_but_the_addresses_image_and_version`、`test_nobody_but_root_reaches_what_is_being_unpacked`、`test_backups_are_unpacked_only_where_nobody_but_root_can_write`、`test_a_line_break_in_a_name_neither_splits_an_entry_nor_makes_one_up`；端到端：别的密钥、别的服务器名、在用的安装目录都被拒绝 |
| T45 | 恢复旧的备份让之后的变化失效：之后登出或移除的设备的访问令牌重新有效；之后的更换密钥不算了，旧密钥又是当前的密钥，拿着旧种子的人又能登录（T11、T35）；之后的注销、暂停和撤销的邀请码都回到备份时的样子 | F、G（运营者恢复旧的备份时）、D（失误） | 只有运营者能恢复（要本机的 root 和备份的密钥）；恢复只写到空的安装目录；`install.sh --restore --logout-all` 在 Synapse 启动之前让全部令牌失效，恢复完以后 `bin/logout-all` 做同样的事；恢复结束时的总结和部署说明写明这些后果，要求用最新的备份 | `tests/deploy/test_backup.py` 的 `test_a_restore_can_make_every_device_log_in_again`、`test_the_closing_notes_on_the_backup_key_and_a_restore`；其余见剩余风险 R18 |
| T46 | 借备份让 root 改写别的文件：在 `--to` 给的目录里预先放下链接（备份正在写的文件名、上次留下的临时文件名），或者把这个目录换成链接，root 跟着链接写进 `/etc/passwd`、密钥文件这类文件，再把它改成只有 root 能读 | I | 备份只写到它和它上面的每一层都属于 root、别人写不进去的目录（上面一层有粘滞位的可以），不是这样就在写任何东西之前停下；往上查到和安装目录共有的那一层为止，安装目录和它上面的目录不查：改得动它们的人已经改得动整个安装（root 照着运行的 `compose.yaml`、加密用的公钥），所以装在运营者自己的账号的目录下面时也照常备份，部署说明写明安装目录和它上面的目录要只有 root 和信任的账号改得动；临时文件用 `mktemp` 新建，名字事先猜不到；上次留下的临时文件不管是什么都只删不跟；写完用 `mv -T` 改名；默认的 `<安装目录>/backups` 只有 root 进得去 | `test_backups_go_only_where_nobody_but_root_can_write`、`test_a_directory_like_tmp_above_the_backups_is_fine`、`test_what_a_run_cut_off_left_is_removed`、`test_an_install_below_a_directory_others_can_change_is_backed_up`、`test_a_backups_directory_others_can_change_stops_the_backup` |
| T47 | 备份报告做成了却恢复不了：要备份的部分里有符号链接（比如把 `data/synapse` 放到别的磁盘再链接回来，服务器照样运行）、硬链接、管道或者设备文件，或者名字里有换行的文件（Synapse 的进程就建得出来），数据所在的磁盘没有挂上，或者在恢复没有做完、数据库还是空的安装目录里做备份，这样的备份里没有数据，恢复时被拒绝，直到要恢复的那天才知道；升级前的备份也一样，失败后回不去 | D（失误）、I | 导出数据库之前按恢复的规则查要备份的部分，有链接、管道、设备文件就停下并列出来，部署说明写明数据放在别的磁盘上时要挂载；硬链接按普通文件各存一份；名字里的换行在打包的清单和解开后的检查里读法一样，一个名字总是一项，这样的备份照常恢复；打包之后再按同样的规则查一遍打进去的清单，也要有服务器的签名密钥，不对就不留下这个备份；安装目录里有恢复没做完的记号时不备份 | `test_what_a_restore_refuses_stops_the_backup_before_the_dump`、`test_what_went_into_the_archive_is_checked_too`、`test_hard_links_go_in_as_copies`、`test_a_socket_is_left_out`、`test_a_name_with_a_line_break_restores_as_backup_and_verify_said`、`test_a_link_with_a_line_break_in_its_name_is_named_on_one_line`、`test_a_backup_without_the_servers_signing_key_is_not_left`、`test_no_backup_while_a_restore_into_the_home_is_unfinished` |
| T48 | 恢复之后，设备收不到或者解不开别人新发的消息：备份里的一次性密钥又发出去一次，对方早已用掉、没有私钥了；备份之后同步过的设备记着的位置比恢复后的服务器还靠前，Synapse 当它什么都收到了，恢复以后、它连回来之前别人发的消息被跳过，设备间消息（房间密钥就在里面）没有送到就被删掉 | D（失误） | 备份不带一次性密钥的内容，设备连回来自己补上，补上之前服务器给的是备用密钥（在备份里）；恢复数据库之后、Synapse 启动之前，每条同步流从高出一亿的位置接着走（`server/deploy/postgres/after-restore.sql`），比以前给出过的任何位置都靠前 | `test_a_backup_with_stand_ins_for_docker_and_age`（导出的参数）、`test_the_database_comes_back_before_synapse_starts`、`test_a_restore_moves_every_stream_of_a_sync_token_ahead`（名单对照 Synapse 的代码）；端到端 `tests/e2e/wp1/backup_restore.sh` 里的两台设备（`restore_clients.py`）：带着备份之后的位置回来，恢复之后发的消息和设备间消息都收到，取到的是备用密钥 |
| T49 | 短信网关的令牌或者给社群目录签断言的密钥泄露：写在命令行或者网址里被本机的用户看到，进了 `.env`、`server.yaml` 或者安装时打印的内容，换了网关以后旧的令牌发给新的网关。拿到令牌的人能花运营者的短信费，拿到断言密钥的人能管理整个目录 | I、E | 令牌只从文件读（`--sms-token-file`），`--sms-url` 不收用户名和参数，只收 https（只有本机的网关可以用 http）；两样都只放在 `secrets/synapse/`，只有 Synapse 的用户读得到，备份是加密的；换了网关又没有给新的令牌时删掉旧的；安装结束时打印的目录配置里只有断言密钥的公钥 | `tests/deploy/test_official.py` 的 `test_the_module_takes_what_the_options_write`、`test_another_sms_gateway_never_gets_the_token_of_the_last`、`test_wrong_values_stop_before_anything_is_written` |
| T50 | 猜登录保护口令：收得到验证码的人一个一个地试，或者同时发很多次 | C | 验证码对了才轮到口令。每一次先按错的记下、再去比对，对了才清零，同时发很多次也不会多比。连错 4 次不用等，第 5 次起要等 1 分钟，之后每错一次加倍，最多 24 小时，等的时候对的口令也不看：头一天半最多试 16 次，之后一天一次。登录和注销合并计数，30 天没有错的才从头计；同一个客户端地址另外限 30 次，之后每小时 30 次。太好猜的设不了：不到 8 个字符、只有一两种字符、顺着键盘或数字打的、最常用的密码、账号自己的邮箱或号码（怎样写都认得）。本人在设置页看得到上次登录之后错过几次 | `test_login_guard.py` 的 `test_the_waits`、`test_wrong_passphrases_make_the_account_wait`、`test_a_try_counts_before_the_passphrase_is_looked_at`、`test_tries_from_one_address_are_limited`、`test_wrong_tries_are_forgotten_after_a_month`、`test_weak_ones_are_refused`、`test_the_own_number_is_recognized_however_written`、`test_the_owner_sees_wrong_tries_and_a_new_passphrase_clears_them` |
| T51 | 看出某个账号有没有开口令，好挑没开的下手 | A | 口令在验证码之后才问：收不到验证码的人得到的应答，和没开口令的账号一样；开始请求、邮件和短信都不提它 | `test_login_guard.py::test_the_code_comes_first` |
| T52 | 抢在本人设口令之前：已经验证过、还没用的登录令牌，已经拿到的注销凭证，正在进行的接管 | C | 设置和更改口令的那个事务里，账号没用过的放行和二次验证（开始了的、拿到的凭证）都删掉，进行中的接管结束，除非设口令的就是它的新设备；提交之后让那台新设备下线，没有成功或者设备这时才建出来的，由清理任务（每 30 秒）补做（T59）。事务没有成功（比如更改时没有凭证）就什么都不变 | `test_login_guard.py` 的 `test_setting_it_voids_what_a_code_alone_allowed`、`test_setting_it_ends_a_takeover`、`test_changing_it_ends_a_takeover`、`test_the_new_device_of_a_takeover_can_set_it`、`test_the_sweep_logs_out_what_was_not_there_yet`；集成 `test_a_login_passphrase`；端到端的手机号一步 |
| T53 | 口令留在服务器上，被读出来或者离线试出来 | D（无意）、E | 只存 Argon2id（19 MiB、2 轮，每个账号自己的盐），算在口令的带密钥哈希上，密钥在数据库之外：只拿到数据库的人没有东西可以试。`bin/backup` 的备份里两样都有，所以备份是加密的（T43）。口令不进日志、错误信息和治理日志；以后调高参数时，下一次登录成功就换成新的 | `test_login_guard.py` 的 `test_only_a_slow_salted_hash_is_stored`、`test_a_login_renews_a_hash_made_with_other_parameters`、`test_the_logs_name_nobody`；端到端的 `--database` |
| T54 | 更改或关掉别人的口令，再用验证码登录 | G、C | 更改和关闭要在已登录的设备上，还要用途 `login_guard` 的二次验证：验证码发到账号自己的邮箱或号码，凭证只对这个账号和这个用途有效，用一次就作废。只有验证码、没有设备的人（C）和只有设备、收不到验证码的人（G）都做不到；两样都有的见 R21 | `test_login_guard.py` 的 `test_changing_it_needs_a_credential`、`test_removing_it_needs_a_credential`、`test_a_credential_is_for_its_account`、`test_the_endpoints_need_a_login` |
| T55 | 拿口令的计算拖垮服务器：每次约 20 毫秒、19 MiB | A | 验证码对了才算，受账号的等待和客户端地址的次数限制；设置和更改每个账号 10 次，之后每 10 秒一次；在 Synapse 的线程池里算，最多同时 10 次，不占住主线程 | `test_login_guard.py` 的 `test_the_code_comes_first`、`test_tries_from_one_address_are_limited`、`test_changes_are_limited_per_account` |
| T56 | 骗运营者关掉口令：拿到号码的人自称是账号的主人、忘了口令 | C | 运营者的命令只认账号 ID，不认号码和邮箱（服务器也没有它们的明文）。部署说明写明关掉的后果和怎样核实：要认识本人的人当面或视频确认，从这个号码打来的电话、发来的短信不算证明；号码的新主人来要求时不关。每次都记进治理日志，写明时间、谁关的、哪个账号和备注 | `test_login_guard.py` 的 `test_the_operator_removes_a_forgotten_one`、`test_what_the_operator_sends_is_checked`；`tests/auth/test_admin_cli.py` 的 `test_login_guard_remove`、`test_login_guard_remove_takes_an_account_id_only`；集成 `test_a_login_passphrase`；见剩余风险 R23 |
| T57 | 用泄露的数据库或备份接着冒充：每台设备的访问令牌、服务账号的令牌（R6）；备份连同它的密钥泄露时，还能用后台链接密钥签发登录链接、用签名密钥对别的服务器冒充这里的账号、用中继的密钥借流量、解开以后的备份 | E，有备份的密钥时 | 发现以后运营者用两条命令收回来。`bin/logout-all` 停下 Synapse（它把令牌缓存在内存里），在一个事务里让全部访问令牌过期，删掉登录令牌、没用过的放行和后台会话，再启动；服务账号每次启动都建一台新设备、换一个新令牌，再登出以前的，令牌只在内存里，模块的表里没有。`install.sh --new-secrets` 换掉只有这台服务器自己用的密钥、签名密钥、证书和备份的密钥；旧的签名公钥连同作废的时间写进 `old_signing_keys`，以前的事件照样核对得了。不能换的和要在别家作废的，部署说明逐个列出。发现之前没有办法，所以备份是加密的（T43） | `tests/deploy/test_logout_all.py`（`test_the_sql_leaves_no_kind_of_session_out` 查 Synapse 和模块的每一张可能存会话的表）、`tests/deploy/test_new_secrets.py`（`test_what_is_replaced_and_what_stays` 逐个列出密钥）、`tests/common/test_service.py`；真实的 Synapse：`tests/integration/test_synapse.py` 的 `test_a_restart_and_the_end_of_every_session`；端到端 `tests/e2e/wp1/backup_restore.sh` 的第 5 部分 |
| T58 | 误用让所有设备重新登录的命令：收不到验证码的人（R1、R22）从此登录不了；还没有重新登录的人，别人拿着他的号码来登录时，手机上看不到“另一台设备正在登录” | D（失误） | 命令先写明有多少台设备、谁会登录不了，要输入服务器名才做，输错了什么也不改；数据库没有改成时 Synapse 照样启动，所有设备还登录着；停在半路的恢复里不做 | `test_logout_all.py` 的 `test_without_the_servers_name_nothing_changes`、`test_whatever_fails_synapse_runs_again`、`test_it_wants_a_running_database_and_a_finished_install` |
| T59 | 账号结束了，设备还登录着：注销或者被运营者停用的那一刻，正好有一次登录。Synapse 先登出全部设备，隔几步（大约 0.1 秒）才把账号标成停用，中间的登录照样放行；它核对令牌时不看账号是不是停用了，所以这台设备能一直用下去。收得到验证码的人和要被停用的人都可以故意碰这个时刻。被结束的接管也一样：登录检查放行之后 Synapse 才建设备，这中间的登出找不到它 | C、F、G | 结束设备的每一处（注销和停用、接管完成或者过期、被后来的登录替换、设了口令）都在让它结束的事务里记下是哪些设备，停用的记全部设备；提交之后登出，之后的一分钟里每次清理（每 30 秒）再登出一遍，失败的一直试到成功。停用的在 Synapse 通知停用完成时才记，从这时起它拒绝这个账号的登录，已经放行的登录用不了一分钟就建好设备。运营者重新启用的账号不再登出 | `tests/auth/test_logouts.py`；`test_deactivate.py` 的 `test_a_login_while_the_account_is_deactivated`、`test_the_sweep_logs_out_what_synapse_did_not`、`test_a_reactivated_account_can_log_in`；`test_takeover.py::test_a_logout_that_fails_is_made_up_for`；端到端：注销的同一刻登录三次，40 秒内全部下线 |
| T60 | 让接口从此不再应答：一百多个请求同时等同一个结果（取一次 Google 的公钥、问一次别的服务器连不连得上）。每个请求轮流拿锁、发现结果已经有了就往下走时，锁一层套一层地叫醒下一个，到了 Python 的递归上限就一直占着，之后的请求都等不到，要重启才恢复 | A、G | 不用锁：第一个请求去做，后来的等它的结果，做完由一个循环逐个叫醒（`common/shared.py`）。取公钥、建新账号和社群查别的服务器都用它；取公钥另有 10 秒的期限 | `tests/common/test_shared.py::test_a_crowd_is_answered`（3000 个同时等）；`test_oidc.py::test_logins_during_the_first_fetch_wait_for_it`；`tests/community/test_reachability.py::test_a_crowd_during_a_probe_is_answered` |
| T61 | 数据库的日志里留下个人数据和令牌：PostgreSQL 默认把出错的语句连同里面的值写进日志，也写出冲突的那一行。两个事务同时改同一处这样的错误平时就有，值可以是账号、访问令牌、不加密的频道里的消息。Synapse 记下数据库的错误时也带着冲突的值 | D（无意）、E | 数据库只记错误的种类（`log_min_error_statement=panic`、`log_error_verbosity=terse`），进程被杀掉时也不写出正在跑的语句；Synapse 的日志经过滤器 `RedactDatabaseErrors`，只留下是什么错误、在哪张表。剩下的见 R29 | `tests/deploy/test_deploy_files.py` 的 `test_the_database_logs_no_statements_and_no_values`、`test_synapse_logs_no_values_of_a_database_error`；`tests/common/test_logs.py::test_database_errors_quote_no_values`；`tests/e2e/wp1/two_servers.sh`（装好的服务器上故意出一次错，再看日志） |
| T62 | 请求的内容留在 Synapse 的日志里：请求不是正确的 JSON 时（App 有错、传到一半断了、有人故意发），Synapse 在警告里写出整个请求，里面可以是消息、登录的令牌和凭证；有人拿邮箱或手机号登录 Synapse 自己的接口时，警告里写着这个邮箱或号码 | D（无意）、E | 日志的过滤器 `RedactContent` 把引用的部分换成 `<content>`，留下是哪个接口、错在第几个字符。哪几条警告会引用，由测试从 Synapse 的源码里找，升级后多出一条测试就失败 | `tests/common/test_logs.py` 的 `test_a_request_that_is_no_json_is_not_written_out`、`test_the_other_warnings_that_quote`、`test_every_warning_of_synapse_that_quotes_is_known`；`tests/deploy/test_deploy_files.py::test_synapse_logs_no_content_of_requests`；`tests/e2e/wp1/two_servers.sh`（向装好的服务器发一个写坏的请求，再看日志） |
| T63 | 利用 Synapse 自己的漏洞：房间里谁能做什么、事件是谁发的，都由 Synapse 核对，它有漏洞时模块的规则也跟着落空。1.167.0 就有 5 个严重的，别的服务器经联邦能绕过房间的授权规则、伪造本服务器用户的事件和邀请 | H | 版本和镜像的摘要都固定，升级是一次能审查的改动；安全更新出来就升，全部测试和两台服务器上的端到端测试通过后合并（1.167.1，#614）。自建服务器再运行一次 `install.sh` 就升级。剩下的见 R30 | `tests/deploy/test_deploy_files.py` 查部署的镜像和测试用的是同一个版本；每次升级要看的事列在 `docs/status/wp1.md` 的“下一步”第 11 条 |

## 接受的剩余风险

- R1 邮箱和手机号就是凭据。没有开登录保护口令的账号，控制了邮箱或号码的人能登录、接管，甚至注销，包括邮箱被服务商回收、号码被运营商回收后的新主人和换卡诈骗的人；邮件和短信服务商也看得到验证码。手机号被回收比邮箱常见得多，停用的号码过一段时间会分给别人。登录保护口令是主要的应对（T22、T23、T50），但要用户自己打开，App 在注册之后提醒一次为好。没开的只有两点缓解：接管对旧设备可见，这时设一个口令就能拦下；密钥身份不受影响。Google 和 Apple 账号没有口令，靠它们自己的保护（R11）。
- R2 锁门骚扰：有人每天给受害者的邮箱或号码申请 10 条验证码，本人当天就收不到。每封都要答一道人机验证题，所以有成本。这个限额是在“不让人借服务器轰炸别人”和“不让人把别人锁在门外”之间的折中，实测后再调。
- R3 注销检查和停用之间有很短的空档：检查通过后、Synapse 停用前，同一个人如果正好在手机上新建社群，这个社群就没有群主了。要本人在官网注销的同一刻在手机上建社群，不另加锁。
- R4 `GET /login` 列出 `org.usir.reauth`、不列 `m.login.token`。只影响别的 Matrix 客户端怎样显示；用凭证登录会让凭证作废，只伤到持有者自己。
- R5 运营者完全可信：能签发令牌、以任何账号登录，也能用身份哈希密钥逐个试出地址。用户选服务器，就是选择信任它的运营者。
- R6 数据库里有 Synapse 的访问令牌，Synapse 按原样存它们；也有服务账号的令牌。读得到备份的人（攻击者 E 同时拿到了备份的密钥，或者拿到运营者自己导出、没有加密的数据库）在这些令牌失效之前能冒用会话，服务账号的令牌还能以管理员和社群房间创建者的身份调用接口，到 Synapse 下一次启动为止；用户的令牌默认不过期，单设备规则下一个人常年用同一个令牌。`bin/backup` 的备份里还有全部密钥文件，有了身份哈希密钥就能逐个试出邮箱和手机号，有了签名密钥和证书就能冒充这台服务器。应对：`bin/backup` 的备份是加密的（T43），备份的密钥要比备份本身保管得更严，部署说明写明分开存放；运营者自己导出的数据库要和密钥文件一样保护；知道泄露了，用 `bin/logout-all` 和 `install.sh --new-secrets` 收回来（T57），剩下的是发现之前的这段时间。
- R7 限速的计数在内存里，Synapse 重启就清零，最多存 20 万个计数，满了丢掉最久没有更新的。攻击者没法让服务器重启；现在是单进程部署，以后拆分 worker 要改成共享计数。
- R8 手里有大量地址的攻击者能绕过按地址的限速。人机验证让每个账号、每封邮件都有成本；紧急时改为要求邀请码，或关掉某种方式。反过来，运营商级 NAT 后面很多正常用户共用一个 IPv4 地址，可能碰到每小时 5 个注册的上限；这个数可调，在公网测试环境实测后再定。
- R9 放行依赖 Synapse 在每次登录建设备之前调用 `check_login_for_spam`。升级 Synapse 时用集成测试和端到端检查确认。
- R10 用完全天的短信预算，让所有人当天都收不到短信验证码。每条都要答题、受地址和号码的限额，所以攻击者要很多地址和算力；预算用完时记一条错误日志，运营者可以调高预算、提高手机号的人机验证难度，或暂时要求邀请码。预算是挡住费用欺诈（T25）的最后一道，宁可当天停发也不能让费用失控。
- R11 Google 和 Apple 对自己账号的认定完全可信：它们能为任何 `sub` 签发令牌，第三方账号被盗就等于 U社 账号被盗，和 R1 的邮箱一样。模块能挡住的是别的应用、别的服务器和用过的令牌（T29、T30）。
- R12 第三方账号被停用、删除或者撤销对 App 的授权，U社 账号不会跟着变，只是不能再用这种方式登录；Apple 的服务器通知（账号删除、撤销同意）没有接。被回收的 Google 账号不会重复使用 `sub`，所以不会落到别人手里。
- R13 拿着旧种子的人可以抢在本人之前更换密钥，或者直接完成接管，本人的设备随之登出；更换挽回不了已经被别人抢先接管的账号，这是需求写明的（R04-13），App 在更换密钥的界面说明。他还能拿旧的根密钥到别的服务器上注册出同样的账号 ID，见 WP4 的威胁模型。
- R14 注销账号时模块删掉它的全部密钥，所以这些公钥以后可以成为本服务器上别的账号更换后的新密钥。要做到这一点得持有私钥，也就是原主人或者偷到私钥的人，换到的账号 ID 也不同，所以不另外记住注销账号的密钥。
- R15 更换之后 Synapse 的管理接口长时间不可用时，其他设备在补做成功之前仍然在线；这时服务器本身也不能正常使用。
- R16 本机上的其他程序（比如被攻破的 coturn）直连 127.0.0.1:8008 时，模块把它当作入口代理，它可以在 `X-Usir-Client-Address` 里自称任何地址，绕过按地址的限速。所有容器共用宿主网络，入口代理才看得到 IPv6 客户端的真实地址；拿下本机程序的人能做的远不止绕过限速，这里不另设防。要堵上，可以让入口代理带一个只有它和模块知道的头，见后续工作。
- R17 age 不证明文件是谁加密的：拿到备份的公钥 `backup_recipient` 的人能做出一个这把密钥解得开的假备份，诱使运营者用它恢复，导出的数据库里可以是他想要的任何账号、密钥和设置。`--unpack` 只保证它写不到安装目录之外、带不进 set-uid 的文件和别的用户的文件、带不进 `install.sh` 不写的设置（T44），挡不住内容本身。应对：公钥和别的密钥一样只放在 `secrets/` 里（也在备份里，备份是加密的），部署说明写明不要公开它；备份放在只有运营者能写的地方，复制之后可以对照做备份时打印的 SHA-256。
- R18 恢复旧的备份（T45）。要不要让所有设备重新登录（`--logout-all`）由运营者判断：每次都这样做，收不到验证码的人就丢了账号；不做，备份之后移除的设备又登录着，只能请用户自己检查。备份之后换过密钥的账号，在服务器上回到换之前的密钥，拿着旧种子的人能登录，用新密钥反而登录不了原来的账号（T11、R13）。用最新的备份能缩短这段时间。
- R19 数据库的导出在打包时不加密地写在本机（`backups/.stage.*`，只有 root 读得到），机器正好在这时崩溃，它就留到下一次备份时才删掉。停在半路的恢复也一样：解开的备份，不加密的导出和全部密钥，留在安装目录的 `.restore` 里（只有 root 进得去），到用同样的命令再运行一次时才清掉；不再恢复的话，运营者要自己删掉。读得到它们的人已经是本机的 root，读得到在线的数据库和全部密钥。
- R20 开了口令以后，拿着号码或邮箱的人可以故意一直输错，让账号停在最长 24 小时的等待里，这段时间本人在新设备上也登录不了。已登录的设备不受影响，设置页看得到错了几次；本人还收得到验证码时，在这台设备上换一个口令，等待随之清零。没有已登录的设备的人只能等，或者找运营者。等待挡的是猜口令，宁可让本人多等，也不放宽。
- R21 设第一个口令只要一台已登录的设备。抢先完成了接管的人、拿到已解锁手机的人、偷到访问令牌的人都可以替账号设一个，本人就算拿回号码也登录不了，要找运营者。改成先验证一次也挡不住他们：这几种人大多同时收得到验证码；反而会挡住号码已经不在手里的本人。同样，手机在手里、验证码也收在这台手机上的人，能更改和关掉口令。
- R22 口令开着时，号码或邮箱的新主人登录不了原来的账号，也不能用它注册新账号（一个号码只对一个账号），要换一种方式注册。要放开它，得由收得到验证码又知道口令的人注销旧账号，号码易主以后这两样不在一个人手里；运营者也还没有放开一个号码的命令，见后续工作。
- R23 运营者判断错了就把账号交给了别人（T56）。小服务器的运营者认识自己的用户；官方服务器的运营者面对的是陌生人，多半核实不了，这时只能不关，账号要等本人找回已登录的设备。事后能从治理日志里查出是谁关的，但已经被读走的东西收不回来。
- R24 假的 App 或网站可以把验证码和口令一起骗走：口令挡的是拿到号码的陌生人，挡不住直接来骗本人的人。密钥身份的应答里写着服务器名，被骗签了也用不到别的服务器上（T10），但假的 App 同样能骗走助记词。
- R25 签名密钥泄露过、已经换掉的服务器：Matrix 按事件上写的时间找当时有效的公钥，所以拿着旧密钥的人以后仍然能造出时间写在作废之前的事件，经他自己的服务器送进这里的账号所在的房间，包括以社群管理员的名义。请求别的服务器这样的即时动作不行，最多过一天（对方缓存公钥的时间）旧密钥就用不了。协议里没有办法堵上，只能靠备份的加密和分开存放的密钥不让它泄露。
- R26 `identity_key` 和 `evidence_key` 泄露了也换不了：换掉前者，用邮箱和手机号注册的账号全都登录不了；换掉后者，以前的举报内容打不开。同时拿到数据库的人能试出手机号和猜得到的邮箱，能离线试登录保护口令（Argon2id 让每次都要花时间和内存，挡不住很简单的口令），能读封存的举报内容。部署说明要运营者告诉用户，并请设了口令的人换一个。
- R27 一台设备都没有的账号（刚注册，或者设备全都登出了），两次登录在同一刻到达、都没看到对方的设备时，两台都直接登录，不算接管，谁也看不到另一台；到下一次接管完成时才一起下线。要借它登录的人得收得到验证码，又正好碰上本人登录的那几毫秒；本人故意这样做只影响自己。
- R28 已经结束的设备极少数时候能多用一会儿：登录检查之后才建出来的，下一次清理（最多 30 秒）才登出；Synapse 的管理接口不可用时要等它恢复，和 R15 一样。
- R29 PostgreSQL 有几种错误的第一行本身就带着值，比如把文字当成数字（`invalid input syntax for type bigint: "…"`），两处日志都留着这一行：去掉它，磁盘满了这样的错误就看不到了。Synapse 和模块的语句里数字都由程序给出，不会这样出错；用户给的文字先查过 U+0000 和半个代理对。
- R30 Synapse 的安全更新发布以后，到每台自建服务器的运营者升级之前，别的服务器能照着公开的修复写出攻击（T63）。官方服务器由我们升级；自建服务器的运营者要自己运行一次 `install.sh`，现在也没有办法通知他们有新版本，这要在正式发布之前定下来。

## 第二、三阶段补进来的部分

- Google、Apple：二次验证已做（T34）。第三方账号被停用或转移（Apple 的账号删除和撤销授权的通知）暂不处理，见 R12。
- 登录保护口令：已做（T22、T23、T50 到 T56、R20 到 R24）。忘了口令、手边又没有已登录的设备时，由服务器的运营者核实是本人之后关掉（项目方 2026-12-22 定）。
- 更换密钥：已做（T35 到 T40、R13 到 R15）。旧密钥在提交更换的那个事务里失效；更换链由 App 发布在身份声明里，服务器只记下每把密钥和引入它的声明，和 WP4 的威胁模型对齐。
- 服务器的备份、升级前的自动备份和从备份恢复（第三阶段，一键部署的 `bin/backup` 和 `install.sh --restore`）：已做（T43 到 T48、R17 到 R19）；数据库或备份泄露以后让所有设备重新登录、换掉密钥（`bin/logout-all`、`install.sh --new-secrets`）：已做（T57、T58、R25、R26）。攻击者 E 改成拿到备份的人，加了本机上没有特权的用户和程序（攻击者 I）。
- 官方服务器的设置（第三阶段，`install.sh` 的 `--google-client-ids`、`--apple-client-ids`、`--sms-*` 和 `--directory-*`）：已做（T49）。Google 和 Apple 的客户端 ID 是公开值，核对令牌的威胁见 T28 到 T33。

## 后续工作

- 暂停期间自己注销的账号，身份散列一直留着（T24）。运营者事后解除暂停（例如申诉成立）时，这些散列不会自动释放；可以由治理部分在解除暂停时通知 WP1 删掉它们，和 WP10 一起在 G1 的安全评审上定。
- 运营者命令：把一个被运营商重新发放的号码（或邮箱）从旧账号上放开，让新主人能注册新账号（R22）。旧账号从此只有已登录的设备能用，要先想好怎样确认旧主人不再用它。
- 入口代理转给模块的请求带一个只有入口代理和模块知道的头，模块只信带着它的 `X-Usir-Client-Address`，堵上 R16。
- 在 G1 的安全评审上讨论要不要让访问令牌过期（Synapse 的可刷新令牌，要 WP3 的核心库支持刷新），以缩小 R6。
- 一键安装生成的配置里，发信只允许 STARTTLS 或 TLS（`smtp_security: none` 只给开发环境的 Mailpit 用）。已做：`server/deploy/install.sh` 的 `--smtp-security` 只接受 `starttls` 和 `tls`。

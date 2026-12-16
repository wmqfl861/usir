# WP1 服务器底座与登录

- 阶段：第一阶段（到 G1）
- 更新时间：2026-12-17

## 做到哪一步

第一阶段的第六批：“登录架构”的端到端检查、验证报告和威胁模型。之前的几批：登录的骨架 #10，邮箱验证码 #27，服务账号的限速豁免 #49，后台的登录、邀请码和可调数值 #50，通话中继的临时凭据 #54，二次验证和注销账号 #64，都已合并。

- 公共部分：C7 签名的做法（`common/signing.py`，对照 `contracts/testvectors/signing/` 全部通过）；按入口代理的头取客户端地址（`client_address_header`、`trusted_proxies`）；`server_info` 接口和各子包填自己那部分的入口；模块之间找对象的 `registry`。
- `auth`：Argon2id 的人机验证；登录放行和 Synapse 登录检查，只有模块放行的令牌登录能得到设备；单设备接管（进展续期、完成、超时下线、后来的登录替换）；密钥身份的注册和登录；邀请码的校验和扣次数；按地址的注册限速。
- 开发登录改走放行，返回值多了 `device_id`，原有工具不带设备 ID 照样能登录。
- 邮箱验证码：模块自己的 SMTP 客户端（地址不进日志），中英文同在一封邮件里；邮箱只存带密钥的哈希，验证码也只存哈希；身份密钥换了就拒绝服务；开始请求对有没有账号的地址回答一样，注册规则在核对验证码时才用；按客户端地址和按邮箱的发送限额。
- 接口约定：`LoginResult` 加 `device_id`，写定人机验证的算法和例子，`server_info.registration` 加 `login_methods`，补全密钥登录和接管的规则，新错误码 `USIR_AUTH_LOGIN_NOT_ALLOWED`。
- 后台：命令行 `usir-admin link --name <谁>` 离线签发一次性的登录链接（15 分钟、只能用一次、只对本服务器有效，令牌在 `#` 后面不进日志），后台网页拿它换 8 小时的会话 Cookie（HttpOnly、Secure、SameSite=Strict、只在 `/_usir/admin/` 下发送，库里只存散列）；邀请码的发放、列表、撤销；可调数值的读取和修改（立即生效，要么全改要么不改）。同一个命令行还能发邀请码、改可调数值、调用任何后台接口，网页后台没做好时用它代替。
- 中继凭据：按 TURN REST 的约定签发，coturn 自己核对；用户名里是每个账号每天换一次的随机标签，不是账号 ID，对应关系只在模块里；没有配置中继时 `server_info.relay.available` 为假、凭据接口答 404；有效期和经中继的单个文件上限是可调数值。
- 二次验证：邮箱验证码和密钥签名两种方式，换来的凭证 10 分钟内有效、只能用一次、只对一个账号和一种用途有效。Matrix 的二次验证用自定义类型 `org.usir.reauth`，凭证只对那一次会话有效；移除设备、重置加密身份时 Synapse 的 401 里只有这一种流程。邮箱方式的验证码发给任何给出的地址、回答都一样，邮件写明用途，人机验证和发送限额与登录验证码合计，官网注销时可以只凭邮箱找账号。二次验证的验证码和签名都不能用来登录，登录的验证码和挑战也不能用来二次验证。
- 注销（原计划在第三阶段，因为二次验证让 Synapse 自带的 `/account/deactivate` 也能走通，而它会跳过注销前的检查，所以一起做了）：凭二次验证的凭证调用，不需要设备；名下有社群时被 WP2 的钩子拒绝，凭证不作废；Synapse 停用时抹去资料（`erase`：资料清空，没在房间里的人看到它的消息是删去内容的），需求没有写明这一点，按应用商店“删除账号和相关数据”的要求这样定；之后删掉模块存的身份哈希（邮箱可以重新注册新账号）、密钥（密钥身份永远不能再注册）、接管、放行和二次验证。中途出错留下的标记由清理任务补做。Synapse 自带的注销接口用 `check_can_deactivate_user` 挡住，只放行管理接口。运营者停用的账号保留身份哈希。
- 端到端检查 `tests/e2e/wp1/login_architecture.py`：对着开发环境的 hs1（PostgreSQL、Mailpit）走完密钥身份注册和登录、登录检查、Synapse 的其他登录途径、二次验证、邮箱注册和接管、两种注销，加上 `--database` 时再查数据库导出和日志里有没有地址和验证码，约 2 分钟。`usir-cli` 能登录之前它直接发 HTTP。
- 验证报告 [01 登录架构](../verification/01-login-architecture.md)：G1 之前要拿到的部分结论为通过，主方案可行，不改用备选方案。顺带发现 `GET /login` 不列 `m.login.token`（应用不要按这个列表判断），列出了 `org.usir.reauth`（无害）。
- 威胁模型 [wp1-login](../threat-models/wp1-login.md)：资产、信任边界、八类攻击者、23 条威胁各自的应对和测试、9 条接受的剩余风险和后续工作。
- 服务账号的限速豁免（WP2 在两台服务器的测试里发现）：原来用模块回调 `get_ratelimit_override_for_user` 返回每秒 0 次、突发 0 次，Synapse 1.167 把它当成“一次都不许”，服务账号一个邀请都发不出；而且这个回调只有邀请的三个限速器会问，发消息、踢人和封禁的 `rc_message` 不问。现在改为每次启动经管理接口写 Synapse 自己的按账号覆盖（`override_ratelimit`，每秒 0 条即完全不限速），所有限速器都先查它。本机监听还没起来时重试约两分钟，仍然不行就启动失败，提示检查 `admin_api_base_url`。证据：`tests/common/test_service.py`，真实 Synapse 上服务账号连发 12 个邀请（超过邀请和消息限速的突发 10 次）的 `tests/integration/test_synapse.py::test_the_service_account_is_exempt_from_rate_limits`，去掉豁免时同一测试得到 429。

## 下一步

1. 请 WP0 把端到端检查接进每晚的流水线（要先装 `server/synapse-modules/requirements-dev.txt`）。
2. 配置基线第一版，按 30 个频道、连续批准 10 人实测限速。
3. 一键安装脚本，资源压测脚本。
4. 威胁模型的后续工作：服务账号换令牌的运营者命令；G1 安全评审讨论访问令牌要不要过期；安装脚本只允许加密的发信。
5. 中继的流量上限在第三阶段。

## 已经达到的验收标准

- “登录架构”验证（G1 之前的部分）：邮箱验证码和密钥身份、令牌登录、登录的放行、二次验证和单设备接管在开发环境跑通；Synapse 1.167.0 的其他登录途径逐条被拒。证据：[验证报告 01](../verification/01-login-architecture.md)，`tests/e2e/wp1/login_architecture.py`。
- 没有经过模块放行的登录全部被拒绝：别的设备 ID、不带设备 ID、重复使用、别处签发的令牌、密码登录、服务账号、二次验证的凭证都得不到设备。证据：`tests/auth/test_logins.py`、`tests/auth/test_reauth.py::test_a_credential_never_logs_in`；真实 Synapse 上的 `tests/integration/test_synapse.py::test_logins_the_module_did_not_grant_are_refused`、`test_second_verification_and_deactivation`。
- 二次验证（“登录架构”验证的一项）：凭证绑定用途、账号和 Matrix 会话，只能用一次，过期作废；邮箱和密钥两种方式。证据：`tests/auth/test_reauth.py`，真实 Synapse 上移除设备的 `test_second_verification_and_deactivation` 和邮件的 `test_second_verification_codes_by_email`。
- 注销接口凭二次验证的凭证执行、不需要设备，名下有社群时被拒；注销后账号 ID 不能再注册，Synapse 自带的注销被挡住。证据：`tests/auth/test_deactivate.py`，真实 Synapse 上的 `test_second_verification_and_deactivation`。
- 单设备接管：完成后旧设备下线，10 分钟没有进展时新设备下线、续期之后不会，旧设备不参与也能完成。证据：`tests/auth/test_takeover.py`，真实 Synapse 上的 `test_key_identity_registers_logs_in_and_takes_over`。
- 密钥身份（部分）：用测试向量的密钥注册和登录，账号 ID 与 `account-id/key.json` 一致；签给另一个服务器名的应答失败；同一份应答只能用一次。证据：`tests/auth/test_keys.py`、`tests/auth/test_ids.py`。“更换密钥后旧密钥不能登录”的判断已写好并有测试，更换接口在第三阶段。
- 人机验证和注册限速（部分）：没有答题的注册被拒绝；同一地址超过上限后被拒绝，IPv6 按 /64；调高难度、关闭注册方式、改为要求邀请码之后不用重启，下一次注册就按新设置执行。证据：`tests/auth/test_pow.py`、`test_keys.py`、`test_service.py`。
- 要求邀请码时，没有、错误、用完、撤销、过期的邀请码都被拒绝。证据：`tests/auth/test_keys.py::test_invite_codes`、`test_revoked_and_expired_invite_codes`，邮箱的 `tests/auth/test_email.py::test_an_invite_code_is_checked_at_the_start_and_used_at_registration`、`test_an_invite_code_used_up_meanwhile`。
- 邮箱验证码的注册和登录（五种方式里的第一种）：新地址注册、老地址登录并开始接管、地址按规范形式比较、错的验证码倒数、过期和用过的作废。证据：`tests/auth/test_email.py`、`test_codes.py`，真实 Synapse 和 SMTP 上的 `tests/integration/test_synapse.py::test_email_codes_register_and_log_in`。
- 后台用命令行签发的一次性链接登录：链接只能用一次，伪造、过期、别的服务器的链接换不到会话，没有会话或会话过期、退出后的请求都被拒绝，别的网站发起的写操作和换会话被拒绝；邀请码能发放、列出和撤销；可调数值改了立即生效，不合法的修改一项都不改；命令行的每个命令在真实 Synapse 上跑通。证据：`tests/auth/test_admin.py`、`tests/auth/test_admin_cli.py`，真实 Synapse 上的 `tests/integration/test_synapse.py::test_admin_session_and_its_checks`、`test_admin_api_invite_codes_and_config`、`test_admin_command_line`。
- 服务器信息接口和中继凭据：`server_info` 的 `relay` 部分；凭据的口令能按 coturn 的算法核对，标签里没有账号 ID，每天更换，没有登录拿不到。证据：`tests/relay/test_relay.py`，真实 Synapse 上的 `tests/integration/test_synapse.py::test_relay_credentials`。经 coturn 实际中继的一项留给开发环境的冒烟测试和“中继”这项验证。
- 自检里“没有明文邮箱”（部分）：数据库和 Synapse 日志里找不到测试用的邮箱地址和验证码。证据：`test_email_codes_register_and_log_in`、`tests/auth/test_identities.py::test_the_table_holds_no_address`、`test_email.py::test_logs_carry_no_address_or_code`。一键部署的自检脚本到时复用同样的检查。

## 没有解决的问题

- 人机验证的默认难度按估算定（服务器上每次尝试约 4 毫秒，中端手机估计 15 到 30 毫秒），要等 WP3 在真机上测了再调。
- 注销前的检查和停用之间有很短的空档：检查通过后、Synapse 停用前，同一账号的另一台设备如果正好新建社群，这个社群就没有群主了。要同一个人用两台设备同时操作，写进威胁模型，不另加锁。
- 官网的注销入口用邮箱时也要答人机验证题（与登录相同，否则二次验证会成为不用答题就能发邮件的口子），WP10 的网页要能算 Argon2id。
- 有人反复给别人的邮箱申请验证码，可以在一天内用完这个邮箱的 10 封限额，让本人当天收不到验证码。每次申请都要答一道人机验证题，所以这种骚扰有成本；限额是在“不让人用邮件轰炸别人”和“不让人把别人锁在门外”之间取的折中，写进威胁模型，实测后再调。

## 正在等什么

- 公网测试环境：需要 Ak 提供两台服务器和一个测试域名（第一阶段的“公网测试环境”和大陆连接的实测要用）。

## 需要的真实凭据

无。短信服务商、Google 和 Apple 的凭据到第二、三阶段再提。

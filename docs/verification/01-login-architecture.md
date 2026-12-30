# 01 登录架构

- 负责方：wp1（配合：wp3、wp4）
- 状态：已有结论（G1 之前要拿到的部分）；两个平台上的应用要等 WP3、WP4 接上后复核
- 结论：通过。主方案“服务器的传统登录接口加自研模块”可行，不改用备选方案
- 日期：2026-12-17

## 要回答的问题和通过标准

需求文档验证表里的这一项：

| 验证项 | 通过标准 | 不通过时 |
| --- | --- | --- |
| 登录架构：邮箱、手机号和密钥身份怎样接入 Matrix 的登录 | 选定一条路线，各种登录方式在两个平台上都能跑通 | 主方案是服务器的传统登录接口加自研模块。走不通时，改为自建登录服务接在 Matrix 认证服务的上游 |

开发计划的验证门槛表把它分成三段。G1 之前：邮箱验证码和密钥身份两种方式、令牌登录、登录的放行、二次验证和单设备接管，对着本地环境跑通。G1 的结论：“路线选定：传统登录接口加自研模块可行，登录的放行挡得住其他登录途径”。最终：五种方式在两个平台上都跑通才算通过，第三方账号的系统组件和网页流程在 G3 的真机走查里确认。

这份报告回答 G1 之前的五个问题：

1. 不改 Synapse，只用它公开的模块接口，能不能把邮箱验证码和密钥身份接到 Matrix 的标准登录上？
2. 登录的放行挡不挡得住其他登录途径？也就是 Synapse 1.167.0 里每一条能拿到账号、设备或访问令牌的路，是不是都关着，或者都要经过放行。
3. 二次验证：Synapse 自己要求用户交互验证（UIA）的操作，比如移除设备、重置加密身份、注销，能不能只接受我们的验证方式？
4. 单设备接管：一个账号同时只有一台设备，新设备登录后旧设备下线，能不能由模块做到？
5. 这样做会不会把邮箱地址和验证码留在服务器的数据库和日志里？

## 做法

### 路线

- 各种登录方式的接口都在模块里。`usir_synapse.auth` 在 `/_usir/client/v1/auth/` 下提供人机验证、邮箱验证码、密钥身份、接管、二次验证和注销（C3，`contracts/http/client-auth.yaml`）。
- 一种方式验证通过后，模块记下一条放行（账号、应用必须用的设备 ID、是不是接管），再用 `ModuleApi.create_login_token` 向 Synapse 要一个一次性的登录令牌（`auth_provider_id` 是 `usir`，2 分钟有效）。
- 应用拿着令牌走 Matrix 的标准登录：`POST /_matrix/client/v3/login`，类型 `m.login.token`，带上放行给的设备 ID。登录之后的同步、加密、推送都是标准的 Matrix。
- 登录的放行：Synapse 每一次登录在建设备之前都会调用模块的 `check_login_for_spam`。在 1.167.0 里，所有登录类型（密码、令牌、JWT、应用服务、模块注册的类型）最后都走 `LoginRestServlet._complete_login`，调用点只有这一个。模块只放过自己签发的令牌，而且账号和设备 ID 都要对得上一条没用过的放行；放行在找到它的同一个事务里用掉。其余的登录一律回答 403 `USIR_AUTH_LOGIN_NOT_ALLOWED`。
- 二次验证：模块注册了一种 UIA 类型 `org.usir.reauth`。基线关掉了密码，账号也都没有密码，所以 Synapse 要求 UIA 时只列这一种流程。凭证用 `/auth/reauth/start` 和 `/auth/reauth/verify` 凭邮箱验证码或密钥签名换来，只对一个账号、一种用途、一次 UIA 会话有效，10 分钟内只能用一次。
- 注销走模块的 `/auth/deactivate`，先问社群服务能不能注销。Synapse 自带的 `/account/deactivate` 用第三方规则 `check_can_deactivate_user` 挡住，只放行管理接口。
- 单设备接管：模块记录接管、按新设备报告的进展计时，经 Synapse 的管理接口让旧设备或超时的新设备下线。
- 配置基线（`server/deploy/dev/synapse/baseline.yaml`）关掉 Synapse 自己的注册和密码登录；单点登录、CAS、JWT、应用服务、共享密钥注册都不配置；访客和“用已有会话要登录令牌”保持默认的关闭。入口代理不转发 `/_synapse/admin`。

用到的 Synapse 接口只有模块接口和本机的管理接口：`check_login_for_spam`、`create_login_token`、`register_password_auth_provider_callbacks` 的 `auth_checkers`、`check_can_deactivate_user`，以及管理接口的停用和下线。没有改 Synapse 的代码，也不读写 Synapse 自己的表。

### 三层检查

| 层 | 环境 | 规模 | 什么时候跑 |
| --- | --- | --- | --- |
| 单元测试 | 模拟的 Synapse 模块接口（`common/testing.py`） | `tests/auth/` 339 个，`tests/dev/` 39 个 | 每个改到服务器的 PR，CI 的 `server / modules` |
| 集成测试 | 子进程里的真实 Synapse 1.167.0（SQLite），加一个假的 SMTP 服务 | `tests/integration/test_synapse.py` 18 个 | 同上 |
| 端到端检查 | 开发环境：两台 Synapse 1.167.0（PostgreSQL 18.7），入口代理 Caddy 2.11.9，Mailpit v1.35.1，coturn | `tests/e2e/wp1/login_architecture.py`，每次用新的邮箱和密钥 | 在开发容器里手动跑（本报告）；每晚的流水线等 WP0 接上 |

端到端检查用 Python 标准库直接发 HTTP，密钥签名借用模块的 `common/signing.py`，验证码从 Mailpit 的接口里取。它检查下面这些（为了让等验证码的时间重叠，实际执行时邮箱的几步穿插在中间）：

1. 密钥身份：答题加签名注册，签给 hs2 的应答被拒，然后登录；
2. 登录检查：用过的令牌、别的设备 ID、不带设备 ID、密码登录都得不到设备；
3. 其他途径：`GET /login` 列出的方式，以及注册、访客、共享密钥注册、JWT、CAS、单点登录、应用服务登录、用已有会话要令牌、管理员“以某人身份登录”、重设密码；
4. 二次验证：移除设备时 UIA 只有 `org.usir.reauth`，凭证拿去 `/login` 不行，新凭证能移除设备，Synapse 自带的注销即使过了 UIA 也被拒；
5. 邮箱：注册并登录，第二次登录发起接管，新设备续期、完成，旧设备下线；
6. 凭邮箱注销（不给账号 ID，和官网一样）：邮件写明用途，注销后同一个邮箱能注册新账号；
7. 凭密钥注销：不需要设备，之后这个密钥身份不能再注册；
8. 加上 `--database` 时，在 hs1 的数据库导出和日志里找这次用过的地址和验证码。

同一个邮箱一分钟只能收一封验证码，检查交错使用两个邮箱，跑一遍约 2 分钟，大部分时间在等。

这次的端到端检查直接发 HTTP，不经过核心库。经过核心库的登录，后来由整个 App 的核心库对着同一套服务器走：`core/usir-core/tests/devserver/` 的 `account.rs` 和 `keys.rs`。

## 数据

### 端到端运行

2026-12-16 18:54（UTC），开发环境跑在 `main` 的 5d74ce5 上：

```text
ok   key identity: registered with a puzzle and a signature, answer for hs2 refused, logged in
ok   login check: used token, other device ID, no device ID and password get no device
ok   other routes: GET /login offers ['m.login.application_service', 'org.usir.reauth']; 10 other ways refused
ok   second verification: only org.usir.reauth, no device from /login, removed a device
ok   Synapse's own deactivation is refused, even after a passed UIA stage
     waiting 58s: one code a minute per address
ok   email: registered, second login took over, renewed, completed, first device logged out
     waiting 61s: one code a minute per address
ok   deactivation by email, without the account ID: deactivated, the address registers anew
ok   deactivation by key: deactivated without a device, the key identity cannot register again
ok   hs1's database and log hold none of the addresses and codes of this run
login architecture end-to-end run passed

real	2m5.102s
```

同一天在这之前还完整跑过两次，结果一样（2 分 3 秒、2 分 4 秒）。同一个开发环境的冒烟测试（`tools/dev/env.sh smoke`，20 项，包括 hs1 PostgreSQL 上的邮箱登录和后台登录链接）也通过。单元测试（整个模块包 971 个）用时 13 秒，集成测试（23 个，其中 WP1 的 18 个）用时 23 秒，全部通过。

### 五个问题的结果

| 问题 | 结果 | 证据 |
| --- | --- | --- |
| 1 邮箱验证码 | 新地址注册并登录，老地址登录并发起接管；地址按规范形式比较；错的验证码倒数，过期的和用过的作废 | `tests/auth/test_email.py`、`test_codes.py`；集成测试 `test_email_codes_register_and_log_in`；端到端第 5 步 |
| 1 密钥身份 | 答题加签名注册，账号 ID 由密钥算出，与测试向量一致；签给别的服务器的应答被拒；同一份应答只能用一次 | `tests/auth/test_keys.py`、`test_ids.py`；集成测试 `test_key_identity_registers_logs_in_and_takes_over`；端到端第 1 步 |
| 1 令牌登录 | 应用用标准的 `m.login.token` 加放行的设备 ID 登录，登录到的正是放行的账号和设备 | 同上各项 |
| 2 放行挡住其他途径 | 见下一张表，全部拒绝 | `tests/auth/test_logins.py`；集成测试 `test_logins_the_module_did_not_grant_are_refused`；端到端第 2、3 步 |
| 3 二次验证 | 移除设备时 401 里只有 `[org.usir.reauth]`；凭证拿去 `/login` 得不到设备，而且随即作废；新凭证移除了设备；Synapse 自带的注销在 UIA 通过后仍被 403 挡住；邮箱和密钥都能用来注销，注销不需要设备 | `tests/auth/test_reauth.py`、`test_deactivate.py`；集成测试 `test_second_verification_and_deactivation`、`test_second_verification_codes_by_email`；端到端第 4、6、7 步 |
| 4 单设备接管 | 第二台设备登录后，旧设备看得到等待中的接管和新设备 ID；新设备续期、完成后旧设备的令牌失效；10 分钟没有进展时新设备下线 | `tests/auth/test_takeover.py`；集成测试 `test_key_identity_registers_logs_in_and_takes_over`；端到端第 5 步 |
| 5 不留地址和验证码 | 数据库导出和 Synapse 日志里都找不到这次用过的地址、地址的本地部分和注销用的验证码 | `tests/auth/test_identities.py::test_the_table_holds_no_address`、`test_email.py::test_logs_carry_no_address_or_code`、`test_reauth.py::test_only_hashes_are_stored`；端到端第 8 步 |

### 其他登录途径

下表是开发环境 hs1 的实际回答（端到端第 2、3 步），每一行都由端到端检查或注明的测试核对。

| 途径 | 回答 | 挡住它的是 |
| --- | --- | --- |
| `GET /login` 列出的方式 | 只有 `org.usir.reauth` 和 `m.login.application_service` | 基线；这两种的结果见下面 |
| 密码登录 `m.login.password` | 400，密码登录已关闭 | 基线的 `password_config.enabled: false`；就算打开，登录检查也会拒绝（`test_every_other_login_is_refused`） |
| 用过的登录令牌 | 403 | 令牌和放行都只能用一次 |
| 放行之外的设备 ID，或者不带设备 ID | 403 `USIR_AUTH_LOGIN_NOT_ALLOWED` | 登录检查 |
| 别处签发的登录令牌（单点登录或 Synapse 自己签发的） | 403 `USIR_AUTH_LOGIN_NOT_ALLOWED` | 登录检查只认模块签发、有放行的令牌（`test_tokens_issued_by_others_are_refused`） |
| 二次验证的凭证 `org.usir.reauth` | 403 `USIR_AUTH_LOGIN_NOT_ALLOWED`，凭证作废 | 登录检查 |
| 服务账号 | 403 | 登录检查（`test_the_service_account_never_logs_in`） |
| JWT `org.matrix.login.jwt`、CAS `m.login.cas` | 400 | 没有配置；配置了也要过登录检查 |
| 单点登录 `/login/sso/redirect` | 404 | 没有配置 OIDC、SAML、CAS |
| 应用服务登录 `m.login.application_service` | 401 | 没有注册任何应用服务；有了也要过登录检查 |
| 注册 `/register` | 403，注册已关闭 | 基线的 `enable_registration: false`（模块自己用模块接口建账号，不受它影响） |
| 访客 `/register?kind=guest` | 403 | `allow_guest_access` 默认关闭 |
| 共享密钥注册 `/_synapse/admin/v1/register` | 400，没有启用 | 不配置 `registration_shared_secret`；入口代理不转发 `/_synapse/admin`（冒烟测试的入口一项） |
| 用已有会话要登录令牌 `/login/get_token` | 404 | `login_via_existing_session` 默认关闭；打开了，那个令牌也过不了登录检查 |
| 管理员“以某人身份登录” `/_synapse/admin/v1/users/{id}/login` | 403，不是管理员 | 服务器上唯一的管理员是服务账号，它从不经接口登录；入口代理不转发 |
| 用邮件重设密码 | 400，已关闭 | 密码关闭 |
| 开发登录 `/auth/dev/login` | 只在开发环境有 | `usir_synapse_dev` 在开发域名以外拒绝加载（`tests/dev/test_dev_login.py::test_module_refuses_to_load_on_a_real_server`），一键安装不带它；它签发的令牌同样要过放行 |

顺带发现的两点，都不影响结论：

- `GET /login` 不列 `m.login.token`。Synapse 只在配置了单点登录或打开“用已有会话要登录令牌”时才列它，但照样接受这种登录。应用不要按这个列表判断能不能用令牌登录，按 C3 直接用。
- `GET /login` 列出了 `org.usir.reauth`：Synapse 把模块注册的 UIA 类型也当成登录类型列出来。用它登录会被拒绝、凭证随即作废；别的 Matrix 客户端遇到不认识的类型会忽略它。

## 结论

通过（G1 之前要拿到的部分）。主方案可行：Synapse 1.167.0 的传统登录接口加 U社 模块，就能把邮箱验证码和密钥身份接到 Matrix 的标准登录上，而且只用模块接口，不改 Synapse。登录的放行挡得住其他登录途径：上表列出的每一条路都被拒绝，挡住它们的是登录检查本身，配置基线是第二道。二次验证、注销和单设备接管也由模块做到了。不改用备选方案。

对各工作包的影响：

- WP3、WP4（客户端）：登录一律用 `m.login.token` 加放行给的 `device_id`，不要看 `GET /login` 的列表。移除设备、重置加密身份时遇到 UIA 的 401，按 C3 先做二次验证再重发原请求。注销调用 `/auth/deactivate`。
- WP10（官网）：网页上的注销走邮箱二次验证，网页要能算 Argon2id 的人机验证题。
- WP0：每晚的端到端流水线加上这个检查（命令见下）。升级 Synapse 的 PR 要通过集成测试和这个检查。

这个方案依赖 Synapse 在每次登录建设备之前都调用 `check_login_for_spam`。这是模块接口，1.167.0 里只有一个调用点，所有登录类型都经过它；Synapse 每次升级都用上面的集成测试和端到端检查确认这一点。另外，Matrix 规范从 v1.15（2025 年 6 月）起加入了基于 OAuth 2.0 的新认证接口，和传统登录接口并存，matrix.org 自己的服务器已经改用 Matrix 认证服务。写这份报告时，Synapse 1.167.0 仍然完整支持传统接口和本方案用到的模块回调。如果以后 Synapse 要求改用新接口，就改用需求写明的备选方案。

## 复现命令

```sh
git clone https://github.com/wmqfl861/usir.git && cd usir
python3.13 -m venv .venv && . .venv/bin/activate
pip install -r server/synapse-modules/requirements-dev.txt

# 单元测试和集成测试（集成测试在子进程里启动真实的 Synapse）
(cd server/synapse-modules && python -m pytest tests/auth tests/dev tests/integration/test_synapse.py)

# 开发环境（需要 Docker）
tools/dev/env.sh up
tools/dev/env.sh smoke
PYTHONPATH=server/synapse-modules python tests/e2e/wp1/login_architecture.py --database
tools/dev/env.sh reset
```

端到端检查每跑一遍，从本机地址发出 5 封验证码；hs1 对同一个客户端地址允许先发 10 封，之后每小时 10 封。一小时内要连着跑很多遍，可以先用 `docker compose -f server/deploy/dev/compose.yaml restart hs1` 清零计数。

## 留到 G1 之后补的部分

- 两个平台：安卓和 iOS 上的应用跑通五种方式（WP3 的核心库、WP4 的应用）。经过核心库的端到端检查在 `core/usir-core/tests/devserver/`。
- 手机号、Google、Apple：第二阶段先对着开发环境的替身（短信和第三方登录的假服务）跑通，系统组件和网页流程在 G3 的真机走查里确认。
- 更换密钥和登录保护口令在第三阶段做完，说明在 `server/synapse-modules/README.md`。端到端检查的邮箱账号都设了口令：没有口令登录和注销都被拒，更改要二次验证，运营者的命令能关掉它。
- 人机验证的难度按 WP3 在真机上测得的时间校准。
- 公网测试环境搭好后在上面重跑一遍（等两台服务器和测试域名）。
- 每晚的流水线接上这个检查（WP0）。

# 本地开发环境

两台互相联邦的 Synapse（`hs1.usir.test`、`hs2.usir.test`），各带 PostgreSQL、入口代理和 coturn，外加社群目录服务，以及邮件、短信、第三方登录和推送的替身。用根目录的 `tools/dev/env.sh` 操作，不要直接调用 `docker compose up`：`env.sh` 会先生成 TURN 的共享密钥和两台服务器上 U社 模块的密钥、从源码构建目录服务和后台网页的镜像，启动后再把入口代理的 CA 证书取出来。

```sh
tools/dev/env.sh up      # 启动并等到全部健康；改了代码或拉了主干以后再跑一次
tools/dev/env.sh smoke   # 冒烟测试（会先启动只供检查用的 ingress-echo）
tools/dev/env.sh logs hs1
tools/dev/env.sh ca      # 入口代理的 CA 证书路径
tools/dev/env.sh down    # 停止，保留数据
tools/dev/env.sh reset   # 停止并删除全部数据、CA、TURN 密钥和模块的密钥
tools/dev/env.sh admin hs1 link --name 我   # 后台的一次性登录链接，见下文
USIR_DEV_LIMITS=baseline tools/dev/env.sh up   # 用配置基线的限速，见下文
USIR_DEV_BUILD_CA=<代理的 CA 证书包> tools/dev/env.sh up   # 在重新终结 TLS 的代理后面构建，见“目录服务”
USIR_DEV_HS2_FROM=<另一份检出> tools/dev/env.sh up   # hs2 用那里的模块和设置，比如旧的一版（hs1 用 USIR_DEV_HS1_FROM）；先 reset
```

## 改了代码以后

再跑一次 `tools/dev/env.sh up`，`git pull` 或者并入主干以后也一样。各个服务只在启动时读仓库里挂进去的文件：Synapse 读自己的配置和 `server/synapse-modules/` 的模块，入口代理读 `Caddyfile`，替身读 `fakes/`。`env.sh up` 找出启动以后文件又变过的服务（`tools/dev/stale.py` 比较修改时间，`tests/` 不算），重启它们并说明是哪几个，别的不动。`env.sh smoke` 开始前也这样查一遍。目录服务和后台的网页是构建出来的，源码变了，`env.sh up` 会重新构建。

不这样做，服务器跑的还是旧的模块，测试的结果和代码对不上：冒烟测试、`tests/e2e/`，以及核心库连开发环境的测试（`cargo test --test devserver`）都会这样。

模块启动失败时 Synapse 照常运行，只是 `/_usir` 一律答 503。`env.sh up` 最后问一下两台服务器的模块，没起来就报错，写出日志里的原因。

几个检出目录（比如 `git worktree`）共用同一份数据，因为数据在 Docker 的卷里；模块的密钥却在各自的 `server/deploy/dev/.local/` 里。所以换一个目录 `env.sh up`，模块可能因为密钥和数据对不上而起不来，报 `IdentityKeyMismatchError`。这时把原来那个目录的 `.local/` 拷过来，或者 `env.sh reset` 删掉数据从头开始。

## 服务和端口

端口都只发布在本机的 `127.0.0.1` 上。

| 服务 | 本机地址 | 说明 |
| --- | --- | --- |
| `hs1` | `http://127.0.0.1:8008` | Synapse 1.167.1，服务器名 `hs1.usir.test`。这是直连 Synapse 的客户端接口，不经过入口代理。模块直接从 `server/synapse-modules/` 的源码加载 |
| `hs1-ingress` | `https://127.0.0.1:8443` | hs1 的入口代理（Caddy 2.11.9）。在开发网络里它就是 `hs1.usir.test`，别的服务器经它联邦 |
| `hs1-turn` | `127.0.0.1:3478`，UDP 和 TCP | hs1 的 coturn 4.19.2 |
| `hs1-db` | 不发布 | PostgreSQL 18，免密码连接 |
| `hs2`、`hs2-ingress`、`hs2-turn`、`hs2-db` | `8009`、`8444`、`3479` | 第二台服务器，和第一台一样 |
| `hs3`、`hs3-ingress` | `http://127.0.0.1:8010`，入口代理不发布 | 不带 U社 模块的 Matrix 服务器，平时不启动，见“不带 U社 模块的服务器” |
| `mail` | SMTP `127.0.0.1:1025`，收件箱 `http://127.0.0.1:8025` | Mailpit 1.35.1 |
| `fakes` | `http://127.0.0.1:8090` | 短信、第三方登录和推送的替身，外加解人机验证题的帮手，代码在 `fakes/fakes.py` |
| `directory` | `http://127.0.0.1:8092` | 社群目录服务（C6，WP10），从 `server/directory/` 的源码构建，见下文 |
| `directory-db` | 不发布 | 目录服务的 PostgreSQL 18，免密码连接 |
| `admin-ui` | 不发布 | 后台的网页（WP10 的 `web/admin`），从源码构建，拷进卷 `admin-ui` 就退出，见“后台的网页” |
| `ingress-echo` | `https://127.0.0.1:8445` | 只在 `env.sh smoke` 时启动：同一份入口代理配置，上游换成原样回显请求头的替身，用来检查代理转发给 Synapse 的内容。它的后台只让一个谁也没有的地址打开（`install.sh --admin-from`），所以也看得到别的地址绕不绕得过去 |

容器之间的地址：Synapse 是 `hs1:8008`、`hs2:8008`，邮件是 `mail:1025`，替身是 `fakes:8090`，目录服务是 `directory:8090`。开发网络固定为 `10.231.0.0/24`，入口代理是 `10.231.0.10`（hs1）和 `10.231.0.20`（hs2），coturn 是 `10.231.0.11` 和 `10.231.0.21`，Synapse 是 `10.231.0.12` 和 `10.231.0.22`，其他容器的地址在 `10.231.0.128/25` 里分配。Synapse 的地址也固定，是因为两台一起重启时可能互换地址，而目录服务会把查到的地址记住十分钟，这段时间里就会去问错的那一台。

## Synapse 的配置

`synapse/` 下的文件按这个顺序加载，后加载的文件整个替换前面同名的顶层键：

1. `baseline.yaml`：配置基线的初版，按计划“技术方案”页的“服务器的配置基线”一节写出。这个文件归 WP1（`OWNERS.yaml`），WP1 实测后调整数值，正式部署也从这份出发。
2. `common.yaml`：开发环境共用的设置：监听端口、经入口代理联邦、信任 Caddy 的本地 CA、放行开发网络的出站请求、联邦的退避（见“已经核实的行为”）、加载两个模块，U社 模块的邮箱登录、后台的登录链接和通话中继（见下文）。模块的配置只有一处每台服务器不同：中继地址里 coturn 的端口。`modules` 是一个顶层键，没法按服务器拆开，所以这里写成 `@TURN_PORT@`，Synapse 容器启动时把它换成这台服务器的 `USIR_TURN_PORT`（`compose.yaml`，hs1 是 3478，hs2 是 3479），加载换好的 `/data/common.yaml`。同样的道理，模块的配置也没法按限速模式拆开：行尾注释是 `@limits=loose@` 或 `@limits=baseline@` 的行，只在 `USIR_DEV_LIMITS` 是这种模式时留在 `/data/common.yaml` 里。
3. `limits-loose.yaml` 或 `limits-baseline.yaml`：限速。默认是宽松的那份，因为测试会从同一个地址连续登录、建房和发消息。`USIR_DEV_LIMITS=baseline` 时换成空文件，限速完全按基线，WP1 实测限速和检查基线时用它。CI 两种都跑一遍冒烟测试。发消息的频率由模块按账号计数（#84，可调数值 `common.messages_per_minute` 和 `common.message_burst`，默认每分钟 12 条、连发 10 条），这两份文件管不到；宽松模式下 `common.yaml` 里标了 `@limits=loose@` 的一行把它设成 0，模块不计数，基线模式按模块的默认值计数。模块按客户端地址的限速也一样：本机来的请求都算同一个地址，测试一起登录就要互相等，所以宽松模式下开发登录模块把它关掉（`address_limits: false`），按账号、按服务器和按收件人的仍然有效。
4. `hs1.yaml`、`hs2.yaml`：服务器名、数据库和签名密钥。

这四步是 hs1 和 hs2 的，`hs3.yaml` 是另一台不带模块的服务器的，见“不带 U社 模块的服务器”。

`common.yaml`、两份限速和 `hs1.yaml`、`hs2.yaml` 都不能和 `baseline.yaml` 有同名的顶层键，否则开发环境跑的就不是基线；例外只有 `limits-loose.yaml` 的几个 `rc_*`。`tools/tests/test_dev_config.py` 检查这一条，`baseline.yaml` 新加的键和后面的文件重名时，找集成值守把两边的设置合进后面的文件。

Synapse 只在启动时读这些文件（容器入口在启动时生成 `/data/common.yaml`），改了以后再跑一次 `env.sh up`。

两台服务器的监听都是 `x_forwarded: false`。签名密钥在第一次启动时由 Synapse 生成，存在数据卷里。

## 入口代理

`ingress/Caddyfile`，每台服务器一个实例，按配置基线的要求：

- 不转发 `/_synapse/admin`，换大小写、百分号编码、多余的斜杠或 `..` 也一样，一律返回 404。管理接口只给本机的模块和命令行用。`/_usir/internal/` 同样不转发，那是模块只答给代理的。
- 只转发 App、别的服务器和后台用到的地址：`/_matrix/` 下的 `client`、`media`、`key` 和 `federation`，还有 `/_usir/`、`/admin/` 和 `/.well-known/matrix/`，其余的一律 404。这样 Synapse 自带的网页（`/_matrix/static/`、`/_synapse/client/`）从外面打不开：它们和后台同源，哪一页有漏洞，就能以正在用后台的运营者的名义做事。客户端接口里也有几页（在浏览器里登录、确认邮箱用的，App 都不用），所以除了 `/admin/`，放行的应答都带 `Content-Security-Policy: sandbox`，当网页打开时脚本不运行，也不算同源。以后要用别的地址，两份 `Caddyfile` 一起加。
- 拒绝被屏蔽的服务器发来的联邦请求：`/_matrix/federation/` 下的每个请求，先把请求头（不带正文）发给模块的 `/_usir/internal/v1/federation_check`，答 200 才转给 Synapse；`X-Matrix` 头里写的服务器在屏蔽名单里就答 403，原样还给对方。模块没起来或出错时对方得到 5xx，过一阵再试。这一步不验签，验签仍由 Synapse 做。`/_matrix/key/` 不问。做法和理由见 [ADR 0004](../../../docs/adr/0004-server-blocking.md) 的第 6 条（WP10）。代理和模块要一起更新：旧的模块没有这个接口，代理会把联邦请求全部拒绝。
- 只在 `/_usir/client/v1/auth/` 和 `/_usir/public/` 两组路径上，把对端地址写进 `X-Usir-Client-Address`，覆盖客户端自带的值；其他路径一律删掉这个头。`X-Forwarded-For`、`X-Forwarded-Proto`、`X-Forwarded-Host`、`Forwarded`、`X-Real-IP` 在所有路径上都删掉。所以 Synapse 永远看不到客户端的地址，也就不会存进 `user_ips` 和访问日志；只有模块从这个头读到地址，只在内存里用。
- 不写访问日志，也不写别的带客户端地址或请求头的日志，只留证书管理的错误（`tls` 开头的日志）。上游答不了的请求（例如 Synapse 刚启动的那几秒）本来会各记一条 `http.log.error`，里面有客户端地址和全部请求头。
- `/.well-known/matrix/server` 由代理自己回答 `{"m.server": "<服务器名>:443"}`，不转给 Synapse，所以 Synapse 重启时也不会失败。原因见“已经核实的行为”里联邦的那一条。

`Caddyfile` 也是启动时才读的，改了以后同样再跑一次 `env.sh up`。代理还是旧的时候，冒烟测试会报 `/_usir/internal` 应当答 404。

模块那边，`common.yaml` 里 `UsirModule` 的配置写了 `client_address_header: X-Usir-Client-Address` 和 `trusted_proxies`（两个入口代理的固定地址 `10.231.0.10`、`10.231.0.20`），模块只信任来自这两个地址的连接带的这个头。直接连本机 `8008`、`8009` 端口的请求不经代理，按 Docker 给它们的来源地址（开发网络的网关）计。

证书来自 Caddy 自己的本地 CA，三个代理实例共用一个数据卷，所以只有一个 CA。代理不清理这个数据卷（`storage_clean_interval off`）：Caddy 每次启动都会删掉里面的空目录，全新的数据卷上可能正好删掉刚为证书建好的那一个，证书要晚一分钟才有，其间别的服务器连不上它。Synapse 启动时把它的根证书复制到自己的数据卷里，联邦时只信任它。本机的客户端用 `server/deploy/dev/.local/ca.crt`（`env.sh ca`）核对证书：连 `127.0.0.1:8443`，服务器名（SNI）写 `hs1.usir.test`；不带服务器名的连接拿到的也是 `hs1.usir.test` 的证书。`tools/dev/smoke.py` 里的 `ingress_get` 是一个例子。

## 不带 U社 模块的服务器

`hs3` 是一台普通的 Matrix 服务器，服务器名是 `hs3.usir.test`，用来测 hs1 和 hs2 怎么对待不是 U社 的服务器（[ADR 0004](../../../docs/adr/0004-server-blocking.md)，WP10）。`env.sh up` 不会启动它。WP10 的 `tests/e2e/wp10/interop.py` 自己启动它，结束时停掉；手动要用时 `tools/dev/env.sh up hs3`，用完 `docker compose -p usir-dev stop hs3 hs3-ingress`。`env.sh` 的 `down`、`reset`、`ps` 和 `logs` 都包括它。

- 镜像和 hs1 用的一样。`synapse/hs3.yaml` 是它的全部配置：Synapse 的默认值，不加载 `baseline.yaml` 和 `common.yaml`，没有模块，也不挂载模块的源码和密钥；之后只加载 `limits-loose.yaml`，和 `USIR_DEV_LIMITS` 无关。`tools/tests/test_dev_config.py` 检查这几条。数据在 SQLite 里，和签名密钥一起放在卷 `hs3-data`。
- 它没有开发登录。用标准的 `POST /_matrix/client/v3/register` 注册账号（`auth` 写 `{"type": "m.login.dummy"}`），注册对谁都开放，所以端口只发布在本机。
- 它的入口代理用 `ingress/Caddyfile.plain`：只终结 TLS 和转发，不问模块，证书也来自同一个本地 CA。
- hs3 没有启动的时候 hs1 或 hs2 找过它，会把“找不到”记 1 小时（见“已经核实的行为”里联邦的那一条），这段时间里启动它也连不上，要先 `docker compose -p usir-dev restart hs1 hs2`。`interop.py` 开头就这样重启一次。

## 邮箱和手机号登录

`common.yaml` 里 `UsirModule` 的 `auth:` 配了身份密钥、邮箱验证码和短信验证码。邮件经 `mail:1025` 发到 Mailpit，发件人是 `U社 开发环境 <codes@usir.test>`；短信经 `auth.sms` 的 webhook 发到替身 `http://fakes:8090/sms/v1/send`，不带令牌，不会发出真的短信。

- 身份密钥：每台服务器一把。`env.sh up` 生成 `.local/identity_key_hs1` 和 `.local/identity_key_hs2`（32 个随机字节的 base64，只有所有者能读），Synapse 容器启动时以 root 把它复制到数据卷里的 `/data/usir/identity_key`，只有 Synapse 的用户能读。模块只存邮箱、手机号和验证码的带密钥哈希，数据库里的指纹对不上时拒绝服务：有了账号之后换密钥，`/_usir` 一律回 503 `USIR_SERVICE_UNAVAILABLE`。所以密钥和数据要一起删，用 `env.sh reset`，不要单独删 `.local/`。
- 走一遍邮箱登录：`POST /_usir/client/v1/auth/challenge`（`{"v": 1, "method": "email"}`），把应答里的 `params` 原样交给替身的 `POST /_fake/pow` 解题；`POST /_usir/client/v1/auth/email/start` 带上地址和 `{"challenge_id", "solution"}`；从 Mailpit 取 6 位验证码，`POST /_usir/client/v1/auth/email/verify`；再用返回的 `login_token` 和 `device_id` 做 `m.login.token` 登录。冒烟测试的 `check_email_login` 是一个例子。地址用 `@usir.test` 结尾的就行，邮件都停在 Mailpit 里。
- 走一遍手机号登录：和邮箱一样，只是 `challenge` 的 `method` 写 `phone`，`POST /_usir/client/v1/auth/phone/start` 的 `address` 是 E.164 形式的手机号码（例如 `+86138` 加 8 位数字；固定电话等收不了短信的号码答 400），验证码从替身的 `GET http://127.0.0.1:8090/_fake/sms?to=<号码>` 取（`+` 写成 `%2B`），再 `POST /_usir/client/v1/auth/phone/verify`。冒烟测试的 `check_phone_login` 是一个例子。
- Google 和 Apple 登录（WP1 的 #217 之后）：`auth.google`、`auth.apple` 指向替身（`issuer` 是 `http://fakes:8090/oidc/<提供方>`，`jwks_uri` 是它的 `/jwks`；`http` 的地址只在服务器名是 `usir.test` 下面时才收），客户端 ID 是编的，系统登录组件和网页流程各一个：Google 是 `dev-android.apps.googleusercontent.com` 和 `dev-web.apps.googleusercontent.com`，Apple 是 `org.usir.dev` 和 `org.usir.dev.web`。App 登录用的在 `contracts/constants.yaml` 里（`google_web_client_id`、`apple_services_id`），现在就是网页流程的那两个；换成正式的以后，两台服务器启动时自己加上，测试用的照旧认。账号只按令牌的 `sub` 认，存的是它用身份密钥做的哈希，所以要和身份密钥一起配。走一遍：`POST /_usir/client/v1/auth/oidc/nonce`（`{"v": 1, "provider": "google"}`）取 `server_nonce`，按 `contracts/formats/oidc-nonce.md` 用它和服务器名算出 `nonce`；向替身 `POST /_fake/oidc/google/id_token`，请求体 `{"sub", "aud", "nonce"}`，`aud` 写上面的一个客户端 ID；再 `POST /_usir/client/v1/auth/oidc/google`（`{"v": 1, "id_token", "server_nonce"}`，新账号另带 `challenge`，方法写 `google`），用返回的 `login_token` 做 `m.login.token` 登录。Apple 一样，路径里换成 `apple`。
- 限额：模块按客户端地址计数，直连 `8008`、`8009` 端口的请求都算在开发网络的网关地址下。同一个邮箱每分钟一封验证码，10 封之后每天 10 封。每个地址每小时注册的新账号数（可调数值 `auth.registrations_per_hour`）和能要的验证码条数（`auth.code_sends_per_address_per_hour`）在 `common.yaml` 里从默认的 5 和 10 都放宽到 1000，两种限速模式一样；宽松模式下模块另外不计发消息的次数（`common.messages_per_minute` 是 0，见上文）；其他可调数值都用模块的默认值。这些计数只在内存里，`docker compose -p usir-dev restart hs1` 就清零。要大量建账号的测试用开发登录。
- 短信的限额另算：每个地址每小时的条数同样放宽到 1000（和邮件分开计）；同一个号码每分钟 1 条、每小时 5 条、每天 10 条；发往同一个国家每小时 60 条；全天一共 200 条。前几项也只在内存里，重启就清零。全天的条数存在数据库里，重启不清零，用完了等到 0 点（UTC），或者用 `tools/dev/env.sh admin hs1 config set auth.sms_daily_budget=1000` 调高；`env.sh reset` 连同数据一起清掉。

## 后台的登录

后台没有密码。部署方在服务器上用命令行签发一次性的登录链接，后台拿它换一个 8 小时的会话 Cookie。`common.yaml` 的 `auth.admin_link_key_path` 指向签链接用的密钥，和身份密钥一样每台服务器一把：`env.sh up` 生成 `.local/admin_link_key_hs1`、`.local/admin_link_key_hs2`，Synapse 容器启动时复制到 `/data/usir/admin_link_key`，只有 Synapse 的用户能读。

举报里核对过的内容用证据密钥封存：`common.yaml` 的 `governance.evidence_key_path`，也是每台服务器一把。`env.sh up` 生成 `.local/evidence_key_hs1`、`.local/evidence_key_hs2`，Synapse 容器启动时复制到 `/data/usir/evidence_key`，只有 Synapse 的用户能读。换了密钥，旧举报的内容就解不开，所以它和身份密钥一样只由 `env.sh reset` 连同数据一起删掉。

后台调用目录服务的管理接口（`/admin/v1`）时出示官方服务器签的断言：后台凭会话 `POST /_usir/admin/v1/directory_assertion` 取一份，有效期 5 分钟。签断言的密钥是 `common.yaml` 的 `governance.directory_assertion_key_path`，也是每台服务器一把：`env.sh up` 生成 `.local/directory_assertion_key_hs1`、`.local/directory_assertion_key_hs2`，Synapse 容器启动时复制到 `/data/usir/directory_assertion_key`，只有 Synapse 的用户能读。目录服务只信 hs2 的（见“目录服务”一节），开发环境里由 hs2 扮演官方服务器，和 WP10 的举报转交一样；hs1 签的断言被目录拒绝，正好用来测这一点。后台的网页在浏览器里直接调目录的管理接口，浏览器到不了模块用的 `http://directory:8090`，所以 `governance.directory_console_url` 写成主机上映射出的 `http://127.0.0.1:8092`：后台页面的 `connect-src` 放行这个来源，取断言的答复里的 `directory_url` 也是它。冒烟测试核对两台服务器 `/admin/` 的 `connect-src` 正好是 `'self' http://127.0.0.1:8092`。

`tools/dev/env.sh admin [hs1|hs2] <命令>` 在那台服务器的容器里以 Synapse 的用户运行后台的命令行（`usir_synapse.auth.admin_cli`），带上 Synapse 的配置文件，不写服务器时是 hs1：

```sh
tools/dev/env.sh admin hs1 link --name 我        # 打印 http://127.0.0.1:8008/admin/#link=…，15 分钟内有效，只能用一次
tools/dev/env.sh admin hs1 invite create --max-uses 5 --days 7
tools/dev/env.sh admin hs1 config get auth.registrations_per_hour
tools/dev/env.sh admin hs2 config set auth.invite_code_required=true
tools/dev/env.sh admin hs1 call GET /session     # 任何管理接口，经容器里的 http://127.0.0.1:8008
```

除 `link` 外，每条命令都先给自己签一条链接、换成会话（身份是 `cli`），做完就退出登录。拿到链接后要自己调接口时：`POST /_usir/admin/v1/session`，请求体 `{"v": 1, "link_token": "<#link= 后面的部分>"}`，应答的 `Set-Cookie` 是 `usir_admin_session`，之后的请求带上它。写操作要 `Content-Type: application/json`，带了 `Origin` 就必须是服务器的 `public_baseurl`（开发环境是 `http://127.0.0.1:8008`）或模块配置的 `admin_origins`。冒烟测试的 `check_admin_session` 是一个例子。链接里的 `/admin/` 是后台的网页，见下一节。

## 后台的网页

`admin-ui` 从 `web/admin/Dockerfile` 构建（WP10 的；构建上下文是 `web/`，因为网页要用 `web/shared/` 里生成的常量），构建结果在镜像的 `/dist`。这个一次性的容器先清空卷 `admin-ui`，再把构建结果拷进去，然后退出。hs1 和 hs2 等它成功结束才启动，把卷只读挂在 `/usir/admin-ui`，`common.yaml` 的 `governance.admin_ui_dir` 指向那里。模块启动时把文件读进内存，在 `/admin/` 提供：经入口代理是 `https://hs1.usir.test:8443/admin/`，直连是登录链接里的 `http://127.0.0.1:8008/admin/`，hs2 同样。

- 改了 `web/admin` 的源码再 `env.sh up`：镜像重新构建，`admin-ui` 换上新的构建结果，hs1 和 hs2 随后重启，读到新的文件（`depends_on` 的 `restart: true`）。源码没变时直接用缓存，Synapse 不重启。
- 构建要从 npm 下载依赖。在会重新终结 TLS 的代理后面同样设 `USIR_DEV_BUILD_CA`（见“目录服务”），证书包作为构建密钥交给 npm，不进镜像。
- 冒烟测试经两台服务器的入口代理取 `/admin/`，核对内容安全策略等安全头、`index.html` 不缓存、`assets/` 下带哈希的文件长期缓存，以及 `/admin` 用 308 转到 `/admin/`。登录流程在浏览器里的检查是 WP10 的（`tests/e2e/wp10/browser/`），每晚的端到端测试跑它。

## coturn

`coturn/turnserver.conf`，用 TURN REST 的共享密钥：用户名是 `<过期的 Unix 时间>:<名字>`，口令是 `base64(HMAC-SHA1(密钥, 用户名))`。密钥由 `env.sh up` 随机生成，存在 `.local/turn_secret`，不进仓库，两台服务器的 coturn 和 U社 模块共用这一个。`tools/dev/stun.py` 是一个最小的 TURN 客户端，能分配中继、放行对端、经中继收发数据和释放中继。

- 只中继 UDP，中继端口 49160 到 49199，不发布到本机。
- 对端只允许开发网络 `10.231.0.0/24`，其他私有、回环和特殊用途的地址段一律拒绝，生产的中继也必须这样，否则客户端能借中继访问运营者的内网。
- 不写日志，因为 coturn 的会话日志带客户端地址。排查问题时可以临时去掉配置开头的 `no-stdout-log`，再 `docker compose -f server/deploy/dev/compose.yaml up -d --force-recreate hs1-turn`，日志就出现在 `tools/dev/env.sh logs hs1-turn` 里。`simple-log` 不能去掉，否则 coturn 打不开 `/dev/null_<日期>.log`，改写到容器里的 `/var/tmp/turn_<进程号>_<日期>.log`。这三行放在最前面，因为 coturn 一读到不认识的行就记一条警告，那时还没读到这三行的话，它就先打开那个默认的文件。

U社 模块的中继子包按 `common.yaml` 的 `relay` 一节签发临时凭据：`turn_shared_secret_path` 是容器启动时从 `.local/turn_secret` 复制来的 `/data/usir/turn_secret`（只有 Synapse 的用户能读），`uris` 是本机连这台服务器自己的 coturn 的地址，UDP 和 TCP 各一个（hs1 是 `turn:127.0.0.1:3478?transport=udp` 和 `?transport=tcp`，hs2 是 3479）。客户端带访问令牌 `GET /_usir/client/v1/relay/credentials` 取凭据，`server_info` 的 `relay.available` 是 true。有效期和单个文件的上限用模块的默认值（`relay.credential_ttl_minutes` 60 分钟，`relay.max_file_mib` 200）。

分配到的中继地址在开发网络里（`10.231.0.11`、`10.231.0.21` 的 49160 到 49199 端口）。本机的两个客户端都经中继时，数据能从一端的中继到另一端的中继，同一台或两台 coturn 都行，冒烟测试就这样收发一遍；中继到不了本机或开发网络以外的地址。开发网络里的容器连 coturn 用 `10.231.0.11:3478` 和 `10.231.0.21:3478`，模块给出的地址只适用于本机。中继端口一共 40 个，每个客户端每个地址占一个，测试里同时在线的客户端多时留意。

## 目录服务

`directory` 从 `server/directory/Dockerfile` 构建，构建上下文是仓库根目录（它要编进 `core/usir-types` 生成的错误码和常量）。`env.sh up` 每次都先构建一遍，源码没变时直接用缓存，几秒钟；第一次大约两分钟。配置是 `env.sh up` 写出的 `.local/directory.toml`，只读挂到 `/etc/usir-directory/config.toml`：内容是 `server/directory/config/dev-compose.toml`（归 WP10，单独也能用），后面加上开发环境的 `[admin]` 一节。

- 数据在 `directory-db`，库和用户都叫 `directory`。表由目录服务启动时自己建。
- 拉取上架资料时直接连 `hs1:8008`、`hs2:8008`（`static_hosts`，并且允许内网地址，这两项只能在开发和测试里打开），不经入口代理，因为镜像只信任公共的 CA。
- 以无特权用户运行，文件系统只读；镜像里没有 shell，健康检查是 `usir-directory --health`。
- 管理接口只认 hs2 签的断言：`issuer` 是 `hs2.usir.test`，`audience` 是 `directory`（模块配置里目录网址的主机名），跨域只对 hs2 的后台页面所在的 `http://127.0.0.1:8009` 开放。`[admin.keys]` 的一行由 hs2 的断言密钥算出：`env.sh up` 在 Synapse 的镜像里运行模块自带的 `python -m usir_synapse.governance.assertions <密钥文件>`，容器不联网，只挂模块的源码和这把密钥。`dev-compose.toml` 自己不能再有 `[admin]` 一节，否则 `env.sh up` 报错。
- 目录服务只在启动时读配置。`.local/directory.toml` 的内容变了（比如改了 `dev-compose.toml`），`env.sh up` 就重启正在运行的目录服务；没变时不动它。

构建要从 crates.io 下载依赖（缓存里没有的时候，比如新的机器或开发容器）。在会重新终结 TLS 的代理后面（公司网络，或者云端开发容器的代理），cargo 不认代理的证书，构建失败，报 `SSL peer certificate ... self-signed certificate in certificate chain`，`env.sh up` 会提示下面的做法：把代理的 CA 证书包交给它，`USIR_DEV_BUILD_CA=<证书包> tools/dev/env.sh up`。这时 `env.sh` 加载 `compose.build-ca.yaml`：构建走本机网络，连得上监听在 `127.0.0.1` 上的代理，带上当前 shell 的 `HTTPS_PROXY` 和 `NO_PROXY`；证书包作为构建密钥 `build_ca` 交给 cargo（`server/directory/Dockerfile`）和 npm（`web/admin/Dockerfile`），不进镜像。建成以后，源码不变时直接用缓存，不设这个变量也行。

两台服务器的 `UsirModule` 配置了 `directory.url: http://directory:8090`：`server_info.directory` 是 true，`/_usir/public/v1/version` 带 `listing`，App 的 `GET /_usir/client/v1/directory/categories` 和 `POST /_usir/client/v1/directory/search` 由模块转发给目录。冒烟测试检查这些；完整的上架、收录和搜索由 WP10 的端到端测试覆盖。

## 替身

| 替身 | 用法 |
| --- | --- |
| 邮件 | SMTP 发到 `mail:1025`（本机 `127.0.0.1:1025`），不加密、不鉴权。收件箱用 Mailpit 自带的 REST 接口 `http://127.0.0.1:8025/api/v1/`：`search?query=to:"地址"`、`message/{ID}`（正文在 `Text`）、`DELETE messages`（请求体 `{"IDs": [...]}`）。开了 Chaos，测试可以用 `PUT /api/v1/chaos` 让 SMTP 出错 |
| 短信 | 两台服务器的模块把验证码短信发到这里（`common.yaml` 的 `auth.sms`）。`POST /sms/v1/send`，请求体 `{"to": "+8613800138000", "text": "…"}`，成功返回 `{"id": "…"}`，号码不是 E.164 格式时返回 400。`GET /_fake/sms?to=…` 列出收到的，`DELETE /_fake/sms` 清空，`PUT /_fake/sms/fail` 请求体 `{"status": 503, "count": 2}` 让接下来 2 次发送失败 |
| 第三方登录 | `/oidc/google` 和 `/oidc/apple` 各有 `/.well-known/openid-configuration`、`/jwks` 和网页流程的 `/authorize`（立即跳回 `redirect_uri#id_token=…&state=…`，`login_hint` 是账号；Apple 的网页流程用的 `response_type=code id_token` 也收，井号后面多一个 `code`，身份令牌里带它的 `c_hash`，这个 `code` 换不了令牌；只支持 `response_mode=fragment`）。`POST /_fake/oidc/google/id_token`（或 `apple`），请求体 `{"sub", "aud", "nonce"}`，可选 `"email"` 和 `"expires_in_s"`（负数得到过期的令牌），返回 `{"id_token"}`，RS256 签名。签发方是 `http://fakes:8090/oidc/<提供方>`，服务器的配置要指向它。密钥每次启动重新生成 |
| 人机验证 | 不是替身，是帮手：`POST /_fake/pow`，请求体是 `POST /_usir/client/v1/auth/challenge` 应答里的 `params`，返回 `{"solution": "…", "tries": n}`，从 0 开始数的第一个可用的 8 字节计数。按接口约定（`contracts/http/client-auth.yaml` 的 `Challenge`）独立实现，不用模块的代码，所以冒烟测试同时核对了两边。难度最多 16，内存和轮数覆盖模块可调数值的全部范围。App 自己解题 |
| 推送 | 和 Sygnal 一样收 `POST /_matrix/push/v1/notify`，应答 `{"rejected": []}`。App 登记推送时网关地址写 `http://fakes:8090/_matrix/push/v1/notify`。`GET /_fake/push?pushkey=…` 列出收到的通知，`DELETE /_fake/push` 清空，`PUT /_fake/push/reject` 请求体 `{"pushkeys": [...]}` 让网关拒收这些推送标识 |

替身只在内存里保存数据，重启就清空。它的日志每个请求一行，只有方法、不带查询参数的路径和状态码。测试也可以在进程里直接用 `fakes.FakeServices`（需要 `cryptography`，解题还要 PyNaCl，服务器模块的依赖里都有）。

## 已经核实的行为

- 推送不带未读数：App 登记推送时带 `"format": "event_id_only"` 和 `"org.matrix.msc4076.disable_badge_count": true`，网关收到的只有事件编号、房间编号和优先级，冒烟测试检查这一条。但是只要读回执让有未读消息的房间数变了，Synapse 1.167.1 就会另发一条只带未读数的推送（`{"counts": {"unread": 0}, ...}`），不管登记时有没有要求不带未读数；公开的 `m.read` 和私有的 `m.read.private` 都会触发。所以 App 不能发送任何读回执，否则网关会看到未读数。
- 联邦经过入口代理：Synapse 用 `/.well-known/matrix/server` 得到 `<服务器名>:443`，再经对方的入口代理连过去，证书按 Caddy 的 CA 核对。这个应答由入口代理自己给出。原先它转给 Synapse，对方的 Synapse 正在启动或重启时代理答 502；刚启动的 Synapse 取不到时把失败记 1 小时（Synapse 的 `WELL_KNOWN_INVALID_CACHE_PERIOD`；最近取到过的只记 2 分钟），这期间改连 8448 端口，而入口代理不监听 8448，于是它连不上对方，直到失败过期或自己再重启。现在模块把 1 小时也改成了 2 分钟（`usir_synapse/common/reconnect.py`）。复现：hs2 停着的时候重启 hs1，让 hs1 查一次 hs2 上的用户资料，再启动 hs2，hs1 之后的联邦请求都是 “Failed to connect to hs2.usir.test:8448”。各套件同时重启两台服务器时也会碰上。
- 联邦的退避（WP2 查明）：一次请求连不上、超时或者得到 5xx，Synapse 就暂停向那台服务器发请求，默认 10 分钟起，之后每失败一次约翻一倍，最长一周，记在数据库里，重启也不清；暂停期间连加入房间都不试（“Failed to make_join via any server”）。一台服务器重启的那几秒里，另一台的请求会得到入口代理的 502，所以 `common.yaml` 把暂停改成 2 秒起、最多 30 秒（`federation.destination_min_retry_interval`、`destination_max_retry_interval`）。重启之后马上要联邦的测试，可以让两台服务器互查一次对方用户的资料：资料查询不管暂停，成功后两边的暂停都清掉（WP2 的 `tests/e2e/wp2/harness.py` 这样做）。正式的服务器是 1 分钟起、最长 2 小时（`server/deploy/synapse/production.yaml`）；我们自己的服务器停过以后一回来就和别的服务器打招呼，对方马上接着发（`usir_synapse/common/reconnect.py`）。
- 全新的数据库，Synapse 启动以后还要补做 61 个一次性的更新，默认每做一个先停一秒，要一分多钟，测试这时已经在跑。轮到为 sliding sync 过一遍所有房间的那一个时，删房间会撞上外键，答 500（`usir-matrix` 的 `deleted_rooms_are_gone` 因此偶尔失败）。`common.yaml` 去掉了这个停顿（`background_updates.sleep_enabled`），61 个不到一秒就做完，`up` 返回之前早就好了。正式的服务器不改：刚装好的头一分钟没有房间要删。
- 经入口代理来的请求，Synapse 看到的地址都是入口代理自己的地址。
- 日志里的 “Re-starting finished log context” 警告（WP2 查明）：只要有模块注册了 `on_new_event`，Synapse 1.167.1 就会对每条新事件在 `synapse.logging.context` 打出几条这样的警告，因为它在请求结束后仍在请求的日志上下文里发通知、等数据库。社群子包默认开启，所以开发环境的日志里会有这些警告，不影响功能，用一个什么都不做的 `on_new_event` 模块也能复现。

## 数据和密钥

仓库里没有任何密钥。三个 PostgreSQL 都在内部网络上免密码连接；Synapse 的签名密钥、Caddy 的 CA 存在数据卷里；TURN 密钥、两台服务器的模块密钥（身份、后台链接、证据和目录断言四把），以及取出来的 CA 证书和目录服务的配置在 `.local/`，git 忽略这个目录。Synapse 容器启动时把用得到的密钥复制到数据卷的 `/data/usir/`，只有 Synapse 的用户能读。`env.sh reset` 把它们全部删掉，下次启动重新生成。能读后台链接密钥的人就能以后台的身份操作，所以它和身份密钥一样只有所有者能读。

镜像都按摘要固定在 `compose.yaml` 里。要升级某个镜像，查到新标签的摘要后把标签和摘要一起改掉。

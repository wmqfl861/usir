# WP1 服务器底座与登录

- 阶段：第一阶段（到 G1）
- 更新时间：2026-12-17

## 做到哪一步

第一阶段的第二十一批：自建服务器的资源占用（验证 14）的初步数值和配置基线第 2 版。之前的几批：登录的骨架 #10，邮箱验证码 #27，服务账号的限速豁免 #49，后台的登录、邀请码和可调数值 #50，通话中继的临时凭据 #54，二次验证和注销账号 #64，“登录架构”的端到端检查、验证报告和威胁模型 #75，需求追踪表里 WP1 牵头的 32 行的证据 #78，配置基线第一版 #84，给 WP10 的公共部分 #85，自建服务器的一键安装脚本第一版 #92，被暂停的账号自己注销时保留身份散列 #100，给 WP10 的文件管理接口 #103，约定里后台会话限速的如实说法 #108，给 WP10 的判断接口 `ctx.policy` #113，一键安装带上网页后台 #115，`ctx.policy` 的测试不再假定没有别人装过判断 #117，短信验证码（验证 13 的适配器、防刷和到达率的统计脚本）#123，给 WP10 的举报按编号读事件 #130，从中国大陆连接的测量脚本和报告模板（验证 03）#132，短信到达率统计的严格模式 #135，一键安装生成举报内容的密钥 #144，都已合并。WP2 改到 `common` 的 #110（`ctx.rooms` 另问别的服务器社群副本的类别，`remote=True`）已审核合并。登录架构的端到端检查（WP0 的 #80）和连续批准 10 人的实测（WP0 的 #86）已经接进每晚的流水线。

- 公共部分：C7 签名的做法（`common/signing.py`，对照 `contracts/testvectors/signing/` 全部通过）；按入口代理的头取客户端地址（`client_address_header`、`trusted_proxies`）；`server_info` 接口和各子包填自己那部分的入口；模块之间找对象的 `registry`。
- `auth`：Argon2id 的人机验证；登录放行和 Synapse 登录检查，只有模块放行的令牌登录能得到设备；单设备接管（进展续期、完成、超时下线、后来的登录替换）；密钥身份的注册和登录；邀请码的校验和扣次数；按地址的注册限速。
- 开发登录改走放行，返回值多了 `device_id`，原有工具不带设备 ID 照样能登录。
- 邮箱验证码：模块自己的 SMTP 客户端（地址不进日志），中英文同在一封邮件里；邮箱只存带密钥的哈希，验证码也只存哈希；身份密钥换了就拒绝服务；开始请求对有没有账号的地址回答一样，注册规则在核对验证码时才用；按客户端地址和按邮箱的发送限额。
- 短信验证码（验证 13）：号码只收 E.164 形式，`phonenumbers` 核对是手机号码，固定电话、增值号码、免费电话、网络电话和号码规划里没有的答 400，不发短信；号码和邮箱一样只存带密钥的哈希，日志里没有号码、验证码和服务商的令牌。服务商接口现在只有 `webhook`（JSON 的 `to` 和 `text`，可带令牌），开发环境的替身收的就是它；每条短信还带着模板名和验证码，给只发报备模板的大陆服务商用。发往大陆和港澳台的只有中文一行，其他地方再加一行英文。限额按先后：同一地址每小时 10 条（可调数值 `auth.code_sends_per_address_per_hour`，和邮件分开计）；同一号码每分钟 1 条、每小时 5 条、每天 10 条；同一国家每小时 60 条（`auth.sms_country_per_hour`，到了上限每小时记一条警告）；全天预算 200 条（`auth.sms_daily_budget`，按 UTC 计，存在数据库里重启不清零，用完停发并记一条错误日志，0 表示全部停发）。国家上限和预算只在要真的发出时才扣。二次验证也可以用手机号。接口约定写明了这些规则，版本不变。
- 到达率的统计脚本 `tests/e2e/wp1/sms_delivery.py`：`send` 像 App 一样对号码表里的每个号码请求验证码，一轮一轮地发；`report` 把到达时间对到请求上，按号码、运营商和全部给出 60 秒内到达的比例（带 Wilson 区间）、延迟的中位数和第 90 百分位，对照 90% 的门槛判断，可能是上一轮迟到的短信单独标出。号码只在本地的号码表里，输出只有标签。在开发容器里对着真实的 Synapse 和开发环境的短信替身跑通。门槛只按服务器发出了的验证码算，被拒的请求单独列出；对着替身的自测加 `--strict`，有请求被拒、有一条没在 60 秒内到达或者有到达对不上请求都退出 1（WP0 接进每晚的流水线时发现，限额用完后被拒的请求不影响判定）。WP0 的 #131 已经给开发环境的两台服务器配上发到替身的 `auth.sms`，冒烟测试走一遍手机号登录，每晚的流水线用随机生成的号码跑统计脚本。报告 [13](../verification/13-sms-mainland.md) 写了做法、样本量（第一批三家运营商共 45 条）和服务商的报备要求：大陆的短信要报备签名和模板，签名要用公司名或注册商标，开户要营业执照，所以账号什么时候到位取决于运营主体。威胁模型加了短信费用欺诈（T25）、从应答看出号码有没有账号（T26）、号码进日志（T27）和用完预算（R10）。
- 从中国大陆连接的测量（验证 03）：脚本 `tests/e2e/wp1/mainland_probe.py` 只用标准库（注册一步要 PyNaCl），每一轮依次测域名解析、443 端口的 TCP 和 TLS（IPv4、IPv6 分开）、客户端接口和服务器信息、中继的 STUN（UDP、TCP）、像 App 一样注册密钥身份、取中继凭据并在每个地址上申请中继、发一条消息直到另一条连接收到、空闲 25 秒的长连接，每一步单独记成败、用时和失败的种类（超时、重置、证书不对等）；`report` 按网络和步骤汇总成表。输出里没有 IP 地址和令牌，网络的标签由测试者写。报告 [03](../verification/03-mainland-connectivity.md) 写了测哪些网络（第一批三家运营商的宽带和手机网络各 10 轮，完整的再加城市和晚高峰）和测试者的步骤；开发环境里每一步都跑通。数据等公网测试环境和大陆的测试者。
- 接口约定：`LoginResult` 加 `device_id`，写定人机验证的算法和例子，`server_info.registration` 加 `login_methods`，补全密钥登录和接管的规则，新错误码 `USIR_AUTH_LOGIN_NOT_ALLOWED`。
- 后台：命令行 `usir-admin link --name <谁>` 离线签发一次性的登录链接（15 分钟、只能用一次、只对本服务器有效，令牌在 `#` 后面不进日志），后台网页拿它换 8 小时的会话 Cookie（HttpOnly、Secure、SameSite=Strict、只在 `/_usir/admin/` 下发送，库里只存散列）；邀请码的发放、列表、撤销；可调数值的读取和修改（立即生效，要么全改要么不改）。同一个命令行还能发邀请码、改可调数值、调用任何后台接口，网页后台没做好时用它代替。只有换会话失败才限速，正确的链接从不受限；标准入口只在 `/_usir/client/v1/auth/` 和 `/_usir/public/` 下带客户端地址，所以失败的尝试共用一个限额，约定原来写的“按客户端地址”已改成如实的说法（WP10 转来 WP0 的提醒）。
- 中继凭据：按 TURN REST 的约定签发，coturn 自己核对；用户名里是每个账号每天换一次的随机标签，不是账号 ID，对应关系只在模块里；没有配置中继时 `server_info.relay.available` 为假、凭据接口答 404；有效期和经中继的单个文件上限是可调数值。
- 二次验证：邮箱验证码和密钥签名两种方式，换来的凭证 10 分钟内有效、只能用一次、只对一个账号和一种用途有效。Matrix 的二次验证用自定义类型 `org.usir.reauth`，凭证只对那一次会话有效；移除设备、重置加密身份时 Synapse 的 401 里只有这一种流程。邮箱方式的验证码发给任何给出的地址、回答都一样，邮件写明用途，人机验证和发送限额与登录验证码合计，官网注销时可以只凭邮箱找账号。二次验证的验证码和签名都不能用来登录，登录的验证码和挑战也不能用来二次验证。
- 注销（原计划在第三阶段，因为二次验证让 Synapse 自带的 `/account/deactivate` 也能走通，而它会跳过注销前的检查，所以一起做了）：凭二次验证的凭证调用，不需要设备；名下有社群时被 WP2 的钩子拒绝，凭证不作废；Synapse 停用时抹去资料（`erase`：资料清空，没在房间里的人看到它的消息是删去内容的），需求没有写明这一点，按应用商店“删除账号和相关数据”的要求这样定；之后删掉模块存的身份哈希（邮箱可以重新注册新账号）、密钥（密钥身份永远不能再注册）、接管、放行和二次验证。中途出错留下的标记由清理任务补做。Synapse 自带的注销接口用 `check_can_deactivate_user` 挡住，只放行管理接口。运营者停用的账号保留身份哈希。本人注销时 Synapse 显示账号被暂停的，也保留身份哈希：封停先暂停账号，申诉期过后再停用，原来被暂停的账号自己注销后邮箱马上能注册一个不受暂停的新账号。暂停标记在 Synapse 停用之后读（停用不清除它），所以注销过程中才暂停的也算，清理任务补做时同样判断；暂停解除之后再注销，邮箱照常释放（威胁模型 T24）。
- 端到端检查 `tests/e2e/wp1/login_architecture.py`：对着开发环境的 hs1（PostgreSQL、Mailpit）走完密钥身份注册和登录、登录检查、Synapse 的其他登录途径、二次验证、邮箱注册和接管、两种注销，加上 `--database` 时再查数据库导出和日志里有没有地址和验证码，约 2 分钟。`usir-cli` 能登录之前它直接发 HTTP。
- 验证报告 [01 登录架构](../verification/01-login-architecture.md)：G1 之前要拿到的部分结论为通过，主方案可行，不改用备选方案。顺带发现 `GET /login` 不列 `m.login.token`（应用不要按这个列表判断），列出了 `org.usir.reauth`（无害）。
- 威胁模型 [wp1-login](../threat-models/wp1-login.md)：资产、信任边界、八类攻击者、24 条威胁各自的应对和测试、9 条接受的剩余风险和后续工作。
- 配置基线第一版（`server/deploy/dev/synapse/baseline.yaml`）：WP2 在开发环境的基线模式下发现，Synapse 的 `rc_message` 把邀请、加入和状态事件也算作消息，按默认的每秒 0.2 条、突发 10 条，审核人连续批准 10 人进入 30 个频道的社群（310 个邀请）从第 11 个邀请起就被拒，新成员自己加入 31 个房间也一样。基线把 `rc_message` 放宽到每秒 2 条、突发 400 条，只留给成员事件和状态事件；需求里“发消息的频率上限”改由模块计数（`common/messages.py`）：在 `check_event_allowed` 里按账号计数本服务器账号发出的、不是状态事件的每一个事件，消息、加密事件、贴纸、表情回应、删除和叫对方上线都算，换个事件类型绕不过去；服务账号不计。超了答 429 `M_LIMIT_EXCEEDED` 带 `retry_after_ms`，和 Synapse 自己的限速一样，SDK 会等到时间再发，事件没有建立，同一个事务号可以重发。数值是可调数值 `common.messages_per_minute`（默认 12，0 表示模块不计数）和 `common.message_burst`（默认 10），也就是原来的默认值。这改了技术方案“限速基线”表里的一行：`rc_message` 原来是“保持默认，需求里‘发消息的频率上限’由它承担”。基线另外写明 `allow_guest_access`、`login_via_existing_session` 关闭（原本就是默认，登录架构依赖它们），`enable_3pid_changes` 关闭（模块不把邮箱和手机号交给 Synapse），并注明永远不设 `registration_shared_secret`。
- 自建服务器的资源占用（验证 14，报告 [14](../verification/14-selfhost-resources.md)）：脚本 `tests/e2e/wp1/resources.py` 把被测的服务器限制在 1 核 2 GB（Synapse 和 PostgreSQL 共用一个核，其他容器在别的核上），用 WP2 的 `scale.py` 建 5000 人的社群（hs1 上 4949 人、hs2 上 50 人），每 15 秒记内存和 CPU、定时记数据库，最后重启被测的服务器再记；被测的 Synapse 超过内存限制的 75% 时退出 1。初步结论为通过：加入社群的服务器 Synapse 最高 476 MiB、PostgreSQL 353 MiB，建社群的服务器 518 MiB 和 397 MiB；5 个 5000 人的房间，数据库 380 MB 和 488 MB。最低配置建议 1 核、2 GB 内存、20 GB 磁盘（正式公布在第四阶段）；每个社群暂按 5000 人、30 个频道，由 Ak 在 G1 定。配置基线第 2 版改了三项：`update_user_directory_from_worker` 指向一个不存在的进程，没有进程更新用户目录（第一次测量时它占了 hs2 数据库的 42%、hs1 的 715 MB）；`event_cache_size: 100K`（WP2 的发现 8：默认 1 万条装不下几个 5000 人的房间，读一次全部状态从 0.15 秒变成 0.6 秒；10 万条装满约多用 0.5 GB）；`rc_federation: {reject_limit: 1000}`（WP2 的发现 10，在这里复现：2000 人同时换设备时另一台服务器的补取被拒，它把这台当作不可达 10 分钟，后面的加入失败；只加长排队就全部成功）。复测脚本 `tests/e2e/wp1/federation_burst.py`；集成测试 `test_baseline.py::test_no_process_updates_the_user_directory` 和 `test_synapse_reads_the_settings_for_large_communities` 核对 Synapse 读到的设置，去掉设置时失败。报告里还有三个规模上的发现：房间状态的存储随人数的平方增长（每个 5000 人的房间 36 到 50 MB），5000 人频道里每条消息在建社群的服务器上记 4950 行推送记录（约 4 MB，存一天），建社群的服务器单核时加入期间一直满载（每进一人每个频道约 0.15 秒）。
- 测量：真实 Synapse 上加载基线的集成测试 `tests/integration/test_baseline.py`（SQLite，单台）310 个邀请和 310 次加入没有一次 429，各约 12 秒；开发环境的 `tests/e2e/wp1/batch_approvals.py`（PostgreSQL，`USIR_DEV_LIMITS=baseline`，10 个新成员一半在 hs2）在最新主干上跑了两遍，620 个请求全部 200：本机的邀请和加入中位数约 80 毫秒，发往 hs2 的邀请中位数 145 毫秒、95% 在 1.15 秒以内，hs2 成员的加入中位数 90 毫秒、95% 在 0.8 秒以内；10 人连批的邀请共约 73 秒，加入共约 41 秒，即批准一个人 2 到 6 秒。
- 给 WP10（第二阶段的治理要用）：管理接口的客户端加了 `list_rooms`（分页列出本服务器知道的房间，带建房者和本服务器的成员数；只收到邀请的房间建房者是空串）和 `room_members`；用量检查加了 `ctx.usage.scale(账号, 正常的上限)`，按账号的等级给出整数上限（用整数算，避免小数乘法再向上取整多出 1），发消息的两个数值都经它换算，检查器给出不合理的数时用正常的上限、只记错误不记账号；被暂停的账号由检查器答 403 `M_USER_SUSPENDED`。测试替身的账号带注册时间（秒，和 Synapse 一样）和暂停状态，假的管理接口处理暂停。
- 给 WP10（文件的隔离和删除）：管理接口的客户端加了 `media_info`（上传者，别处的文件为 `None`；类型、大小、上传时间、是否隔离；没有这个文件时为 `None`，只认 Synapse 的 404 `M_NOT_FOUND`，未知路由的 404 仍是错误）和 `unquarantine_media`；钩子加了通知 `media_deleted`（治理部分删掉本服务器的文件后发出，WP2 的文件部分据此释放认领、退回额度）。测试替身的管理接口按 Synapse 的行为处理 `add_media` 放进去的文件：查询、删除（只能删本服务器的，不存在时 404）、隔离和解除隔离。真实 Synapse 上的集成测试上传一个文件，经管理接口查询、隔离、解除隔离和删除。
- 给 WP10（举报，核对证据要读本服务器保存的事件，ADR 0003 的“影响”一节）：管理接口的客户端加了 `event(房间, 事件)`，经 Synapse 的房间上下文接口，`limit=0`，过滤器只留发送者的成员事件、再按一个不存在的类型滤掉，所以不带前后的事件、几乎不读房间状态。得到的是成员看到的客户端格式，撤回的消息裁掉了内容、`unsigned` 里带 `redacted_because`。本服务器没有这个事件时 Synapse 答 404 `M_NOT_FOUND`，事件不在给出的房间里时答 404 `M_UNKNOWN`（它查不到行），两种都返回 `None`；未知路由的 404 和别的错误照常抛出。另一个账号的带外成员事件（别的服务器发来的邀请）在本服务器没有状态，Synapse 答 500，也照常抛出。测试替身的 `FakeModuleApi.events` 按同样的规则答。真实 Synapse 上的集成测试读到一条消息和一条撤回的消息，换个房间和不存在的事件都是 `None`。
- 给 WP10（屏蔽别的服务器上的社群，ADR 0004 的“影响”一节）：`common/policy.py` 的 `ctx.policy`，`server_allowed(服务器名)` 对被屏蔽或不互通的服务器答假，`community_blocked(空间 ID)` 对被屏蔽的社群答真，只读内存、不做 I/O；`server_of(ID)` 从账号、房间或事件 ID 取出服务器名（带端口）。默认全部放行，WP10 在启动时装上自己的实现，只能装一个；测试替身 `FakePolicy` 可以手动屏蔽。目录结果、社群预览、经模块的加入和 WP1 的私聊请求放行前各问一次。
- 一键安装脚本第一版（`server/deploy/install.sh`，说明在 `server/deploy/README.md`）：在全新的 Debian 或 Ubuntu 上装好 Synapse 和 U社 模块、PostgreSQL、入口代理（Caddy，向 Let's Encrypt 申请证书）和中继（coturn），装完自检并打印第一批邀请码；再运行一次就是升级，沿用上次的选项，数据和密钥不变。要点：
  - Synapse 镜像由官方镜像加上 `usir_synapse` 在本机构建，构建目录里只有这一个包和构建好的网页后台，最后一步再确认没有 `usir_synapse_dev`。
  - 网页后台：先按 WP10 的 `web/admin/Dockerfile` 在 Node 容器里构建（构建目录是 `web/`，依赖按 npm 的锁文件装），把构建好的文件拷进 Synapse 镜像的 `/usr/local/share/usir/admin`，构建用的镜像随即删掉；模块配置的 `governance.admin_ui_dir` 指向这个目录，镜像构建时检查有 `index.html`（没有它 `governance` 不启动）。部署者用 `usir-admin link --name <名字>` 签发的链接登录 `https://<服务器名>/admin/`，自检加了一项“后台的网页可以打开”（200、`text/html`、带 `frame-ancestors 'none'`）。在会重新签发 TLS 的代理后面安装时，用环境变量 `USIR_BUILD_CA` 给出代理的 CA 证书，构建走宿主网络并带上代理设置，证书不进镜像。开发容器里构建两个镜像约 20 秒。
  - 四个容器都用宿主网络：Docker 的端口转发会把 IPv6 客户端的地址换成它自己的，入口代理按地址限速就会把所有 IPv6 用户算成一个人；中继也要一大段端口。Synapse 和 PostgreSQL 只听 127.0.0.1。
  - 密钥（数据库口令、模块的身份密钥、后台链接密钥和举报内容的密钥、中继的共享密钥、Synapse 的两个密钥）只生成一次，只放在 `secrets/` 下的文件里，每个文件只有用它的容器读得到，配置文件里没有密钥（Synapse 设了 `allow_secrets_in_config: false`）。身份密钥或数据库口令不见了而数据还在时拒绝继续，不会悄悄换新的。举报内容的密钥（WP10 的 `governance.evidence_key_path`，核对过的举报内容用它加密存进数据库）是后来加的：之前装的服务器升级时自动生成，`.env` 记下 `USIR_EVIDENCE_KEY`；之后它不见了也拒绝继续，提示从备份恢复，确实找不回来时删掉 `.env` 里这一行再运行。
  - 自建服务器默认要求邀请码（模块配置里的 `auth.invite_code_required: true`，运营者随时可以用 `usir-admin` 改）。邮件服务器可选，只允许 STARTTLS 或 TLS（威胁模型的后续工作）；不设时只开放密钥身份注册。
  - 不保留 IP：入口代理的日志只留证书管理的错误。实测发现只把级别设成 ERROR 不够，Synapse 停着时每个失败的请求都会连同客户端地址和请求头记一条，所以只放行 `tls` 下的日志。coturn 的 `log-file=/dev/null` 要配 `simple-log`，否则它想写 `/dev/null_日期.log`；这几行放在配置的最前面，否则 coturn 读后面的行时报出的警告会先打开默认的 `/var/tmp/turn_进程号_日期.log`（coturn 4.19 不认的 `no-dtls` 就引出过一个）。Synapse 的日志从 WARNING 起，访问记录不记。
  - 云服务器在 1:1 NAT 后面时（公网地址不在网卡上），脚本按域名的 A 记录给 coturn 设 `external-ip`。
  - 自检（`server/deploy/selfcheck.py`，装在 `<安装目录>/bin/selfcheck`）在 Synapse 容器里只连本机：证书、客户端和联邦接口、签名公钥、`/.well-known/matrix/server`、服务器信息；开发登录 404、镜像里没有开发包、Synapse 的管理接口不对外、自己的注册关闭、没有密码登录；中继的地址探测，用模块签发的凭据在 UDP 和 TCP 上实际分配中继、转发地址是公网地址、拒绝转发到内网和本机地址、可以转发到本服务器的公网地址。
  - 本机实测（Ubuntu 24.04 的开发容器，`--tls internal`）：第一次安装 24 到 28 秒，自检 20 项全部通过（本机的地址不是公网地址，“可以转发到本服务器的公网地址”这一项不做）；再运行一次（升级）数据、邀请码和账号都在，旧镜像删掉；模拟 1:1 NAT（`--public-ip 203.0.113.7`）时中继给出的转发地址是 203.0.113.7；加上和去掉邮件服务器都生效，密码只在 `secrets/` 里；同一台机器上再装第二台、身份密钥丢失时都拒绝。按真实流程：没有邀请码的密钥身份注册得到 403 `USIR_AUTH_INVITE_CODE_REQUIRED`，错的邀请码得到 `USIR_AUTH_INVITE_CODE_INVALID`，带邀请码注册、令牌登录、同步、从模块接口取中继凭据并在 coturn 上分配都成功；从本机网卡地址（不是 127.0.0.1）发来的这些请求之后，Synapse 的 `user_ips` 里只有 127.0.0.1，所有容器的日志里找不到这个地址、账号 ID 和邀请码。ACME 申请证书要等公网测试环境，本地只核对了 Caddy 把两种模式的配置解析成预期的签发方。
- 服务账号的限速豁免（WP2 在两台服务器的测试里发现）：原来用模块回调 `get_ratelimit_override_for_user` 返回每秒 0 次、突发 0 次，Synapse 1.167 把它当成“一次都不许”，服务账号一个邀请都发不出；而且这个回调只有邀请的三个限速器会问，发消息、踢人和封禁的 `rc_message` 不问。现在改为每次启动经管理接口写 Synapse 自己的按账号覆盖（`override_ratelimit`，每秒 0 条即完全不限速），所有限速器都先查它。本机监听还没起来时重试约两分钟，仍然不行就启动失败，提示检查 `admin_api_base_url`。证据：`tests/common/test_service.py`，真实 Synapse 上服务账号连发 12 个邀请（超过邀请和消息限速的突发 10 次）的 `tests/integration/test_synapse.py::test_the_service_account_is_exempt_from_rate_limits`，去掉豁免时同一测试得到 429。

## 下一步

1. 公网测试环境：等 Ak 的两台服务器和测试域名（要准备的东西写在项目文件 `wp1/public-test-env.md`），到位后用安装脚本装好，确认 ACME、两台互相联邦、从外网访问。然后先在大陆以外跑一遍 `mainland_probe.py` 作对照，再请大陆的测试者测第一批（验证 03）；WP9 的测量 App 做好后在手机上测同样的步骤。CI 的 `server / install` 每次在全新的 Ubuntu 上运行 `install.sh --tls internal` 并自检。
2. 资源占用（验证 14）的后续：每个社群的上限等 Ak 在 G1 定（报告建议暂按 5000 人、30 个频道，30 个频道是按 5 个房间推算的）。30 个频道全部满员的 5000 人社群和真实的入门级云服务器上的复测在 G3 之前；请 WP0 把 `resources.py`（4 核约 80 分钟）和接着跑的 `federation_burst.py` 放进定时的流水线，每晚还是每周由 WP0 定。状态压缩（`synapse_auto_compressor`）和缓存的自动调整在第三阶段评估；每次升级 Synapse 要看它会不会重建用户目录。
3. 短信（验证 13）：服务商的账号到位后测第一批到达率，需要的东西见下面的“正在等什么”。
4. 威胁模型的后续工作：服务账号换令牌的运营者命令；G1 安全评审讨论访问令牌要不要过期。
5. 安装脚本的后续：公网测试环境的推送网关（等 Firebase 项目和苹果开发者账号）；中继同时监听 443 端口（TCP 443 被入口代理占用，要加一层按协议分流的转发，做法等“中继”和“从中国大陆连接”两项验证）。
6. 第二阶段：私聊请求和叫对方上线经用量检查，动作名 `dm.request` 和 `dm.nudge`，计数在 WP10；私聊请求放行前问 `ctx.policy.server_allowed`，WP10 的 #118 已经在启动时装上判断，被屏蔽或不互通的服务器答 `USIR_GOVERNANCE_SERVER_BLOCKED`。私聊子包要在 `ctx.rooms` 上把私聊房间分类为 `RoomClass(RoomKind.DM)`：WP2 的保留期（#140）按这个类别用 `retention.dm_days` 清除，认不出类别的按 `retention.other_days`，两者现在默认都是 3 天。
7. 中继的流量上限在第三阶段。

## 已经达到的验收标准

- 配置基线下，审核人连续批准 10 名新成员进入有 30 个频道的社群，不触发限速；服务账号的批量操作不受限速。证据：真实 Synapse 上加载基线的 `tests/integration/test_baseline.py::test_ten_approvals_into_thirty_channels_are_not_rate_limited`（310 个邀请和 310 次加入全部 200），开发环境两台服务器上的 `tests/e2e/wp1/batch_approvals.py`（一半新成员在 hs2，全部 200）；服务账号连发超过限速的邀请和消息：`tests/integration/test_synapse.py::test_the_service_account_is_exempt_from_rate_limits`、`test_baseline.py::test_the_service_account_is_not_counted`。发消息的频率上限由模块执行：`tests/common/test_messages.py`，真实 Synapse 上的 `test_baseline.py::test_messages_are_limited_by_the_module`。WP2 用真实的社群流程复测（审核人的 App 发邀请、对账器拉人进频道）：310 个邀请 72 秒发完，10 人 35 秒全部加入，没有一次 429，见[验证报告 04](../verification/04-community-consistency.md)的“连续批准 10 人”；WP0 的 #86 把 `batch_approvals.py` 接进了每晚的流水线。
- “登录架构”验证（G1 之前的部分）：邮箱验证码和密钥身份、令牌登录、登录的放行、二次验证和单设备接管在开发环境跑通；Synapse 1.167.0 的其他登录途径逐条被拒。证据：[验证报告 01](../verification/01-login-architecture.md)，`tests/e2e/wp1/login_architecture.py`。
- 没有经过模块放行的登录全部被拒绝：别的设备 ID、不带设备 ID、重复使用、别处签发的令牌、密码登录、服务账号、二次验证的凭证都得不到设备。证据：`tests/auth/test_logins.py`、`tests/auth/test_reauth.py::test_a_credential_never_logs_in`；真实 Synapse 上的 `tests/integration/test_synapse.py::test_logins_the_module_did_not_grant_are_refused`、`test_second_verification_and_deactivation`。
- 二次验证（“登录架构”验证的一项）：凭证绑定用途、账号和 Matrix 会话，只能用一次，过期作废；邮箱和密钥两种方式。证据：`tests/auth/test_reauth.py`，真实 Synapse 上移除设备的 `test_second_verification_and_deactivation` 和邮件的 `test_second_verification_codes_by_email`。
- 注销接口凭二次验证的凭证执行、不需要设备，名下有社群时被拒；注销后账号 ID 不能再注册，Synapse 自带的注销被挡住；被暂停的账号注销后邮箱仍然注册不了。证据：`tests/auth/test_deactivate.py`，真实 Synapse 上的 `test_second_verification_and_deactivation`、`test_a_suspended_account_stays_suspended_after_deactivation`。
- 单设备接管：完成后旧设备下线，10 分钟没有进展时新设备下线、续期之后不会，旧设备不参与也能完成。证据：`tests/auth/test_takeover.py`，真实 Synapse 上的 `test_key_identity_registers_logs_in_and_takes_over`。
- 密钥身份（部分）：用测试向量的密钥注册和登录，账号 ID 与 `account-id/key.json` 一致；签给另一个服务器名的应答失败；同一份应答只能用一次。证据：`tests/auth/test_keys.py`、`tests/auth/test_ids.py`。“更换密钥后旧密钥不能登录”的判断已写好并有测试，更换接口在第三阶段。
- 人机验证和注册限速（部分）：没有答题的注册被拒绝；同一地址超过上限后被拒绝，IPv6 按 /64；调高难度、关闭注册方式、改为要求邀请码之后不用重启，下一次注册就按新设置执行。证据：`tests/auth/test_pow.py`、`test_keys.py`、`test_service.py`。
- 要求邀请码时，没有、错误、用完、撤销、过期的邀请码都被拒绝。证据：`tests/auth/test_keys.py::test_invite_codes`、`test_revoked_and_expired_invite_codes`，邮箱的 `tests/auth/test_email.py::test_an_invite_code_is_checked_at_the_start_and_used_at_registration`、`test_an_invite_code_used_up_meanwhile`。
- 手机验证码的注册和登录（五种方式里的第二种，对着替身）：新号码注册、老号码登录、不能收短信的号码被拒、服务商出错时答 502，手机号和邮箱是不同的身份，开始请求对有没有账号的号码回答一样。证据：`tests/auth/test_sms.py`，真实 Synapse 上的 `tests/integration/test_synapse.py::test_sms_codes_register_and_log_in`。
- 短信接口超过号码、地址或全天预算的限额后停发（另有按国家的限额），预算重启后还在，运营者调高后马上生效。证据：`tests/auth/test_sms.py` 的 `test_one_number_gets_one_sms_a_minute_and_five_an_hour`、`test_one_number_gets_ten_sms_a_day`、`test_one_client_address_gets_ten_sms_then_ten_an_hour`、`test_each_country_has_an_hourly_limit`、`test_the_daily_budget`、`test_a_budget_of_zero_sends_nothing`。
- 邮箱验证码的注册和登录（五种方式里的第一种）：新地址注册、老地址登录并开始接管、地址按规范形式比较、错的验证码倒数、过期和用过的作废。证据：`tests/auth/test_email.py`、`test_codes.py`，真实 Synapse 和 SMTP 上的 `tests/integration/test_synapse.py::test_email_codes_register_and_log_in`。
- 后台用命令行签发的一次性链接登录：链接只能用一次，伪造、过期、别的服务器的链接换不到会话，没有会话或会话过期、退出后的请求都被拒绝，别的网站发起的写操作和换会话被拒绝；邀请码能发放、列出和撤销；可调数值改了立即生效，不合法的修改一项都不改；命令行的每个命令在真实 Synapse 上跑通。证据：`tests/auth/test_admin.py`、`tests/auth/test_admin_cli.py`，真实 Synapse 上的 `tests/integration/test_synapse.py::test_admin_session_and_its_checks`、`test_admin_api_invite_codes_and_config`、`test_admin_command_line`。
- 服务器信息接口和中继凭据：`server_info` 的 `relay` 部分；凭据的口令能按 coturn 的算法核对，标签里没有账号 ID，每天更换，没有登录拿不到。证据：`tests/relay/test_relay.py`，真实 Synapse 上的 `tests/integration/test_synapse.py::test_relay_credentials`。经 coturn 实际中继的一项留给开发环境的冒烟测试和“中继”这项验证。
- 自建服务器默认不开放注册，由部署者发放和撤销邀请码（一键安装的部分）：安装脚本把 `auth.invite_code_required` 设为打开，第一次安装时发放第一批邀请码，之后用 `usir-admin invite create | list | revoke` 管理；自检报告是否要邀请码。证据：`server/deploy/install.sh`、`server/deploy/selfcheck.py`，本机实测见上面“一键安装脚本第一版”。
- 自检里“没有明文邮箱”（部分）：数据库和 Synapse 日志里找不到测试用的邮箱地址和验证码。证据：`test_email_codes_register_and_log_in`、`tests/auth/test_identities.py::test_the_table_holds_no_address`、`test_email.py::test_logs_carry_no_address_or_code`。一键部署的自检脚本到时复用同样的检查。

## 没有解决的问题

- 发往另一台服务器的邀请比本机慢（中位数 145 毫秒对 80 毫秒，95% 在 1.15 秒以内），可能是对方 `rc_federation` 的排队。10 人连批共 73 秒，不影响验收，暂不调 `rc_federation`，等真实社群流程的复测和公网测试环境的数据。
- 删除也计入发消息的频率（不计的话改造过的客户端可以用删除事件刷屏），所以管理员连续删除超过 10 条消息时每 5 秒才能删一条。治理后台的批量处理走服务账号，不受影响。以后如果需要，可以给删除别人的消息另设一档。
- 人机验证的默认难度按估算定（服务器上每次尝试约 4 毫秒，中端手机估计 15 到 30 毫秒），要等 WP3 在真机上测了再调。
- 注销前的检查和停用之间有很短的空档：检查通过后、Synapse 停用前，同一账号的另一台设备如果正好新建社群，这个社群就没有群主了。要同一个人用两台设备同时操作，写进威胁模型，不另加锁。
- 官网的注销入口用邮箱时也要答人机验证题（与登录相同，否则二次验证会成为不用答题就能发邮件的口子），WP10 的网页要能算 Argon2id。
- 有人反复给别人的邮箱申请验证码，可以在一天内用完这个邮箱的 10 封限额，让本人当天收不到验证码。每次申请都要答一道人机验证题，所以这种骚扰有成本；限额是在“不让人用邮件轰炸别人”和“不让人把别人锁在门外”之间取的折中，写进威胁模型，实测后再调。

## 正在等什么

- 公网测试环境：需要 Ak 提供两台服务器和一个测试域名（第一阶段的“公网测试环境”和大陆连接的实测要用）。
- 短信的第一批到达率：需要项目方选定一家能发大陆号码的服务商并开好账号（要以运营主体的名义报备签名和模板，见报告 13 的“服务商的报备要求”），再准备三家运营商的测试手机卡，最好装在安卓手机上，便于取出精确到秒的接收时间。

## 需要的真实凭据

暂时没有。第一批到达率要用短信服务商的账号，它配在公网测试环境的服务器上，不进仓库和流水线；开户的事见上一节。Google 和 Apple 的凭据到第二、三阶段再提。

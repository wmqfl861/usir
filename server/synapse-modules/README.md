# Synapse 模块

| 包 | 内容 | 负责方 |
| --- | --- | --- |
| `usir_synapse` | 正式的模块包，入口是 `usir_synapse.UsirModule`。子包 `common`、`auth`、`relay`、`dm` 归 WP1，`community`、`retention`、`media` 归 WP2，`governance`、`directory` 归 WP10。子包之间只通过 `common` 协作 | 见 `OWNERS.yaml` |
| `usir_synapse_dev` | 只用于开发和测试的接口（`contracts/http/dev.yaml`）：`POST /_usir/client/v1/auth/dev/login` 直接签发登录令牌，另有私聊规则的开关和删掉一个房间的接口。不进发布的镜像，服务器名不在 `usir.test` 之下时拒绝加载 | WP1 |

`pyproject.toml` 定义的发布包 `usir-synapse` 只包含 `usir_synapse`（连同各子包的升级脚本）。开发环境通过 `PYTHONPATH` 直接加载源码，两个包都能用。

```sh
pip install -r requirements-dev.txt   # Synapse 1.167.1、pytest 和 pytest-xdist、ruff
ruff check . && ruff format --check .
python -m pytest                      # 全部测试，含真实 Synapse 上的集成测试
python -m pytest -n auto --dist loadfile   # 同样的测试，每个处理器各跑一部分文件；CI 这样跑
python -m pytest -m "not integration" # 只跑单元测试
```

## 模块配置

```yaml
modules:
  - module: usir_synapse.UsirModule
    config:
      service_localpart: usir-service            # 服务账号，默认 usir-service
      admin_api_base_url: http://127.0.0.1:8008  # 本机监听的地址，不经入口代理
      subpackages: [auth, relay, dm, community, retention, media, governance, directory]
      tunables: {}                               # 可调数值的部署默认值，键是 <子包>.<名称>
      admin_origins: []                          # 治理后台另外的来源，例如 https://admin.example
      client_address_header: X-Usir-Client-Address  # 只在入口代理后面配置
      trusted_proxies: [172.30.0.10]             # 入口代理的地址或网段
      auth: {}                                   # 每个子包一节自己的配置
```

客户端地址只用来按地址限速。入口代理不把客户端地址转给 Synapse（监听配置 `x_forwarded: false`，并去掉 `X-Forwarded-*`），所以 Synapse 的日志和 `user_ips` 表里只有代理的地址。代理只在 `/_usir/client/v1/auth/` 和 `/_usir/public/` 两组路径上把客户端地址写进自己的头 `client_address_header`，其他路径一律去掉这个头。模块只相信来自 `trusted_proxies` 的连接带的这个头，头的值不是一个 IP 地址时按代理的地址计。不配置 `client_address_header` 时（没有代理的开发环境），连接的地址就是客户端的地址。配置了头而没有 `trusted_proxies`、或者头名是 `X-Forwarded-For` 这类 Synapse 和代理自己会读的头时，模块拒绝启动。

服务器名（Synapse 的 `server_name`）要是小写的域名或 IP 地址，可以带端口，最多 220 个字符（[account-id.md](../../contracts/formats/account-id.md)），不合格时模块拒绝启动：App 只按小写的服务器名签名和计算随机数，换一种写法谁也登录不了，而有了账号以后服务器名不能再改。

加载时建立公共部分，依次调用启用的子包的 `setup`。之后的启动在后台进行：主进程上执行升级脚本，所有进程读取可调数值，主进程上建立服务账号并让它不受 Synapse 的限速，再启动各子包（`setup` 返回的对象的 `start()`，或子包自己的 `start(ctx)`）。启动完成之前，`/_usir` 的请求先等待；启动失败时这些请求一律返回 503 `USIR_SERVICE_UNAVAILABLE`，错误写进日志。`UsirModule` 只能配置一次。

## 公共部分（`usir_synapse/common/`）

由 0A 写出初版，之后归 WP1 维护。对照的是接口约定页 C3 末尾的表。

| 文件 | 内容 |
| --- | --- |
| `router.py` | `/_usir` 的统一入口。三组接口各注册一个资源，子包用 `ctx.router.add(Group, 方法, 路径模板, 处理函数, access=…, owner=…)` 登记路由。`Access.NONE` 不鉴权，`Access.USER` 校验 Matrix 访问令牌，`Access.ADMIN` 校验治理后台的会话 cookie（核验器由 WP1 用 `install_admin_sessions` 装上）。后台的写操作必须是 JSON，并且不能来自其他站点。请求体由 `Call.json()` 严格解析，超过 64 KiB 返回 413，格式错误时不把内容写进日志。应答不是 JSON 的（例如一个文件），处理函数自己写进 `call.request`、结束请求，再返回 `None`。访问令牌里有 ASCII 以外的字符时答 401（Synapse 自己会答 500）。路径和查询里的参数不是 UTF-8、或者带 U+0000 时答 400（PostgreSQL 连比较都不收 U+0000），请求体里的文字由各子包自己查。`Call.client_address` 按上文的 `ClientAddressPolicy` 取客户端地址，只能用于限速 |
| `server_info.py` | `GET /_usir/client/v1/server_info`。各子包在 `setup` 里用 `ctx.server_info.provide(部分, 提供函数, owner=…)` 填自己的部分：`registration`、`relay`、`directory`、`announcements` 各一个提供方，`retention` 和 `limits` 由几个子包各填自己的键，重名算错误。提供函数每次请求都调用，可以是异步的 |
| `signing.py` | C7 的签名做法：规范 JSON、严格的 base64url、严格的 Ed25519 核对，对照 `contracts/testvectors/signing/` |
| `registry.py` | 同一台 Synapse 上的另一个模块（例如 `usir_synapse_dev`）按名字找到子包提供的对象，例如 `auth` 的登录放行 `LOGIN_ISSUER`；反过来开发包提供私聊规则的开关 `DM_RULES`，`dm` 每次判断时查它 |
| `errors.py` | `UsirError(错误码, **参数)`：HTTP 状态和允许的参数取自 `contracts/errors/` 的登记，带 `retry_in_ms` 时同时给出 `Retry-After`。`/_usir` 的处理函数和 `check_event_allowed` 里抛出它；`user_may_create_room`、`user_may_invite`、`user_may_join_room`、`check_event_for_spam` 里返回 `callback_rejection(错误码, **参数)`，状态码固定是 403。两种写法客户端收到的都是 `USIR_` 码本身，细节和不能用的回调见 `contracts/errors/README.md` |
| `ratelimit.py`、`state.py` | 按来源地址限速：只在内存里计数，不写日志，不入库，地址经每次启动都不同的密钥散列后才作为键。IPv6 按 /64 前缀计，一个 /48 合起来最多是一个 /64 的 16 倍：整段 /48 很容易拿到，里面有 65536 个 /64；手机网络又给每部手机一个 /64，几千部手机可能在同一个 /48 里，所以不能更少。内存状态集中在可替换的 `StateStore` 接口后面 |
| `messages.py` | 需求里“发消息的频率上限”：按账号计数本服务器账号发出的、不是状态事件的每一个事件（消息、加密事件、贴纸、表情回应、删除、叫对方上线都算，换个事件类型绕不过去），成员事件和其他状态事件不计，服务账号不计。只在内存里计数，不写日志。在 `check_event_allowed` 里执行，Synapse 还没建立事件就拒绝，应答和 Synapse 自己的限速一样是 429 `M_LIMIT_EXCEEDED` 带 `retry_after_ms`，SDK 会等到时间再发，同一个事务号可以重发。可调数值 `common.messages_per_minute`（默认 12，0 表示模块不计数）和 `common.message_burst`（默认 10），即 Synapse `rc_message` 原来的默认值，两个数都经 `ctx.usage.scale` 按账号的等级换算。配置基线因此把 `rc_message` 放宽到每秒 2 条、突发 400 条，留给成员事件和状态事件，见 `server/deploy/dev/synapse/baseline.yaml` |
| `tunables.py` | 可调数值：子包在 `setup` 里 `define`，部署可在配置里改默认值，管理接口改动后立即生效并存进 `usir_common_tunables`。有两种不能让后台随手改：说一样东西保存多久的，定义时写 `lowering_deletes=True`，因为改短会删掉更早的内容，收不回来，所以改短的值 7 天以后才生效，在那以前 `get` 给的仍是原来的，改回去就收回了；只给测试用的（一天有多长），写 `tests_only=True`，管理接口不列出，也不收。写在模块配置里的、直接写进数据库的，下次启动就生效 |
| `policy.py` | 是否和某台服务器、某个社群打交道：`ctx.policy.server_allowed(服务器名)`（被屏蔽或不互通的答假）和 `ctx.policy.community_blocked(空间 ID)`，只读内存、不做 I/O，目录结果、社群预览、经模块的加入和私聊请求放行前各问一次；还不认识的服务器先算放行。`await ctx.policy.server_allowed_now(服务器名)` 遇到不认识的服务器时先问它一次再答（最多 10 秒），只用在人本来就在等那台服务器、答错了又会留下东西的地方，现在是社群的预览和新建私聊。`server_of(ID)` 取出服务器名（带端口）。默认全部放行，WP10 装上自己的实现（ADR 0004）；加入和邀请本身由 WP10 经 Synapse 的回调拦 |
| `usage.py` | 用量检查：各入口放行前调用 `ctx.usage.check(账号, "<子包>.<动作>", …)`，拒绝时是 `USIR_USAGE_LIMIT_EXCEEDED`（检查器调用 `refuse(动作, retry_in_ms=…)`，抛出的 `UsageLimitExceeded` 带着动作和多久以后可以再试；有自己错误码的入口换成自己的码，例如 `dm` 的两个上限），被暂停的账号是 403 `M_USER_SUSPENDED`。`common` 自己计数的上限（发消息的频率）不逐次检查，而是用 `ctx.usage.scale(账号, 正常的上限)` 取这个账号适用的整数上限（低档账号更小，正数上限至少 1），检查器没有 `scale` 或给出的数不合理时用正常的上限并记一条错误日志。默认不做限制，WP10 装上自己的实现 |
| `rooms.py` | 房间的类别：私聊、社群的空间和三类频道，或者都不是。`dm` 和 `community` 各登记自己的判断，两者结论不一时都不算。`classify` 只认本服务器的社群；本服务器上还有别的服务器社群的副本，`community` 为它们另登记一个判断（`remote=True`），只有 `classify(房间, remote=True)` 在前面的判断都不认识时才问它，保留期和文件按副本的类别处理 |
| `room_state.py` | 事件回调按需读房间的状态。只要有模块注册了 `check_event_allowed` 或 `on_new_event`，Synapse 就在每个事件前后各读一遍整个房间的状态，5000 人的频道里每条消息要读一万个事件。`build_context` 在 Synapse 的这两个方法前面装上自己的：回调收到的 `state_events` 不是字典，用 `await state_of(state_events, [(类型, 状态键), …])` 读自己要的几条（状态键写 `None` 表示这个类型的全部），直接当字典查会报错。服务器上另有别的模块注册这两个回调时，仍由 Synapse 自己读全部状态，`state_of` 的写法不变。对着 Synapse 1.167.1 写，升级时由 `tests/common/test_room_state.py` 和 `tests/community/test_synapse_community.py` 把关 |
| `deletion.py` | 删除一个房间，连同还在里面的成员：`await delete_room(api, 房间)`。Synapse 的管理接口先把本服务器的成员一个个移出，几千人的房间要很久；这里直接用 Synapse 内部的清除，再让 Synapse 不再相信它记得的、已经没有共同房间的人的设备名单（清除会跳过这一步，以后开始的私聊就会按旧名单加密）。清除还漏掉房间状态的变化记录（`current_state_delta_stream`，写着谁什么时候进出），这里直接从 Synapse 的这张表里删掉这个房间的。它不通知任何人，只用于谁也不能再用、成员从别处知道已经结束的房间：解散的社群的频道和副本，本服务器的人都离开了的私聊（`retention/left.py`）。用到 Synapse 的内部对象，对着 1.167.1 写，升级时由真实 Synapse 上的 `tests/community/test_synapse_community.py`、`tests/retention/test_synapse_retention.py` 和两台服务器的 `tests/e2e/wp2/test_retention.py` 把关，设备名单那一步只有最后这个查得到 |
| `devices.py` | 别的服务器的用户有哪些设备，Synapse 记着一份名单。`await recheck_devices(api, 账号们)` 让它不再把记着的当成最新的，下一次有人查就重新问对方的服务器，30 秒内没人查它自己也会去问；没有记着的账号和本服务器的账号不动。`dm` 在私聊开始时调用，`community` 在别的服务器的人进社群时调用，原因见下文“私聊的服务器端规则”。用到 Synapse 的内部对象，对着 1.167.1 写，升级时由 `tests/common/test_devices.py`（用到的两个方法还在不在）和两台服务器的 `tests/e2e/wp1/dm_rules.py`、`tests/e2e/wp2/test_federation.py` 把关 |
| `reconnect.py` | 停过的服务器一回来，马上和别处接上。连不上一台服务器时，Synapse 隔一会儿再试，越隔越久（默认 10 分钟、20、40，最长一周），听见那台服务器说话才马上接着发。停过的服务器开机以后，要是没有人先写点什么，停了多久，别处的新消息最多还要差不多那么久才来，这边没有发出去的也一样，都没有提示。这里在启动以后，给每台有人和本服务器的人在同一个房间里的服务器发一个空的事务，哪一台 Matrix 服务器都认；一问一答，两边就都不等了。请了本服务器的人、收了他们申请的服务器也发，回答可能等在那边；被请到这里、向这里申请的人所在的也发，他们可能已经谢绝、撤回了（`withdrawals.py`）。一秒发二十台；没有答的，1、5、25 分钟后各再发一次。以后每 5 分钟轮着问其中一台，三台都不答就当是自己断了网，每分钟再问，有一台答了就再给所有的发一遍。数据库停过，或者有一阵写不进别处发来的东西（`unstored.py`），恢复以后一分钟没有再出错，也给所有的发一遍：这期间别处发来的都被拒绝了，它们也在等。另外，一台服务器在哪里，别处要读它的网站（`/.well-known/matrix/server`），读不到的 Synapse 记一个小时，这期间改连 8448 端口，我们的服务器不开；这里改成记两分钟。对方关着的时候，Synapse 还有三件事做得不对，这里改过来：头一次发给它的，它过了一小时以上才回来，或者这边重启过，就不再发，现在从头一条开始补；停机前一刻写的，要等这里又有人写点什么才发，现在启动以后马上发；加入和申请，刚才没有答的服务器一律不问，现在问过答得上的再去问它们，最多三台。多久再试一次写在 `server/deploy/synapse/production.yaml` 的 `federation` 里 |
| `unstored.py` | 数据库写不进去的时候，别的服务器发来的消息不会少。磁盘满了一会儿，或者数据库正在重启，这时别处发来一条消息，Synapse 没有存下，照样回答“收到了”，对方就不再发；要等那边有人在同一个房间里再写一句，Synapse 才去问前面那条。冷清的频道里可能要几个星期，也看不出少了。这里两步都改成等数据库。头一步是先记下来：记不下就拒绝这一批（503），对方几秒以后自己再发一次，已经记下的不会重。第二步是查过以后写进房间：写不进就隔 1 秒、2 秒、4 秒再试，最长隔 60 秒，同一个房间里后来的排在它后面；这中间服务器停了，开机以后接着做，因为已经记下了。只认数据库说自己有问题的：连不上、没有地方、正在停或者正在启动、别的事务挡着。它嫌这条消息不对的，再试也一样，照旧丢掉。发给单台设备的消息没有存下时，Synapse 自己就会拒绝整批。被拒绝几次的服务器会越等越久，所以每次都告诉 `reconnect.py`。在 Synapse 的四个内部方法外面各包一层，对着 1.167.1 写，升级时由 `tests/common/test_unstored.py`（它们还在不在、参数变没变）和两台真的 Synapse 上的 `tests/community/test_synapse_unstored.py` 把关 |
| `withdrawals.py` | 谢绝邀请、撤回申请，都告诉对方的服务器；它关着，就等它回来再告诉。本服务器没有人在那个房间里，离开不会自己传过去，要向房间里的一台服务器要模板，签好交回去（`make_leave`、`send_leave`）。Synapse 谢绝邀请时只问一次发邀请的人的服务器，撤回申请时谁也不告诉，因为不知道该告诉谁；没有告诉成的，以后也不再提，那边一直显示“已邀请”“申请中”，私聊请求也一样。这里谢绝的告诉发邀请的人的服务器，撤回的告诉建房间的人的服务器，App 最多等 10 秒。没有告诉成的记在 `usir_common_withdrawals` 里，里面只有离开事件的 ID 和要告诉的服务器；Synapse 不再晾着那台服务器时（它打过招呼，或者该再试了）补上，30 天还没有补成的，下次启动时不再补。他后来又被邀请、又申请、已经在房间里的，不补。本服务器有别人在那个房间里的，离开自己会传过去，只有两种不行。以前在里面待过、又被邀请的人，邀请还没有传进房间（对方的服务器刚发完邀请就关了）就谢绝的，Synapse 当成是上一次的离开，什么也不做。申请以后房间改成不收申请了，本服务器的头一个人又刚进去、里面有谁还没有问全，这时撤回的，Synapse 会拒绝。这两种也照没有人在里面那样告诉对方；对方会把这条离开传给房间里别的服务器，不会传回来，所以自己也把它收进房间（当作从对方那里来的） |
| `lost_rooms.py` | 从备份恢复以后，找回备份之后才进的房间：私聊，和别的服务器上的社群。别的服务器都知道这里的人在里面，照样写来，Synapse 不认识这个房间，收下就丢掉。这里等它处理完一批事件，再向写来的服务器问房间的状态，里面有本服务器的用户在那段时间里签过名的加入，就让他经建房的服务器重新加入；频道回来以后，它的空间也这样找回来，别的频道由 App 自己加入。备份之前就有这里的人在里面的社群，频道由 Synapse 接上，空间没有人写，所以频道里来了消息时，向写来的服务器问一次空间最新的事件，缺的交给 Synapse。这里的人在备份之前发出的私聊请求，对方在备份之后才答应的，这里还当他没有答应，写的不发给他：恢复以后的一个星期里向他的服务器问，答应了的，这段时间写的他也收得到：五秒以后写一条接在两边最后一条后面的事件，手机上看不到，他的服务器收到就来要前面的（`tell_who_came`，`community/recovery.py` 对自己的社群也这样做）。不知道的是哪一段时间，由 `after-restore.sql` 写进 `usir_common_restores`；从来没有恢复过的服务器什么也不做。什么样的加入算数，最多问多少，见威胁模型 wp1-login 的 T66。用到 Synapse 的内部对象，对着 1.167.1 写，升级时由 `tests/common/test_lost_rooms.py`（用到的方法还在不在）和两台服务器上的 `tests/e2e/wp2/test_recovery.py`、`tests/community/test_synapse_two_servers.py` 查，后一个每个 PR 都跑 |
| `beginnings.py` | 前面的哪里都没有了，后面的照样接上。一个人头一次进一个房间，他的服务器只拿到从那时起的事，更早的有人往回翻才去要。原来有的服务器后来从备份恢复了，或者再也不在了，更早的就哪里都没有了。以后别的服务器从他那里要来他进来的那一条，Synapse 想知道房间那时的样子，问的是“前面那一条之后是什么样子”，没有人答得出，它就不收这一条，也不收接在后面的一条：往回翻找不到，也看不出少了；刚恢复的服务器还会不知道他进来了。他的服务器答得出的是“这一条之前是什么样子”，这里就改问这个。问的是同一台服务器，答案照 Synapse 平常的样子核对；前面的只要有一条在这里，就不这样做，所以不会代替这里已经有的。别人主动发来的，Synapse 照旧不收；这台服务器自己去要来的，用 `take_first` 交给它（`lost_rooms.py` 和 `community/catch_up.py` 都用）。用到 Synapse 的内部对象，对着 1.167.1 写，升级时由 `tests/common/test_beginnings.py`（用到的方法还在不在）和两台服务器上的 `tests/community/test_synapse_two_servers.py` 查 |
| `visits.py` | 不留着账号哪几天用过这台服务器。Synapse 把每天来过的设备写进 `user_daily_visits`，一台设备一天一行，只给它自己的统计用，从来不删，账号注销了也不删，也没有设置能关掉；这里每小时把整张表删空。设备最近一次什么时候来过，在 `devices` 里，随设备一起删掉；令牌最近一次什么时候用过，由配置基线的 `user_ips_max_age` 只留一天。对着 Synapse 1.167.1 写，升级时由 `tests/common/test_visits.py` 查还有没有别的地方用这张表 |
| `wakeups.py` | 补上 Synapse 偶尔早一步的叫醒。发给设备的消息、设备名单、账号数据、已读回执、推送规则这几条流，编号先领后写，读的人只读到前面都写完的那个编号；两件事几乎同时写时，Synapse 写完自己的就叫醒接收方（`Notifier.on_new_event`），这时前一个编号还没写完，接收方读不到自己的又睡下，最多晚到两倍 `/sync` 的等待（约一分钟）；不会丢，房间里的消息和分成多进程的部署没有这个问题。照 Synapse 对房间消息的做法（`_notify_pending_new_room_events`），在 `on_new_event` 和 `send_device_messages` 外面各包一层：叫早了就记下写完、却还读不到的编号，`add_replication_callback` 在每次写完以后看一眼，读得到了再叫一次（发给别的服务器的重发一次）。见 issue #1163。用到 Synapse 的内部对象，对着 1.167.1 写，升级时由 `tests/common/test_wakeups.py` 把关，真服务器上的时延由 WP0 另跑 |
| `older_messages.py` | 往回翻的一页不少消息（issue #1423）。手机以后都从一页的最后一条接着要，那一页中间少了的再也不来，也看不出少了。有人翻到这台服务器没有的地方时，Synapse 向别的服务器要更早的一百条，从最早的写起，一条一条写进数据库；这中间来读的人，得到的是最早的几条，后面直接接着原来就有的，看上去是连着的。两个人差不多同时打开一个频道，或者一部手机把同一页问了两遍，就会这样。这里在 Synapse 的七个方法外面各包一层：写到一半的时候，读的人等这一批写完（最多 10 秒）；读的途中有人开始写，就重读。同步给一个房间的第一页也这样读，并且只到最近一处缺消息的地方为止：房间对手机是新的（刚加入、走了又回来、换了新手机）时，Synapse 从最新的往前给这里有的几条，中间缺了一段也不说，手机就当作是连着的。现在缺口之前的不给，说一声“前面还有”，手机照平常往回翻去要。手机上一次同步以后才走、又已经回来的，Synapse 把这以后来的连成一段给；那一段里缺着，也当作新的房间来给。这一批的第一条写进去以前不用等：那时在向别的服务器问房间的状态，可能很久。手机要的页由 `missed_messages.py` 读，它说出哪里缺；缺的先去要来，再重读，下一处缺的地方留给下一页。一页最多要五次，要不到的跳过，不让人一直等。要的时候一台一台地问，谁答了就算谁的；那一台自己也缺同一段的（和别的断开过，或者恢复过备份），Synapse 就停在那里，这里接着问下一台，最多五台，十分钟里不再拿同一条去问同一台。对着 Synapse 1.167.1 写，升级时由 `tests/common/test_older_messages.py` 把关，它跑的是 Synapse 自己的 `get_messages` |
| `missed_messages.py` | 读历史的一页，说出哪里缺消息，给 `older_messages.py` 用。服务器停了很久，或者和别的服务器断开很久再接上，别的服务器不会把这段时间的消息都发来，每个房间只发最新的一条，再问到前面十条，中间留一个缺口，有人往回翻到那里才去要。以前翻不到，有两种原因。一是要来的消息，Synapse 都当作比原有的更早的历史，手机要“上一次同步以后的”，就一条也得不到；这里把它们算作在缺口那时候到的。二是缺口之前的消息够填满一页，或者断开时这台服务器上的人自己也在说话，Synapse 就不先去要，直接回答，手机从缺口上翻了过去；这里找出缺口在哪里，那一页到那里为止。缺口后面是哪些消息，顺着每条消息写明的“前一条”往回找，所以不看收到的时间，两边的先后乱了也对。读的是 Synapse 的 `timeline_gaps`、`event_backward_extremities` 这几张表，对着 1.167.1 写；`tests/common/test_missed_messages.py` 用 Synapse 自己的建表语句和查询，在随机编出来的房间里对照 |
| `remote_files.py` | 服务器之间传文件（issue #1205）。Synapse 有三处限度和我们的服务器合不上，也没有设置能改。**取的一边**：有人打开别处的文件时，Synapse 先把整个文件取回来、留几天，再答 App。取了多少、同时取几个，它按客户端的地址算，而入口代理不告诉它地址，于是所有人合用一份；整个文件要在一分钟里取完，线路慢一点，大文件就永远取不到。这里在联邦客户端取文件的两个方法外面各包一层：按账号算，每个账号同时六个，能取多少由配置基线的 `remote_media_download_burst_count` 定；一分钟里一点内容也没有来才算断，一个文件最多半小时；过了一分钟还没取完的让出位置，自己接着取，好让同一个人后面的图片不用等，这样的最多也是六个，再多的到一分钟就放弃；媒体库所在的磁盘剩不到 2 GB 时不再取，正在取的也放弃，答 429 `M_LIMIT_EXCEEDED`，腾出空间以后自己恢复；正好等于上传上限的文件也取得到。运营者在后台看文件，仍用 `governance/files.py` 自己的那一份限额。**发的一边**：Synapse 对每一台别的服务器同时只处理三个请求（`rc_federation`），文件要传完才算处理完，所以三个大文件没传完，那台服务器的人入群、取密钥、看别的图片都得等。这里让文件另外排队，对每台服务器同时发 50 个，别的请求照旧。用到 Synapse 的内部对象，对着 1.167.1 写，升级时由 `tests/common/test_remote_files.py` 和 `tests/integration/test_remote_files.py` 把关 |
| `hooks.py` | 子包之间的钩子：注销账号前的检查、关闭社群、运营者经 `auth` 的后台接口做的改动（记进治理日志）、给运营者写信（留了邮箱时 `auth` 才登记，见下文“给运营者的邮件”），这四个出错会传给调用方；社群解散、上架资料变化、账号被封停、治理部分删除了本服务器的文件，这四个只通知，出错只记日志 |
| `deliveries.py` | 验证码发不发得出去：`auth` 每发一封邮件、一条短信记一次（`Outbox`），`governance` 照着它在概况页和给运营者的信里说（`ctx.deliveries`）。失败的记下是哪一步、状态码或者异常的类型、从什么时候起连着几次；只有收件人被拒的另外数，多半是地址写错了。没有地址、号码和对方回答的原文，只在内存里，重启以后从头记起 |
| `service.py` | 服务账号（服务器管理员，不受 Synapse 的限速：每次启动经管理接口写 Synapse 自己的按账号覆盖 `override_ratelimit`，每秒 0 条，所有限速器都先查它；Synapse 加载完模块才开始监听，所以连不上时重试约两分钟，仍然不行就启动失败）和本机 Synapse 管理接口的客户端：清除历史、查询文件的信息（上传者、类型、大小、上传时间、是否隔离；没有这个文件时为 `None`）、删除、隔离和解除隔离文件、让设备下线、暂停和停用账号、分页列出本服务器知道的房间（建房者、本服务器的成员数）和房间的成员、删除房间、查询其他服务器是否可达、按编号读本服务器保存的事件（`event`：经房间的上下文接口，不带前后的事件、几乎不读房间状态，得到成员看到的客户端格式，撤回的事件是裁掉内容、带 `unsigned.redacted_because` 的那份；本服务器没有这个事件、或者它不在给出的房间里时为 `None`）。访问令牌只在内存里，日志里也没有：每次启动建一台新设备、换一个新令牌，管理接口答得上来以后把以前的设备都登出，所以数据库的旧副本里的令牌过了下一次启动就没有用；运行中被登出时，在另一台新设备上再登录一次 |
| `http.py` | 向别的服务发 HTTP：`TimedHttpSender(api, timeout_ms=…, max_bytes=…)` 给整个来回一个期限，给应答一个大小上限（`HttpTimeout`、`ResponseTooLarge`）。Synapse 会把每个请求的网址写进日志，所以网址里不能有个人信息。`directory` 用它问官方目录，`auth` 用它取 Google 和 Apple 的公钥 |
| `shared.py` | 几个请求同时要同一个结果时只做一次：`SharedCalls` 的 `await run(键, 调用)`，同一个键正在做时后来的等它的结果（或者错误），做完以后再来的重新做。不要用每个请求轮流拿的 `DeferredLock` 代替：等着的人发现结果已经有了、不再等就往下走时，Twisted 的锁一层套一层地叫醒下一个，一百多个就到了 Python 的递归上限，锁从此一直占着，之后的请求都没有应答 |
| `logs.py` | `log.config` 用的过滤器，写出日志之前换掉四样东西：本机以外的网络地址、推送失败的警告里的账号和推送标识、数据库的错误里引用的值（`DETAIL:`、`LINE 1:` 之后的部分）、Synapse 的几条警告里引用的请求内容（`QUOTING`，例如不是 JSON 的整个请求） |
| `migrations.py` | 数据表的升级脚本和迁移器，规则见下一节 |
| `tasks.py` | 定时任务只在负责后台任务的那个进程上运行，同一任务不会重叠；延时任务同名的后来者替换先前的 |
| `context.py` | `ModuleContext`：以上各部分合在一个对象里，交给每个子包 |
| `testing.py` | 单元测试用的假 `ModuleApi`（SQLite 内存库、手动推进的时钟，账号带注册时间和暂停状态）、假请求和假的管理接口（按路径给应答，自己处理设备、暂停、停用、限速覆盖，`add_media` 放进去的文件的查询、删除和隔离，以及 `events` 里的事件的上下文），可以手动屏蔽服务器和社群的 `FakePolicy`，各子包的测试都用它。运行时不会用到 |

`constants.py` 和 `error_codes.py` 由 `tools/gen_constants.py` 从 `contracts/` 生成，不手改。

## 子包

每个子包是 `usir_synapse/<子包>/__init__.py`，提供：

```python
OWNER = "wp2"


def setup(ctx: ModuleContext, config: Mapping[str, Any]) -> Any:
    """同步执行：定义可调数值、登记路由、注册 Synapse 回调和钩子。
    可以返回一个对象；它有 async start() 时，启动时调用它"""


async def start(ctx: ModuleContext) -> None:  # 可选，setup 没有返回带 start() 的对象时调用
    """升级脚本执行完、可调数值读好之后：启动定时任务等"""
```

`UsirModule.part(名字)` 取回 `setup` 返回的对象，测试里用。

子包之间不互相导入，只通过 `ctx` 里的钩子、房间类别和用量检查协作。测试放在 `tests/<子包名>/` 下，归对应子包的负责方。

服务账号由模块经模块接口注册，它的设备也由模块直接建立，不经过 Matrix 的登录接口，所以 `auth` 的登录检查拒绝它的任何登录。

## 注册和登录（`usir_synapse/auth/`）

App 登录分五步，接口见 `contracts/http/client-auth.yaml`：

1. `GET /_usir/client/v1/server_info`：开放注册的方式、能登录的方式、是否要邀请码、各方式的人机验证参数。
2. 注册时先 `POST /auth/challenge` 拿一道 Argon2id 的人机验证题，在手机上算出答案（算法和一个算好的例子在 `Challenge` 的说明里）。邮箱和手机验证码的每次发送也要答题。
3. 用选定的方式验证身份：
   - 邮箱验证码：`POST /auth/email/start` 附上地址、题的答案，新账号需要时附上邀请码，模块发出 6 位验证码（10 分钟内有效，最多试 5 次）；`POST /auth/email/verify` 交回会话编号和验证码。
   - 手机验证码：`POST /auth/phone/start` 和 `POST /auth/phone/verify`，和邮箱一样，号码只收 E.164 形式（`+8613800138000`），见下面的“手机验证码”。
   - 密钥身份：`POST /auth/key/challenge` 拿一次性的挑战，用当前密钥签名后 `POST /auth/key/verify`，注册时附上题的答案和邀请码。凭助记词恢复时带上 `login_only: true`：模块绝不注册，没有账号用过这把密钥时用掉挑战、答 404 `USIR_AUTH_KEY_NOT_REGISTERED`。
   - Google 和 Apple 账号（`oidc.py`）：`POST /auth/oidc/nonce` 拿服务器随机数，App 用它和服务器名算出 `nonce`（`contracts/formats/oidc-nonce.md`），带着它向 Google 或 Apple 取身份令牌，交给 `POST /auth/oidc/google` 或 `/auth/oidc/apple`。模块按提供方公布的公钥核对签名，再核对受众、期限和 `nonce`。
4. 邮箱和手机号的账号开了登录保护口令的，再核对口令（见下面的“登录保护口令”）。模块需要时建账号，记下一条放行（账号、模块选的设备 ID、过期时间），并向 Synapse 要一个一次性的登录令牌，返回 `LoginResult`。
5. App 用 Matrix 的标准接口登录：`{"type": "m.login.token", "token": …, "device_id": …}`。Synapse 在建设备之前调用 `check_login_for_spam`，模块只放行带着自己签发的令牌、并且有一条没用过的、设备 ID 相符的放行的登录，放行在同一个事务里用掉。其他一切登录（密码、别的登录类型、别处来的令牌、用过的放行、二次验证的凭证）都得到 403 `USIR_AUTH_LOGIN_NOT_ALLOWED`。

账号已有设备时，这次登录开始单设备接管：新设备每次报告进展（`/auth/takeover/progress`）把期限推到 10 分钟以后，完成（`/auth/takeover/complete`）时其他设备全部下线，过期时由每 30 秒一次的清理让新设备下线。后来的登录替换还没完成的接管。

登录检查放行之后 Synapse 才建设备，这中间的登出找不到它，设备随后建出来，就一直登录着。所以结束一台设备的每一处（接管完成或者过期、被后来的登录替换、设了登录保护口令、账号停用）都在同一个事务里把它记进 `usir_auth_logouts`，提交之后登出。之后才建出来的，Synapse 在把令牌交给 App 之前会调用模块的 `on_user_login`，记下的设备这时登出，记录留一天，账号已经停用就答 403，不给令牌；之后的一分钟里每次清理也再登出一遍，失败的一直试到成功（`logouts.py`）。登录检查用掉放行和开始接管也在一个事务里，接管的每一种结束各是一个事务，所以一次接管只会以一种方式结束一次。两次登录同时到达一个一台设备都没有的账号时，两台都直接登录，不算接管，到下一次接管完成，或者其中一台设登录保护口令时才下线。

开发登录（`usir_synapse_dev`）在 `auth` 加载时经 `registry.LOGIN_ISSUER` 拿放行，它的放行不限设备、不开始接管，原有的工具不带设备 ID 也能登录。

### 更换密钥（`rotation.py`）

密钥可能泄露时，App 在已登录的设备上换一把新密钥（`contracts/formats/identity.md`“更换密钥的做法”）：用当前密钥签出更换声明，用新密钥签出持有证明（证明里带着这份声明），`POST /auth/key/rotate` 提交持有证明。模块按“持有证明”的 7 步核对（`keys.check_rotation_proof`，对照 `contracts/testvectors/identity/rotation-proof.json` 全部通过），第 6 步（声明不是从现在的当前密钥出发，同一份或另一份更换已经被接受）答 409 `USIR_AUTH_KEY_ROTATION_CONFLICT`，其余各步答 400 `USIR_AUTH_KEY_ROTATION_INVALID`，消息末尾是样例的原因码。然后是模块自己的账：本服务器记录过的新密钥（任何账号的根密钥、当前密钥或者换掉的密钥，`known_key`）和不是密钥身份的账号也答 `USIR_AUTH_KEY_ROTATION_INVALID`，链上已经有 64 份声明的答 403 `USIR_AUTH_KEY_CHAIN_FULL`。每个账号的请求每 10 秒一次、一次最多 10 个。

接受在一个事务里：新密钥占下一个位置（旧密钥从此答 `USIR_AUTH_KEY_SUPERSEDED`），这个账号没用过的放行和二次验证（开始了的和已经拿到的凭证）删掉，提出更换的设备记到新的位置，再记一条标记。旧密钥在别的事务里领到的东西（放行、二次验证的凭证）都先占住这把密钥那一行（`keys.hold_current_txn`），所以要么先于更换写进去、被这个事务删掉，要么在更换之后、因为密钥已经不是当前的而被拒（`USIR_AUTH_KEY_SUPERSEDED`）。PostgreSQL 让两个事务里的一个等待并重试，SQLite 本来就一次只跑一个事务。

事务提交以后：每台不是用新密钥登录的设备都登出（放行用掉时模块记下设备用的是第几把密钥，`usir_auth_key_devices`），进行中的接管取消，除非它的新设备是用新密钥登录的；提出更换的设备留着。放行在更换之前用掉、Synapse 在第一遍之后才建出的设备，和上面一样在令牌交给 App 之前登出，标记为此留一天；清理任务一分钟后也再做一遍。第一遍失败时（比如 Synapse 正在重启）应答仍是 200，由这一遍补做。更换之后用新密钥登录的设备不受影响。同一份更换再提交一次答 `USIR_AUTH_KEY_ROTATION_CONFLICT`，App 这时用新密钥试着登录一次，能登录就说明已经换好了。日志只写“有一个密钥身份换了密钥”，没有账号、密钥和设备。

### 二次验证和注销（`reauth.py`、`deactivate.py`）

注销账号、移除设备、重置加密身份、更改或关掉登录保护口令之前，本人要用登录方式再验证一次，换一个凭证：10 分钟内有效，只能用一次，只对一个账号、一种用途有效。五种登录方式都能用；登录保护口令只用邮箱或手机号，那是它守着的方式。

1. `POST /auth/reauth/start`：写明用途（`matrix_uia`、`deactivate` 或 `login_guard`）和方式。邮箱和手机号要附上地址或号码和人机验证题的答案，发送限额与登录验证码合计；验证码发给任何给出的地址或号码，回答都一样，邮件和短信里写明这个验证码用来确认什么（注销账号，移除登录设备、重置加密身份，或更改、关闭登录保护口令）。注销时可以不写账号 ID，按邮箱或手机号找账号，官网的注销入口就这样用。密钥身份要写账号 ID，返回的 `reauth_id` 就是要签的挑战，按密钥登录的格式用当前密钥签名。
2. `POST /auth/reauth/verify`：交回验证码、签名或身份令牌，得到凭证和它所属的账号。邮箱或手机号不属于指定的账号或者没有账号时答 403 `USIR_AUTH_REAUTH_WRONG_ACCOUNT`。

用途 `matrix_uia`：模块向 Synapse 注册了自定义的验证类型 `org.usir.reauth`（字段 `credential` 和 `session`）。Synapse 在 `DELETE /devices/{id}`、`POST /delete_devices`、`POST /keys/device_signing/upload` 之前要求二次验证，401 里只列出这一种流程；App 用那次的 `session` 开始二次验证，再带着 `{"type": "org.usir.reauth", "session": …, "credential": …, "identifier": {"type": "m.id.user", "user": …}}` 重发请求。凭证只对那一次会话有效。拿凭证去 `/login` 会被登录检查拒绝，凭证也作废了。

用途 `deactivate`：`POST /auth/deactivate` 带上凭证，不需要登录出一台设备。先经钩子 `before_deactivate` 问其他子包，名下还有社群时 WP2 拒绝（409 `USIR_AUTH_OWNS_COMMUNITIES`），这时凭证不作废，转让或解散之后可以再调用。然后经管理接口让 Synapse 停用账号并抹去资料（`erase`）：所有设备下线，退出所有房间，资料（昵称、头像）清空，没在房间里的人看到它发过的消息是删去内容的；账号 ID 永远不能再注册。Synapse 先登出设备，隔几步才把账号标成停用，中间正好有一次登录就会留下一台设备，而且它的令牌照样能用；所以 Synapse 通知停用完成的时候（运营者停用的也通知），模块再登出这个账号的全部设备，之后一分钟里接着登出。最后模块删掉自己存的这个账号的东西：身份的哈希（这个邮箱可以重新注册一个新账号）、密钥（密钥身份的账号 ID 由密钥算出，所以永远不能再注册）、登录保护口令、接管、放行和二次验证。调用 Synapse 之前记下一条标记，做完才删；中途出错或进程退出留下的标记，由清理任务在 Synapse 显示账号已停用后补做，一天后仍未停用就丢掉。

Synapse 自带的 `POST /account/deactivate` 会跳过注销前的检查，模块用 `check_can_deactivate_user` 只放行管理接口的停用（模块自己和运营者用的就是它），其余答 403 `M_FORBIDDEN`。运营者停用的账号保留身份的哈希，同一个邮箱不能马上注册回来。本人注销时 Synapse 显示账号被暂停（封停的第一步）的，也保留身份的哈希，免得注销后用同一个邮箱注册一个不受暂停的新账号；这个标记在 Synapse 停用之后读（停用不清除它），所以注销过程中才暂停的也算，清理任务补做时同样判断。

### 登录保护口令（`login_guard.py`）

用邮箱或手机号登录的账号可以设一个口令。之后光有验证码不够：在新设备上登录、用验证码注销账号，都还要这个口令，号码被回收、被人补卡或者邮箱被人拿走以后，别人登录不了。密钥身份、Google 和 Apple 账号没有口令。

- `GET /auth/login_guard`：这个账号能不能设、设了没有、上一次输对之后错过几次。错过说明有人收得到验证码、只是不知道口令，App 在设置页告诉本人。
- `PUT /auth/login_guard`：设置或更改。第一个只要一台已登录的设备，号码已经不在手里的人也来得及；更改要带用途 `login_guard` 的二次验证凭证，验证码发到账号自己的邮箱或号码，在同一个事务里用掉。忘了口令、手边还有已登录的设备的人，也这样换一个。
- `DELETE /auth/login_guard`：关掉，同样要凭证，写在 JSON 请求体里。

`email/verify`、`phone/verify` 和用途 `deactivate` 的 `reauth/verify` 先核对验证码，再看口令（请求里的 `login_guard`）。没有带答 401 `USIR_AUTH_LOGIN_GUARD_REQUIRED`，不对答 401 `USIR_AUTH_LOGIN_GUARD_INVALID`，两种都不用掉验证码，也不算验证码错了一次；App 问到口令以后，把同一个请求带上它再发一次。用途 `matrix_uia` 和 `login_guard` 不问口令，它们确认的事本来就要一台已登录的设备。

口令按 NFKC 规范化、去掉两头的空白之后再比较，所以全角字母和键盘多打的空格没有影响，大小写有区别。新口令至少 8 个字符，不能只有一两种字符，不能是顺着键盘或数字打的、最常用的密码、账号自己的邮箱或号码（`weakness`），否则答 400 `M_WEAK_PASSWORD`。库里（`usir_auth_login_guards`）只存 Argon2id（19 MiB、2 轮），算在口令的带密钥哈希上，只拿到数据库的人没有东西可以试；以后调高参数时，下一次登录成功就换成新的。

每一次先按错的记下、再去比对，对了才清零，同时发很多次也不会多比。连错 4 次不用等，第 5 次起要等 1 分钟，之后每错一次加倍，最多 24 小时；等的时候对的口令也不看，应答里的 `retry_in_ms` 是还要等多久。拿着号码的人头一天半最多试 16 次，之后一天一次。30 天没有错的从头计。同一个客户端地址另外限 30 次，之后每小时 30 次。

设置和更改口令的那个事务还删掉账号没用过的放行和二次验证，结束进行中的接管，然后让账号的其他设备全部下线（没有成功时由清理任务补做）：之前光凭验证码得到的都不算了。所以旧手机上显示“另一台设备正在登录”而不是本人时，马上设一个口令就能拦下；两次登录同时到达一个没有设备的账号时，谁也看不到的另一台也一起下线。设口令的就是正在接管的新设备时，接管照常进行，旧设备留到接管完成。

忘了口令、手边又没有已登录的设备的人，由运营者核实是本人之后关掉：`usir-admin login-guard remove <账号 ID>`（`DELETE /_usir/admin/v1/accounts/{user_id}/login_guard`），记进治理日志。怎样核实见 `server/deploy/README.md` 的“有人忘了登录保护口令”。

### 邮箱、手机号和第三方账号只存带密钥的哈希

`identities.py`：模块按 `HMAC-SHA256(身份密钥, 标签 ‖ 方式 ‖ 值)` 找账号，不存邮箱、手机号和第三方账号标识的明文，也不登记成 Matrix 的第三方标识。邮箱先规范化：全部小写，域名换成 ASCII 形式，去掉域名末尾的一个点；带引号或非 ASCII 的本地部分直接拒绝。验证码也用同一把密钥取哈希后存放，所以拿到数据库也读不出还有效的验证码。身份密钥只在配置里，数据库里只存它的指纹：换了密钥启动时模块拒绝服务（`/_usir` 回 503），否则每个地址都会悄悄得到第二个账号。备份服务器时要连同身份密钥一起备份。

开始请求对有没有账号的地址回答完全一样，能不能新建账号（注册开关、邀请码、注册限速）在核对验证码时才判断，所以只有收得到验证码的人才知道这个地址在这台服务器上有没有账号。核对时被这些规则拒绝，验证码在有效期内仍然可用。

发送限额，全部只在内存里，目的地按哈希计数：同一个客户端地址 10 封，之后每小时 10 封（可调数值 `auth.code_sends_per_address_per_hour`，邮件和短信分开计）；同一个邮箱每分钟 1 封（`resend_after_ms`），10 封之后每天 10 封。超过时回 429 `USIR_AUTH_DELIVERY_LIMIT_EXCEEDED` 和 `retry_in_ms`。每次发送都要先答一道人机验证题。

邮件由模块自己的 SMTP 客户端（`mail.py`）发出，不用 `ModuleApi.send_mail`，因为 Synapse 会把每个收件人地址写进日志。发信失败只记异常的类型和 SMTP 状态码，因为 smtplib 的异常里带着收件人。没有人要验证码的服务器上，邮箱的密码过期了要等到有人登录不了才看得出来，所以每小时自己登录一次（定时任务 `auth_mail_check`）：连上、打招呼、登录就退出，不发信；半小时内刚成过的不试，失败了也还是一小时一次，因为有的服务商会把连着登录失败的账号锁住。邮件正文在 `auth/texts/`，中文和英文各一份，同一封邮件里两种语言都有，因为服务器不知道读信人用哪种语言。

### 手机验证码（`sms.py`）

号码只收 E.164 形式。`phonenumbers`（Synapse 本来就依赖它）核对号码在它所属国家的号码规划里存在、是手机号码（美国这样不区分手机和固定电话的国家也算），固定电话、增值号码和编出来的号码都答 400 `M_INVALID_PARAM`，不发短信，错误里不带号码。号码和邮箱一样只存带密钥的哈希。

短信经服务商发出。现在只有 `webhook` 一种：把 `{"to": "+86…", "text": "…"}` 以 JSON 发到一个地址，配了令牌就带 `Authorization: Bearer`，任何 2xx 都算服务商收下了。开发环境的替身就是这样收的，部署者也可以在任何服务商前面放一个小网关。能发大陆号码的服务商要等项目方选定并开好账号再写；大陆的服务商只发报备过的模板，签名（公司名或商标名，服务商自己加【】）也要报备，验证码模板只能有验证码一个变量，所以每条短信还带着它是哪个模板（`TEMPLATES`）和验证码本身，那样的适配器把模板名对到服务商的模板编号。要报备的文字列在验证报告 13 里。发送失败答 502 `USIR_AUTH_DELIVERY_FAILED`，日志只记 HTTP 状态或异常的类型。服务商答 400 或者 422 算这个号码发不了；答别的，或者连不上，算短信发不出去，连着三次就告诉运营者。

短信正文在 `auth/texts/code_sms.txt` 和 `reauth_sms.txt`：发往中国大陆、香港、澳门和台湾的号码只有中文一行，发往其他地方的再加一行英文。签名默认是“U社”，在 `【】` 里放在最前面。

发送限额，按检查的先后：

1. 同一个客户端地址每小时 10 条（和邮件分开计，可调）。
2. 同一个号码每分钟 1 条、每小时 5 条、每天 10 条。
3. 发往同一个国家或地区的每小时 60 条（可调），到了上限每小时记一条警告，写明国家。
4. 全天的总预算 200 条（按 UTC 计，可调），用完后停发，当天记一条错误日志，0 点（UTC）恢复；设为 0 就全部停发。预算按天计数存在数据库里（`usir_auth_sms_sent`，只有日期和条数，留 30 天），重启不清零。

前两项用的是共享的计数，所以只在要真的发出时才动后两项：被国家上限或预算拒绝的请求仍然算进地址和号码的次数。超过时都回 429 `USIR_AUTH_DELIVERY_LIMIT_EXCEEDED` 和 `retry_in_ms`。预算用完了，后台的“概况”页也写着，留了邮箱的运营者会收到信（见下面“给运营者的邮件”）。

| 可调数值 | 默认 | 作用 |
| --- | --- | --- |
| `auth.registration_<方式>` | 开 | 这种方式能否注册新账号，已有账号的登录不受影响 |
| `auth.invite_code_required` | 关 | 注册必须有邀请码 |
| `auth.pow_memory_kib`、`auth.pow_iterations` | 8192、1 | 每次尝试的 Argon2id 内存和轮数 |
| `auth.pow_difficulty_<方式>` | 5，密钥身份 8 | 答案的前导零位数，每加 1 工作量翻倍 |
| `auth.registrations_per_hour` | 5 | 同一个地址（IPv6 按 /64）每小时最多注册几个账号 |
| `auth.takeover_idle_minutes` | 10 | 接管中的新设备连续多久没有进展就下线 |
| `auth.code_sends_per_address_per_hour` | 10 | 同一个地址（IPv6 按 /64）每小时最多能让服务器发出的验证码条数，邮件和短信分开计 |
| `auth.sms_country_per_hour` | 60 | 发往同一个国家或地区的短信验证码每小时最多的条数 |
| `auth.sms_daily_budget` | 200 | 每天（UTC）最多发出的短信验证码条数，0 表示全部停发 |

数据表（`auth/migrations/`）：放行、接管、密钥身份的全部密钥（换掉的密钥连同引入它的更换声明）、各设备登录时用的是第几把密钥、最近一天的更换、最近一天里结束的设备（留着登出之后才建出来的）、一次性的挑战和随机数（只存散列）、邀请码、身份的哈希和验证码会话（只存哈希）、后台会话（只存散列，和签它的链接的是哪一把密钥，密钥只存指纹）、上一次结束全部后台会话的时间、二次验证和它的凭证（编号、凭证和 Matrix 会话编号都只存散列）、进行中的注销、每天发出的短信条数。这些表里没有客户端地址、邮箱和手机号。

配置（`UsirModule` 配置里的 `auth:`）：

```yaml
auth:
  login_token_lifetime_ms: 120000      # 登录令牌和放行的有效期，默认 2 分钟
  identity_key_path: /data/usir/identity.key   # 或 identity_key: <base64>，至少 32 字节
  admin_link_key_path: /data/usir/admin_link.key   # 或 admin_link_key: <base64>；不配就登录不了后台
  email:                               # 不配就没有邮箱登录
    smtp_host: smtp.example.org
    smtp_port: 587                     # 默认按 smtp_security：587、465 或 25
    smtp_security: starttls            # starttls（默认）、tls，或 none（只用于本机的中继和开发环境）
    smtp_user: codes@example.org       # 可选，要和口令一起配
    smtp_password_path: /run/secrets/smtp_password   # 或 smtp_password
    from: "U社 <codes@example.org>"
  sms:                                 # 不配就没有手机号登录
    provider: webhook
    url: https://sms-gateway.example/send
    token_path: /run/secrets/sms_token # 可选，或 token
    signature: U社                     # 可选，2 到 18 个字，不带空格和括号
```

配了 `email` 或 `sms` 就必须配身份密钥。`starttls` 和 `tls` 按系统的根证书核对邮件服务器的证书和名字。两把密钥都是至少 32 字节的随机数，写成 base64，例如 `python3 -c "import base64, secrets; print(base64.b64encode(secrets.token_bytes(32)).decode())"`；密钥文件只给 Synapse 的账号读。

### 后台的登录、邀请码和可调数值（`admin.py`、`admin_cli.py`）

接口见 `contracts/http/admin-auth.yaml`。后台没有口令：

1. 部署者在服务器上运行 `usir-admin -c /data/homeserver.yaml link --name ak`（也就是 `python -m usir_synapse.auth.admin_cli`，`-c` 和 Synapse 的一样可以写多次，不写时取 `SYNAPSE_CONFIG_PATH`），得到 `<public_baseurl>admin/#link=<令牌>`。令牌由后台链接密钥离线签出，不用连服务器，写明操作人（治理日志记下它），15 分钟内有效（`--minutes` 最多 1440），只能用一次，只对这台服务器有效。令牌在 `#` 后面，服务器和代理的日志都看不到它。
2. 后台网页取出令牌、从地址栏去掉，交给 `POST /_usir/admin/v1/session`，得到会话 Cookie `usir_admin_session`：随机 32 字节，HttpOnly、Secure、SameSite=Strict，只在 `/_usir/admin/` 下发送，8 小时，不续期。数据库里只存它的 SHA-256。`GET /session` 告诉网页谁登录着、到什么时候。`GET /sessions` 列出现在还有效的全部会话：名字、什么时候登录的、什么时候到期、是不是自己。
3. 之后的请求都带着 Cookie。写操作必须是 JSON，并且不能来自别的网站（`common/router.py`）；交换链接也一样，别的网站不能把浏览器登录进它挑的会话。只有交换失败才限速，正确的链接从不受限，所以限速挡不住部署者。限速按客户端地址计数，但标准的入口代理只在 `/_usir/client/v1/auth/` 和 `/_usir/public/` 下带客户端地址，所以它后面所有失败的交换共用一个限额。
4. 登录可能落到了别人手里时，`DELETE /sessions`（网页的概况页上是一个按钮，命令行是 `logout-operators`）结束全部会话，自己的也算，因为别人拿到的可能正是它。在那以前签发的链接一起作废：链接里签着签发的时间，数据库记着上一次结束是什么时候（`usir_auth_admin_links`），所以别人手里还没用过的链接也进不来。用户的登录不受影响。

每次登录和退出（记会话的编号，同一次的两条编号一样）、发放、撤销邀请码（记邀请码的第一组，不记整个）、修改可调数值（记键和新值）、替人关掉登录保护口令（记账号和备注）和结束全部会话（记除了自己还有几个）都连同操作人记进治理日志（经 `hooks.admin_action`，由 `governance` 写）。登录先记再给 Cookie：记不下来时答 500，刚建的会话删掉，谁也进不来。被拒的链接和自己到期的会话不记。命令行的每条命令也登录、退出一次，一样记。

没有配置后台链接密钥时，谁都登录不了后台，所有后台接口都答 401。换掉密钥，以前签发的链接就作废了，用它们登录的会话也一起结束：拿到旧密钥的人在换掉以前能给自己签链接、登录进来，换掉以后不该还留在里面。

命令行的其他命令替网页做同样的事，网页后台没做好时用它代替：

```sh
usir-admin -c /data/homeserver.yaml logout-operators             # 结束所有人的后台登录，作废以前签发的链接
usir-admin -c /data/homeserver.yaml invite create --max-uses 5 --days 7 --count 10
usir-admin -c /data/homeserver.yaml invite list
usir-admin -c /data/homeserver.yaml invite revoke K7QM-2XRA-9WEH
usir-admin -c /data/homeserver.yaml config get auth.invite_code_required
usir-admin -c /data/homeserver.yaml config set auth.invite_code_required=true auth.pow_difficulty_email=6
usir-admin -c /data/homeserver.yaml login-guard remove @someone:example.org --note 当面核实   # 替忘了登录保护口令的人关掉它
usir-admin -c /data/homeserver.yaml call GET /reports            # 任何后台接口，包括别的子包的
```

`test-email` 也不连服务器：它从配置里读邮件服务器，像发验证码那样寄一封信，给 `auth.operator_email`，或者写在后面的那个邮箱。没有寄成时说出停在哪一步，退出码是 1；没有邮件服务器、没有邮箱可寄的是 2。寄给谁写在终端上，不写进日志。

```sh
usir-admin -c /data/homeserver.yaml test-email
usir-admin -c /data/homeserver.yaml test-email someone@example.net
```

别的命令先用密钥给自己签一个链接（操作人默认是 `cli`，可用 `--name` 改），在本机监听（模块配置的 `admin_api_base_url`，或 `--url`）上换成会话，做完就退出登录，所以 Synapse 要在运行。`config set` 的值按 JSON 读（`true`、`8`、`0.5`、`"8"`），读不成 JSON 的当作字符串；几个值要么一起改好，要么都不改。`--json` 原样输出接口的应答。脚本不理会代理的环境变量，也不跟随重定向，会话不会离开本机。能读到后台链接密钥的人就能操作后台。

### 有没有新版本（`updates.py`）

项目方不知道谁装了服务器，所以服务器自己查（[ADR 0019](../../docs/adr/0019-newer-versions.md)）。配置了 `auth.updates` 时，模块每天从 `url` 读一次主干上的 `usir_synapse/release.json`，和自己包里的那一份比；请求不带服务器的任何信息，读不到就 6 小时后再试。

- 缺安全更新（最新的 `security` 比自己的 `release` 大）时，每天记一条警告；写了 `auth.operator_email` 的，每个安全更新给它发一封信，没有发出去的第二天再发。
- `GET /_usir/admin/v1/updates` 告诉后台自己是哪一版、最后一次查到是什么时候、有没有更新的（约定在 `admin-auth.yaml`）。
- 上一次的结果存在 `usir_auth_meta` 里，重启以后不重新查，也不重发信。

```yaml
      auth:
        updates:
          url: https://raw.githubusercontent.com/wmqfl861/usir/main/server/synapse-modules/usir_synapse/release.json
```

换了部署里固定的组件，或者修好了漏洞，就在同一个 PR 里加一版，做法见 [RELEASES.md](../deploy/RELEASES.md)。

### 给运营者的邮件（`mail.py`）

`auth.operator_email` 是运营者的邮箱，可以不写；写了就要有 `auth.email`，信从那里的邮件服务器发出。它和 `auth.updates` 互不相干，有一个就行。寄到那里的有五种，中文和英文都在同一封里：

- 缺安全更新，每个安全更新一封，见上一节。
- 有新的举报，每天最多一封，只写有几条、最早的一条是哪天收到的；“伤害未成年人”的写明有几条，不等到第二天，离上一封有 6 小时就发（需求 R10-11，`governance/letters.py`，[ADR 0007](../../docs/adr/0007-admin-console.md) 的第 14 条）。后台同时管着社群目录的，另写目录里几条在等。可调数值 `governance.report_emails` 设成 `false` 就不发。
- 磁盘快满了、几天没有做成备份、证书没有续上（需求 R10-11，`governance/condition.py`，[ADR 0007](../../docs/adr/0007-admin-console.md) 的第 17 条）。同一件事没有处理好的，每周再说一次。只有写明 `governance.watch_host` 的服务器才看，值是这台机器的入口代理有证书的域名，由安装脚本写；备份的时间由 `bin/backup` 记在 `usir_governance_meta` 里。可调数值 `governance.condition_emails` 设成 `false` 就不发，`governance.backup_days` 是几天算没有备份，0 是不看。
- 短信验证码连着三次发不出去，或者当天的条数用完了（同一个文件，第 18 条）。每台服务器都看。邮件发不出去的，信也寄不出去，所以只写在概况页、日志和自检里。

- 看看信寄不寄得到的一封：命令行的 `test-email` 寄，安装脚本在邮件的选项给了新的时候也寄（[ADR 0007](../../docs/adr/0007-admin-console.md) 的第 19 条）。

别的子包要写信给运营者，用公共部分的钩子：`await ctx.hooks.write_to_operator(标题, 正文)`，邮件服务器没有收下就报错。没有留邮箱时谁也不登记它，所以先看 `owners` 是不是空的。邮件不加密，标题和正文里都不能有账号、名字和内容。

```yaml
      auth:
        operator_email: operator@example.org
```

## 通话中继（`usir_synapse/relay/`）

`GET /_usir/client/v1/relay/credentials`（要登录）给出中继 coturn 的临时凭据，按 TURN REST 的约定：用户名是 `<到期的 Unix 秒数>:<标签>`，口令是 `base64(HMAC-SHA1(共享密钥, 用户名))`。coturn 以 `use-auth-secret` 和同一把 `static-auth-secret` 自己核对口令，到期时间只在分配时核对（凭据过期后，已经在转发的会话照样刷新、转发下去），模块碰不到经中继的数据。标签是随机的，每个账号每个 UTC 日一个，不是账号 ID，只有模块知道它属于谁（`usir_relay_labels`，保留到它那天和最后一次有流量的那天之后 3 天），按账号统计流量用它。每个账号 20 次之后每 30 秒一次。`server_info.relay` 写着有没有中继和经中继的单个文件上限。

```yaml
relay:
  turn_shared_secret_path: /data/usir/turn_secret   # 或 turn_shared_secret，和 coturn 的 static-auth-secret 相同，至少 16 个字符
  uris:                                             # 1 到 10 个
    - turn:turn.example.org:3478?transport=udp
    - turn:turn.example.org:3478?transport=tcp
    - turn:turn.example.org:443?transport=tcp
  traffic:                                          # 每天的流量上限，可以不配（见下）
    stats: {port: 6390, password_path: /run/usir/turn_stats_password}  # host 默认 127.0.0.1，user 默认 usir
    cli: {port: 5766, password_path: /run/usir/turn_cli_password}
```

两项都不配就没有中继：`server_info.relay.available` 为假，凭据接口答 404 `USIR_RELAY_UNAVAILABLE`。coturn 不写日志（它的会话日志带客户端地址），并且禁止转发到内网、本机和保留地址段，开发环境的 `server/deploy/dev/coturn/turnserver.conf` 是样板。

每天的流量上限（`traffic.py`，做法和实测见 ADR 0011）：coturn 把每个分配转发的字节发布到同一台机器上的 Valkey（它的 `redis-statsdb`），每个方向满 2048 个包一次、分配结束时一次；模块在一个自己的线程里订阅，按标签把手机和中继之间两个方向的字节加起来，每 10 秒按标签加到账号当天（UTC）的一行里（`usir_relay_usage`）。Valkey 的访问控制只让 coturn 发布流量报告、只让模块订阅它们，coturn 的状态键和状态消息带着手机的地址，写不进去，模块也读不到。账号当天达到上限后，凭据接口答 429 `USIR_RELAY_QUOTA_EXCEEDED`，`retry_in_ms` 到下一个 UTC 日；模块经 coturn 只在本机的命令行切断这个账号的会话（对每个标签 `psp :<标签>`，再逐个 `cs`），报告还在来时每 60 秒最多再切一次。账号被暂停或注销时也切断它的会话，注销还删掉它的标签和计数。连不上 Valkey 时每次多等一倍再连（最多 60 秒），日志只记一次、只记错误的类型；Synapse 重启期间的报告会丢，只会少算。不配 `traffic` 就不限流量（开发环境）。一键安装的服务器都配了，见 `server/deploy/README.md`。

| 可调数值 | 默认 | 作用 |
| --- | --- | --- |
| `relay.credential_ttl_minutes` | 60 | 凭据的有效期 |
| `relay.max_file_mib` | 200 | 经中继传送的单个文件的上限 |
| `relay.daily_mib` | 2048 | 每个账号每天经中继的流量上限（MiB），两个方向合计，按账号的等级缩放；0 不让用中继。配了 `traffic` 才执行 |

## 私聊的服务器端规则（`usir_synapse/dm/`）

只在 Synapse 的回调里执行，没有接口、数据表和配置项（配置写了什么就拒绝启动）。私聊模板（`template.py`）：建房请求只邀请一个别人，`preset` 不写或是 `private_chat`、`trusted_private_chat`，不公开、不要别名，`creation_content` 没有 `type`，`initial_state` 里有 Megolm 的 `m.room.encryption` 和 `org.usir.dm`（`v` 是正整数），没有成员事件、空间和社群的标记、第三方邀请，加入规则只能是 `invite`，历史不能是 `world_readable`。房间的类别按状态判断：没有 `type` 的建房事件、建房者不是服务账号、Megolm 加密、建房者写的 `org.usir.dm`，这样的房间不论在哪台服务器上建的都是私聊，`dm` 把这个判断登记进 `ctx.rooms`，保留期和文件额度随之按私聊处理。

两条规则（`rules.py`）：

- 房间（`rooms`）：普通账号只能建私聊模板的房间（`USIR_DM_TEMPLATE_REQUIRED`；Synapse 不问管理员，社群的房间由服务账号建；升级房间也问这里，所以普通账号不能升级房间）；本服务器的用户只加入私聊和社群的房间（`USIR_ROOM_NOT_ALLOWED`），别的服务器的房间在加入前不知道是什么，加入后马上查一次，不是两类的 35 秒后再查一次，仍然不是就退出（社群的状态可能晚到，WP2 对“不是社群”的结论在内存里留 30 秒）；别的服务器的邀请按它附带的状态判断（附带的状态没人核对过，加入后照样再查）；本服务器的用户不能往私聊里写破坏模板的状态。
- 两个账号（`two_person`）：私聊最多两个账号，任何成员身份都算，离开的也算；本服务器的用户不能邀请第三个账号（`USIR_DM_THIRD_ACCOUNT`），也不能作为第三个账号加入，加入前不知道的房间在加入后退出。已经有两个以上账号的房间（运营者放进去的）不再接受本服务器用户的邀请和加入，前两个账号也不行：状态里看不出是哪两个。别的服务器发来的邀请，本服务器知道这个房间时同样拒绝。

两条规则挡的是改造过的客户端，挡不住控制着服务器的运营者，官方 App 自己守着两个账号（R07-33）。发起私聊和再次邀请对方是私聊请求（`dm.request`），往私聊里发 `org.usir.dm.nudge` 是“叫对方上线”（`dm.nudge`，按对方计，只能发进私聊），都经 WP10 的用量检查计数（`governance.dm_requests_per_day` 默认 30、`governance.nudges_per_hour` 默认 3）；超过上限答 `USIR_DM_REQUEST_LIMIT_EXCEEDED`、`USIR_DM_NUDGE_LIMIT_EXCEEDED`，带 `retry_in_ms`：检查器给出的时间，没给时是整个计数窗口（一天、一小时）。频率限制总是生效，服务账号不受这些规则限制。日志不记账号、房间和内容。

私聊开始时重新问对方的设备（`common/devices.py`，总是生效）：邀请（发出的和收到的）和加入的那一刻，Synapse 记着的、对方那份设备名单不再当成最新的，App 接着来查时去问对方的服务器。两台服务器只在有共同的房间时互相告知新设备，而解散的社群的频道，每台服务器在自己知道解散以后 10 到 20 分钟删，停过机的可能晚几天才知道。有人在中间换了手机，先删的一方不再告知，后删的一方以为名单还是新的；这时开始的私聊会让旧名单一直留着，新手机解不开收到的消息（#542 的安全评审提出）。两个时刻都要问：发出邀请以后 App 就按名单加密请求里的附言，邀请和加入之间换的手机也没有人告知。自己发出的邀请在建立之前就标好，因为 Synapse 不等模块处理完自己的事件就回答 App；别的服务器的人邀请的第三个人不标，他的服务器没有签过，不然别人能一个邀请换一次查询。社群也这样做：别的服务器的人进社群的空间时重新问一次，这个社群在哪台服务器上都一样（`community/callbacks.py`）。反过来，本服务器的头一个用户进一个已经有很多人的社群时，不问里面的人：几千人要逐个问。所以留下一个已知的限制：在两台服务器删掉旧社群的频道之间换了手机、这时已经在新社群里的人，解不开后来的人在新频道里发的消息，直到自己发一条（Synapse 看到不认识的设备会重新问）。

开发包（`usir_synapse_dev`）带一个关掉两条规则的开关，`GET`、`PUT /_usir/client/v1/auth/dev/dm_rules`（`contracts/http/dev.yaml`），供对抗测试扮演恶意的运营者，或者需要任意房间的测试使用；开发环境默认关掉 `rooms`、打开 `two_person`，测试自己打开，结束时放回原值。配置里的 `address_limits: false` 关掉按客户端地址的限速（`common/ratelimit.py`），开发环境的宽松模式用它，因为本机来的请求都算同一个地址；按账号、按服务器和按收件人的限制照旧。同一个包里的 `POST /_usir/client/v1/auth/dev/delete_room` 把一个房间从这台服务器上删掉，供测试看手机怎样发现服务器删掉的房间，登录了的账号都能用。发布的镜像里没有开发包，规则全部生效，部署自检核对开关的路径答 404。

## 数据表和升级脚本

- 每个子包的脚本放在 `usir_synapse/<子包>/migrations/`，文件名是 `NNN_说明.sql`，从 001 起连续编号。合并之后的脚本不再修改，改动写成新脚本。
- 脚本里出现的表和索引都以 `usir_<子包>_` 开头。模块不写 Synapse 自己的表，需要时经 Synapse 的管理接口完成。三处例外，因为 Synapse 没有设置也没有接口能做：`common/visits.py` 删来访记录，`common/deletion.py` 删房间状态变化的记录，`retention/gaps.py` 在 Synapse 清除一个房间的旧消息以后，把“还缺哪些消息”写回原来的样子。
- 只允许 `CREATE TABLE`、`CREATE [UNIQUE] INDEX`、`ALTER TABLE`、`DROP TABLE`、`DROP INDEX`、`INSERT`、`UPDATE`、`DELETE`。SQL 要同时能在 PostgreSQL（部署）和 SQLite（单元测试）上运行，参数用 `?`。
- 语句以行末的 `;` 分隔，`;` 不出现在别处；`--` 开始注释。
- 启动时在主进程上把所有待执行的脚本放在一个事务里执行，各子包的版本记在 `usir_common_schema_versions`。数据库比代码新时停止启动，不支持降级。

`tests/common/test_migrations.py` 检查仓库里的每一个脚本。

## 日志

模块的日志不含消息内容、密钥、令牌、IP 地址、手机号和邮箱。Synapse 自己会记下每个请求的方法、路径和错误信息，所以这些数据只能放在请求体里，不能放进路径、查询参数或错误信息。Synapse 的访问日志（`synapse.access`）带客户端地址，正式部署的日志配置（`server/deploy/synapse/log.config`）把它关掉，Synapse 自己的日志从 WARNING 起记。

## 测试

- 单元测试（`tests/common/`、`tests/dev/` 等）用 `usir_synapse.common.testing` 里的假实现，全部同步完成，不需要网络和数据库。
- 集成测试（`tests/integration/`）在子进程里启动真实的 Synapse 1.167.1（SQLite），加载 `UsirModule`、开发登录模块和只供测试的 `probe_module`，经 HTTP 检查访问令牌、后台会话和来源检查、按地址限速、服务账号调用管理接口（包括查询、隔离、解除隔离和删除上传的文件，按编号读消息和撤回的消息）、服务账号连发超过 Synapse 限速的邀请、在同一个数据库上重启之后服务账号只剩一台换了令牌的设备、运营者让所有设备重新登录（`server/deploy/logout-all.sql`）之后旧令牌答 401 带 `soft_logout`、格式错误的请求体不进日志，以及回调拒绝请求时的应答与 `contracts/testvectors/errors/callback.json` 完全一致（这依赖 Synapse 没有写进文档的行为，升级 Synapse 时这个测试必须通过）。登录部分跑通密钥身份的注册、令牌登录、接管和完成接管，并确认别的设备 ID、不带设备 ID 和密码登录都被登录检查拒绝；更换密钥之后别的设备的访问令牌失效、接管取消、旧密钥领到还没用的登录令牌被拒、旧密钥答 `USIR_AUTH_KEY_SUPERSEDED`，新密钥登录同一个账号。二次验证部分跑通移除设备时 401 里只有 `org.usir.reauth`、凭证通过那一次会话、凭证去 `/login` 被拒，Synapse 自带的注销即使通过了二次验证也被拒，模块的注销不需要设备、注销后密钥身份不能再注册、被暂停的账号注销后 Synapse 的暂停标记还在，以及二次验证的邮件写明用途、它的验证码不能登录。
- `tests/governance/test_synapse_suspended.py` 也在真实的 Synapse 上跑，用的是配置基线：App 改东西用的每一个接口，Synapse 的和模块的，被暂停的账号来调用会怎样。升级 Synapse 或者给模块加接口以后，没有写进它的几张表的，测试不通过，要先想好该不该拦，再写进去。
- 配置基线（`tests/integration/test_baseline.py`）：Synapse 先读 `server/deploy/dev/synapse/baseline.yaml`，再读测试自己的配置（除 `rc_login` 外不设限速），审核人连续批准 10 个人进入有 30 个频道的社群（310 个邀请，再 310 次加入）没有一次 429，用时打印出来（`-s`）；第 11 条消息被模块拒绝，表情回应和删除也计数，状态事件不计，被拒的消息可以用同一个事务号重发，服务账号不计数；账号哪几天来过，写进去的随后就删掉。
- 从别的服务器取文件（`tests/integration/test_remote_files.py`）：真实的 Synapse，加一台只在本机上的“别的服务器”（TLS，自己签的证书），它发得慢、发到一半不动，或者没有新的下载接口。把等一个回答的时间改成 2 秒，每个账号能取的改成 5 MB，这样几秒钟就看得到：发得慢的取得完，不动的到时间就不再等，一个账号取完了自己的一份，别的账号照常。反过来由它来取文件（请求由它签名）、只读开头，这时它的别的请求照样马上有回答。
- `tests/auth/` 是 `auth` 的单元测试，`tests/auth/harness.py` 搭好带 `auth` 的假服务器和登录的帮手函数（`make_server(email=True)` 配好邮箱登录，邮件进 `RecordingMailer`），`tests/auth/smtp_sink.py` 是一个只在内存里收信的 SMTP 服务器，单元测试和集成测试都用它。集成测试经它跑通邮箱验证码的注册和登录，并确认地址和验证码没有进 Synapse 的日志和数据库。短信同样：`make_server(sms=True)` 的短信进 `RecordingSms`，`tests/auth/sms_sink.py` 是只在内存里收请求的 HTTP 服务器，集成测试经它跑通手机验证码的注册和登录、服务商出错时的 502，并确认号码、验证码和令牌没有进日志。后台部分在真实 Synapse 上跑通登录链接换会话、Cookie 的属性、链接不能用第二次、邀请码和可调数值的接口，以及命令行脚本的每个命令（`test_admin_command_line`，结束后没有留下会话）。
- 正式部署（`tests/deploy/`）：一键安装的自检脚本 `server/deploy/selfcheck.py` 的 STUN 和 TURN 报文，对照 RFC 5769 的样例（带长期凭据的 MESSAGE-INTEGRITY）；`server/deploy/` 里各文件的约束：镜像的 Synapse 版本与 `requirements-dev.txt` 一致、只装 `usir_synapse`，推送网关以外的服务都用宿主网络、镜像按摘要固定，PostgreSQL、Synapse 和中继的统计只听 127.0.0.1，443 端口怎样分给入口代理和中继，密钥只从文件读，入口代理和中继的隐私规则，日志不记请求，安装脚本写给中继和统计的密码；自检的流量一项对着 `tests/relay/fakes.py` 的替身和一个假中继跑。安装脚本本身要 Docker，测法见 `server/deploy/README.md`。
- 中继（`tests/relay/`）：`tests/relay/fakes.py` 是照 Valkey 9.2 和 coturn 4.19.2 实测写的替身，Valkey 按安装脚本的访问控制答（不带密码只能 `PING`，模块的用户只能订阅流量报告），coturn 的命令行有密码、`psp`、`cs` 和 `quit`，两个都在本机的线程里跑、记下模块发来的命令；`test_traffic.py` 对着它们测计数、上限、切断、重连和日志里没有标签和会话编号。
- `tests/contracts.py` 读 `contracts/http/` 里 WP1 的接口约定。登录、开发登录和中继的单元测试都经它的 `dispatch` 发请求：状态码、`USIR_` 错误码不在约定里，或者内容和 Schema 对不上，测试就失败。`tests/auth/test_contracts.py` 另外核对每条路由在约定里都有、谁能调用也写得一样，并给每个接口发没有登录的、太大的、不是 JSON 的和带 U+0000 的请求。
- 私聊（`tests/dm/`）：`tests/dm/fakes.py` 照 Synapse 1.167 的顺序调回调（先问全部垃圾检查回调、管理员跳过，事件建立前 `check_event_allowed`、之后 `on_new_event`；别的服务器的房间在本服务器的用户加入前不可知），假事件的 `unsigned` 不是 `Mapping`、内容不是 `dict`，和 Synapse 的 Rust 事件一样，另有一个测试直接用 Synapse 的事件类。`tests/integration/test_dm.py` 在真实的 Synapse 上跑通模板、两个账号、房间类别（经社群接口建的社群可以加入）、写状态的限制和两个频率上限。两台服务器之间的情形（别的服务器的邀请、加入后才知道的房间、恶意的服务器放行第三个账号）在开发环境里跑 `tests/e2e/wp1/dm_rules.py`。
- PostgreSQL 上的启动由开发环境的冒烟测试（`tools/dev/env.sh smoke`）覆盖。

<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# 社群目录服务

接口约定里的 C6，由项目方运营，归 WP10。接口见 [contracts/http/directory.yaml](../../contracts/http/directory.yaml)，和各台服务器怎样往来见[服务器之间的协议](../../docs/protocol/wp10-servers.md)。

目录是一个独立的小服务，用 Rust 写，数据放在 PostgreSQL。它只和服务器打交道：调用 `/v1` 的是各台服务器上的模块，App 的搜索经自己服务器的模块转发，目录看不到用户的账号和地址。已上架社群的举报也由举报人所在的服务器交给目录，进入目录的举报队列。

## 工作方式

1. 群主上架、修改上架资料或下架时，社群所在服务器的模块调用 `POST /v1/submit`，正文里只有服务器名、空间编号和一个口令（见下面“告诉群主为什么下架”）。服务器名只用小写（[account-id.md](../../contracts/formats/account-id.md)），带大写字母的一律不收。
2. 目录按 Matrix 的服务器发现规则找到这台服务器，拉取 `GET /_usir/public/v1/listing/{space_id}`，拿到社群名片和空间的建房事件。一个社群第一次拉取成功之前，先问 `GET /_usir/public/v1/version`，对方要显示运行着 U社 的模块并且有 `listing` 这项功能，否则拒收。显示了的回答记一天，其他回答记一小时，连不上的不记，跟着拉取的重试走。这个回答可以伪造，所以它只是兼容性的判断，真正的核对是下一步。
3. 核对建房事件：房间版本 12，类型是空间，按第 12 版的规则算出的哈希等于空间编号，建房者和附加的建房者都属于这台服务器。再核对名片：是这个社群的、格式合法、不是仅限邀请。核对不过的拒收，提交方收到 403 `USIR_DIRECTORY_REJECTED` 和原因。建房事件只用来核对，不保存。
4. 名称、简介和标签命中过滤关键词的，进入人工审核队列，不进索引。提交方得到的回答和正常收录一样，不透露关键词。
5. 收录后每天复查一次。返回 404 立即下架。连不上时改为每小时试一次，从第一次失败算起连续 7 天连不上就下架，之后每天再试，30 天内恢复的重新收录。

提交时目录当场拉取一次，最多等 `submit_wait_ms`，所以拉取的结果能直接回给提交方：202 的 `result` 是收下了（`taken`）、服务器说没有上架（`not_listed`）或者没有取到（`unreachable`），403 带着拒收的原因。超时的在后台拉完，同时当场拉取的也有上限，没有空位的由后台去拉，这两种的 202 里没有 `result`；拉回来已经晚了的（见下一段）也没有。提交方把回答留着，告诉社群的群主和那台服务器的运营者。

同一个社群可以同时在拉好几次，先开始的不一定先回来；拉的时候，运营者也可能正在处理它。所以每次拉取都有一个编号，越晚要拉的越大，条目里记着现在看到的是几号拉回来的：编号更小的再回来，就晚了，不算数。算数的，照条目这时的样子决定，不照开始拉的时候的。拉取还在路上时又有人提交，或者运营者恢复了它，那以后要再拉的一次不会因为这一次回来而推迟。

后台的拉取分两边，各有各的位置：收录过的社群的复查（`concurrency`），和新的提交（`pending_concurrency`）。复查里上次连不上的排在后面，新的提交里没试过的排在前面。一次拉取连同找服务器、问版本一共最多 `pull_timeout_ms`。所以有人提交一大批故意拖着不答的服务器，耽误不了每天的复查，也耽误不了别人的提交。

**告诉群主为什么下架。** 运营者下架一个社群时，可以写明违反了哪一条，再给群主写几句话。这些只给社群自己的服务器，由它交给群主；提交却谁都能替别人发。所以服务器提交时带一个口令 `ask`，上架的资料里写着它的 SHA-256（`ask_sha256`）。来提交的社群是运营者下架了的、又带着口令时，目录去那台服务器取一次上架的资料，对得上才在 403 里加上 `removal`，条目里记下它是什么时候听到的（`heard_ts`）。取来的只用这一次，别的都不看，也不存。当场拉取没有空位时不取，回答里就只有原因。口令怎样算、别的实现怎样做，见[协议文档](../../docs/protocol/wp10-servers.md)的第 4.7 节。

一台服务器答 429（问得太勤）时，它其余到期的社群改成每 2 秒拉一个，被挡回来的那几个照连不上处理，一小时后再试。目录停了一天，一台大服务器的社群会一起到期，它的模块每秒只答一个；不放慢的话，大部分每小时被挡回来一次，过了 7 天就误当成连不上而下架。

每个社群在库里的状态：

| 状态 | 含义 |
| --- | --- |
| `pending` | 已提交，还没拉取成功。服务器连不上时再试几次，仍然不行就忘掉 |
| `listed` | 在索引里 |
| `review` | 命中关键词，等运营者审核。运营者通过的是当时的内容：以后添了别的关键词，内容没变的照样收录着，内容再变要重新审核 |
| `delisted` | 服务器说没有上架（404），或者拿出了核对不过的资料 |
| `unreachable` | 连续 7 天连不上而下架，仍在复查 |
| `removed` | 运营者下架，恢复之前拒收它的提交；所在的服务器被拒收、又从名单上拿掉，它仍然是下架的 |
| `rejected_server` | 所在服务器在拒收名单上。从名单上拿掉以后重新拉取 |

### 举报

已上架社群的举报，举报人所在服务器的模块调用 `POST /v1/reports`，正文里只有这台服务器的名字、举报在它那里的编号和一次性的取件口令。举报人选择不转交时也一样。

1. 目录检查格式，当场答 202；拒收的服务器答 403，原因是 `server_rejected`。队列里已经有的举报答 202，不再去取；还在等的又来一次，换上新的口令。超过限额的答 429，见下面的“限额”。
2. 目录按服务器发现的规则找到这台服务器，取件：`POST /_usir/public/v1/reports/{report_id}/pickup`，口令放在请求体里，不进网址。安全限制和拉取上架资料一样，应答最多 `max_copy_bytes`，从找服务器到取完一共最多 `pickup_timeout_ms`。对方答 4xx（口令是假的、用过了或过期了）、连不上或答 5xx 的，丢弃这条通知。所以冒用别的服务器名义的通知取不到详情，被丢弃。
3. 逐个字段检查取到的详情：编号和来源服务器要和通知一致，对象必须是社群，只留约定里有的字段。消息的密钥（给目录的那份本来就没有）和别的字段一概不留。详情里从来没有举报人的账号。消息的内容是被举报的人写的，不因为它丢掉举报：超过约定的 262144 字节的、读不懂的（例如套得太深）只去掉内容；PostgreSQL 在 JSON 里存不了 U+0000，换成 U+FFFD。
4. 只留目录知道的社群的举报，也就是库里有这个社群，不论现在是什么状态。留下的举报进入举报队列，状态是 `open`，记下来源服务器和它那里的编号，同一条举报只留一次。

详情一次只拆一份，而且不整份拆成内存里的值：6 MB 的 JSON 可以写得让它占 570 MB。现在最多占 30 MB。

取件口令只在内存里，取件之后就没有了；进程重启时还没取的通知随之作废。日志里只有目录自己的举报编号、条数和固定的原因词，没有服务器名、口令和内容。项目方经管理接口查看和处理举报队列，见下面的“管理接口”。处理完的举报从处理完的时候算起保留 `resolved_keep_days` 天（默认 90 天），每小时清理一次；重新打开的举报不会被清理。

### 限额

请求里的服务器名谁都能写，写的是不是自己，当场看不出来。所以按服务器名计的限额不能是唯一的一道：不然谁都能替别的服务器把它用光，让它上不了架，也交不了举报。目录按调用方的地址给每个调用方一份，按服务器名的总数放得比一份大好几倍，只用来防止有人借目录去刷那台服务器。

| 项目 | 一个调用方 | 一个服务器名，所有调用方合计 | 全部 |
| --- | --- | --- | --- |
| 请求 | 每分钟 `requests_per_caller_per_minute` | | |
| 提交 | 每小时 `submit_per_caller_per_hour` | 每小时 `submit_per_server_per_hour`；等第一次拉取的最多 `pending_per_server` 个 | |
| 当场拉取 | 同时 `immediate_pulls_per_caller` | | 同时 `immediate_pulls` |
| 举报的通知 | 每天 `per_caller_per_day` | 每小时 `per_server_per_hour` | |
| 等着取件和正在取件的 | `waiting_per_caller` | | `waiting_max` |
| 留下的举报的大小 | 每天 `bytes_per_caller_per_day` | | |

- 一个 IPv4 地址算一个调用方。IPv6 按 /64 算，另外一个 /48 合起来只有四份（`CALLERS_PER_SITE`），因为 /48 很容易整段拿到，里面有 65536 个 /64。
- 举报的通知，只有排进队的才算数：没有位置的、队列里已经有的、重发的都不算，所以要重发的服务器不吃亏。大小取来才知道，所以最后一条可以超出，超出的部分以后补上。
- 超过的答 429，带 `retry_after_ms`。`unlimited_callers` 里的地址没有按调用方的这一份，只受服务器名和全部的限制：官方服务器的模块转发它所有用户的搜索，它的地址要写在这里（一键安装写的是 127.0.0.1，见“正式部署”）。
- 请求体要在 `body_timeout_ms` 之内到齐。`/health` 不限速，但是一秒里最多问一次数据库。
- 限额都在内存里，进程重启就重新算。

### 拒收的原因

403 `USIR_DIRECTORY_REJECTED` 的 `reason` 参数，举报只有第一种：

| `reason` | 含义 |
| --- | --- |
| `server_rejected` | 服务器在拒收名单上 |
| `removed` | 这个社群被运营者下架了。社群自己的服务器来问的，另有参数 `removal`：什么时候下架的，写给群主的理由和话 |
| `not_usir_server` | `GET /_usir/public/v1/version` 没有显示 U社 的模块和 `listing` 这项功能 |
| `creator_not_on_server` | 建房者或附加的建房者不属于提交的服务器 |
| `create_event_hash_mismatch` | 建房事件的哈希不等于空间编号 |
| `not_create_event`、`create_event_has_room_id`、`unsupported_room_version`、`not_a_space`、`create_event_not_canonical` | 拿到的不是房间版本 12 的空间的建房事件 |
| `card_for_other_community` | 名片上的服务器名或空间编号和提交的不一致 |
| `invite_only` | 仅限邀请的社群不能上架 |
| `card_invalid`、`listing_invalid`、`listing_invalid_json` | 名片或应答的格式不对；名片的文字里有 U+0000 也算，PostgreSQL 存不了 |

## 管理接口

`/admin/v1` 只给官方服务器的治理后台用。后台在浏览器里直接调用目录，凭官方服务器签发的身份断言（`Authorization: Bearer <断言>`），不用 Cookie。配置里没有 `[admin]` 一节时，管理接口一律答 401。

断言的格式见接口约定里的 `DirectoryAssertion`，目录按下面的顺序核对，任何一项不通过都答 401 `USIR_DIRECTORY_ASSERTION_INVALID`，日志里只记一个固定的原因词：

1. 令牌最长 2048 个字符，是严格的不带填充的 base64url，解出来按 [signing.md](../../contracts/formats/signing.md) 严格解析（不能有重复的键、小数和超出范围的整数，对象和数组最多嵌套 128 层），是一个 JSON 对象。
2. 字段正好是约定的 9 个，`v` 是 1，`ctx` 是 `usir:directory-assertion:v1`，`issuer` 和 `audience` 等于配置里的值，`session_id` 是 22 个 base64url 字符。
3. `key_id` 是配置里的一把密钥，签名按 signing.md 严格核对。
4. `issued_ts` 最多比目录的时钟快 60 秒，`expires_ts` 在将来，并且离 `issued_ts` 不超过 10 分钟。

配置里可以同时放两把公钥，更换断言密钥时用。官方服务器的模块配上 `directory_assertion_key_path` 以后，`python -m usir_synapse.governance.assertions <密钥文件>` 打出 `[admin.keys]` 要的那一行；`audience` 填模块配置里目录网址的主机名。

后台的浏览器按断言答复里的 `directory_url` 访问目录：模块选项 `governance.directory_console_url`，默认是模块配置里目录的 `url`，后台的内容安全策略只多放行它的来源。`origins` 写后台所在的来源，也就是官方服务器 `public_baseurl` 的协议、主机和端口。

跨域只对配置里的 `origins` 开放：只有这些来源能读到应答，预检答 204，允许 `GET`、`PUT`、`PATCH` 和 `Authorization`、`Content-Type` 两个请求头，预检的结果缓存 10 分钟，从不允许带 Cookie。`/v1` 不答跨域。

| 接口 | 作用 | 记下的动作 |
| --- | --- | --- |
| `GET /admin/v1/session` | 核对断言，把读到的断言答回去 | 不记 |
| `GET /admin/v1/listings`、`GET /admin/v1/review_queue` | 目录知道的社群，等待审核的社群；状态最近变过的在前，每页 50 条。前一个可以按状态筛选，也可以用 `find` 找：名称里有它的（不分大小写），或者服务器名、空间编号就是它的，下架的也找得到 | 不记 |
| `PATCH /admin/v1/listings/{server_name}/{space_id}` | `listed: false` 下架并拒收它的提交；`listed: true` 恢复下架的（重新拉取）或通过审核的（只对当前的内容）；可以带备注。下架的还可以带 `told`，是写给群主的理由和话，以后能改，空的就是收回；恢复以后就没有了 | `listing.remove`、`listing.restore`、`listing.approve`，只改了备注的是 `listing.note`，写给群主的变了另记一条 `listing.tell`。写了什么不记，在社群的条目里看 |
| `GET /admin/v1/waiting` | 等审核的社群、待处理的举报、其中理由是“伤害未成年人”的各有几条，最近的一条是什么时候来的。后台的概况页读它，不用把两个队列读一遍 | 不记 |
| `GET`、`PUT /admin/v1/rejected_servers` | 拒收名单，整份替换。写法和服务器自己的屏蔽名单一样：服务器名不带端口，管这台服务器的所有端口；`*.` 加域名，管这个域名下面的所有服务器名，不管域名自己。拒收的服务器，社群和举报都不收 | 增删的每一项：`rejected_server.add`、`rejected_server.remove` |
| `GET`、`PUT /admin/v1/keywords` | 过滤关键词，整份替换 | `keywords.set`，对象记条数 |
| `GET`、`PUT /admin/v1/categories` | 兴趣分类：读出和公开的 `/v1/categories` 一样的内容，但不带缓存头（后台读不了不答跨域的 `/v1`）；整份替换，版本加一 | 读出不记；替换记 `categories.set`，对象记新的版本 |
| `GET /admin/v1/reports` | 举报队列（可以按 `open`、`resolved` 和理由筛选），新的在前，附上社群现在的条目。每页最多 50 条，举报的详情加起来最多 2 MiB（至少一条），所以很大的举报不会让队列打不开 | 不记 |
| `GET /admin/v1/reports/{id}` | 队列里的一条举报 | 不记 |
| `PUT /admin/v1/reports/{id}` | 处理完或重新打开一条举报，可以带备注 | `report.resolve`、`report.reopen`，只改了备注的是 `report.note` |
| `GET /admin/v1/actions` | 记下的动作，最新的在前，每页 50 条；可以只列一次登录做的（`session_id`），或者只列对一样东西做的（`target`）。下一页接着上一页的最后一条往前读，中间新记的不会把它挤开 | 不记 |

备注替换原来的，请求里没有备注时保留原来的；只改备注不改变状态的时间。每次修改都记进 `admin_actions` 表：时间、断言里的 `session_id`、动作和对象（社群、拒收名单上的一项、举报编号、条数或版本），不记备注。修改和记录在同一个事务里，记不下来就不改。记录一直保留，没有接口能改或删。官方服务器把每个后台会话的第一份断言连同操作人记进它的治理日志，凭 `session_id` 就能对应到人：后台的“目录的操作记录”一页拿编号去问官方服务器，写出是谁，名字不经过目录。日志里只有动作的名字。管理接口的请求体最多 1 MiB，`/v1` 的最多 16 KiB。

## 拉取的安全限制

拉取的地址来自任何人都能提交的服务器名，所以目录不能被用来探测内网：

- 只连公网地址。DNS 解析的结果、SRV 指向的地址和 IP 字面量都先过滤，回环、内网、链路本地、组播、文档用、运营商 NAT、NAT64 里的内网地址等一律不连。过滤完就用这一次解析的结果去连，中间不再解析，所以名字先指到公网、再改指到内网也没有用。
- 拉取上架资料不跟随重定向。查 `.well-known` 时最多跟随 5 次，每一跳同样只连公网地址。
- 不走代理，只用 HTTP/1.1，连接和整个请求都有超时，应答超过 `max_response_bytes` 就中止。
- 例外只有一台：和目录装在同一台机器上的服务器。不是每台机器都连得到自己的公网地址（公网地址由云服务商转换的机器，要看服务商的网络），所以配置的 `[fetch.own_server]` 写明它的名字和走哪里（可以是内网地址）。只有问这个名字的请求走那里，固定用 HTTPS 和 443 端口，证书必须是这个名字的。提交社群的人改变不了它，别的名字解析到同一个地址也照样不连。
- 只有开发和测试能打开 `allow_private_addresses`，`static_hosts` 也只能和它一起用。

## 隐私

- 库里只有公开的名片、核对结果和运营者的决定，没有账号、没有地址。举报队列是例外：举报的证据里有被举报的消息和它们的发送者的账号。队列里从来没有举报人的账号，也没有消息的密钥和取件口令。
- 运营者的操作记录只有后台会话的不透明编号（断言里的 `session_id`），没有账号。断言、运营者的备注、写给群主的话、提交时带的口令和举报的内容都不写日志；口令也不存。
- 限速用调用方的地址，但地址只作为每次启动随机生成的密钥的 HMAC 输入，结果只在内存里，重启就没有了。地址不写日志。
- 默认的日志过滤只保留本服务的 info，第三方库只记警告，因为它们的调试日志会写出连接的地址。
- 数据库自己的日志也不能有内容。服务的语句都用绑定参数，语句里没有值，但是出错时 PostgreSQL 默认会在 DETAIL 和 CONTEXT 两行里写出值，比如已经存在的那个键、存不进 JSON 的那一段，被举报的消息就可能这样留下来。目录用的数据库要设 `log_error_verbosity = terse`，不写这两行，打开了 `log_statement` 时的参数也不写。写在 `postgresql.conf` 或启动参数（`-c log_error_verbosity=terse`）里，或者由超级用户执行 `ALTER ROLE <目录的账号> SET log_error_verbosity = 'terse'`，都行。服务启动时查一次这个设置，不是 `terse` 就写一条警告。
- 测试 `tests/privacy.rs` 跑完一轮上架、拒收、下架和断线之后，检查数据库和日志里没有账号 ID 和地址；再收一条举报，它的详情故意带着举报人的账号和一条消息的密钥，检查举报队列和日志里没有这两样和取件口令，日志里也没有举报的内容和说明；还检查服务认得出数据库的日志会不会写出值。

## 搜索

搜索用 `POST /v1/search`，搜索词放在请求体里，不进网址，因为代理和服务器都会把网址写进日志。

PostgreSQL 自带的功能就够用，不装扩展：每张名片拆成一组词元，存进带 GIN 索引的 `text[]`，查询要求包含全部查询词元。

- 文本先做 NFKC 规范化并转小写，全角字母和数字因此等同半角；再把繁体字换成对应的简体字，“桌遊”和“桌游”互相搜得到。名片本身不变，显示的是群主写的样子。
- 中日韩文字按单字和相邻两字建词元，查询按相邻两字匹配，“俱乐部”能找到“上海桌游俱乐部”。
- 其他文字按词建前 2 到 20 个字符的前缀，“scien”能找到“science”。
- 分类、标签和语言是带前缀的过滤词元，例如 `#c:games`、`#t:桌游`、`#l:zh`。
- 名称里包含查询词的排在前面，其余按成员数排序，成员数相同的较新的在前。

关键词过滤也先做同样的规范化，并且在去掉空格、标点和看不见的字符之后再比一次，“赌 博”和“賭博”也会命中“赌博”。

繁体和简体的对照表 [simplified.txt](src/chinese/simplified.txt) 取自 [OpenCC](https://github.com/BYVoid/OpenCC) 的字典，用 Apache-2.0 许可，[许可全文](src/chinese/LICENSE)放在旁边。只按单个字换，用词不同的（“滑鼠”和“鼠标”）不管；几个繁体字合成一个简体字的（“發”和“髮”都是“发”）不再区分，和写简体的人看到的一样。日文、韩文里的汉字也照这张表换，写进去和搜的时候一样，不影响搜索。

## 配置

配置是一个 TOML 文件，各项和默认值见 [config/example.toml](config/example.toml)。开发用的有两份：在开发环境旁边直接运行时用 [config/dev.toml](config/dev.toml)，作为开发环境里的容器运行时用 [config/dev-compose.toml](config/dev-compose.toml)。

| 环境变量 | 作用 |
| --- | --- |
| `USIR_DIRECTORY_CONFIG` | 配置文件的路径，也可以用 `--config` 指定，默认 `/etc/usir-directory/config.toml` |
| `USIR_DIRECTORY_DATABASE_URL` | 覆盖配置里的数据库地址，带密码的地址放这里，不写进文件 |
| `USIR_DIRECTORY_LOG` | 日志过滤，写法同 `RUST_LOG` |

数据表的迁移在启动时自动执行，脚本在 [migrations/](migrations/)，发布过的脚本不再修改，只追加新的。更新的版本迁移过的数据库，旧的版本不碰，写明原因就退出；要用回旧的版本，连数据库一起从升级前的备份恢复。

`usir-directory --health` 用同一份配置，向正在运行的服务的监听地址（`0.0.0.0` 换成本机回环）请求 `GET /health`，200 时退出码为 0，否则为 1。服务连得上数据库时才回 200。容器的健康检查用它，因为镜像里没有 shell 和 curl。

`usir-directory --probe <服务器名>` 照第一次拉取的做法去问一台服务器：找到它，再问它的版本，不碰数据库。它是显示了 `listing` 功能的 U社 服务器时退出码为 0；否则为 1，并写明是连不上（和为什么）还是答得不像 U社 服务器。装好以后用它确认目录连得到服务器，社群上不了架时用它找原因。

## 容器镜像

[Dockerfile](Dockerfile) 在仓库根目录构建，因为服务把 `core/usir-types` 里生成的错误码和常量编译进自己：

```sh
docker build -f server/directory/Dockerfile -t usir-directory .
docker run --read-only -v ./config.toml:/etc/usir-directory/config.toml:ro usir-directory
```

- 构建用和 [rust-toolchain.toml](rust-toolchain.toml) 同一版本的官方 Rust 镜像，版本对不上时构建直接失败。运行用 distroless 的 `cc-debian13:nonroot`，只有 glibc、libgcc 和 CA 证书，没有 shell 和包管理器，以 uid 65532 运行，不写磁盘，所以可以用只读的根文件系统。
- 两个基础镜像都按摘要固定。升级时查到新标签的摘要，把标签和摘要一起改掉，Rust 镜像随 `rust-toolchain.toml` 一起升级。
- [Dockerfile.dockerignore](Dockerfile.dockerignore) 只放进构建读的文件，`target/` 和仓库的其他部分都不进构建上下文。
- 监听 `8090` 端口（配置里写 `0.0.0.0:8090`），日志写到标准输出，不带颜色。

## 正式部署

官方的目录和官方服务器装在同一台机器上，由一键安装脚本装：`sudo usir-admin upgrade --directory-domain directory.example.org`。它编译这里的镜像，写好配置，带上单独的数据库、证书、备份和自检，见 [server/deploy/README.md](../deploy/README.md) 的“社群目录”一节；为什么这样装见 [ADR 0024](../../docs/adr/0024-official-directory.md)。配置的底稿是 [server/deploy/directory/directory.toml](../deploy/directory/directory.toml)，随服务器变的两节（`[fetch.own_server]` 和 `[admin]`）由脚本加在后面。

## 开发环境里的目录

开发环境里的目录用 [config/dev-compose.toml](config/dev-compose.toml)：数据库是容器 `directory-db`，直接从 `hs1:8008` 和 `hs2:8008` 拉取上架资料，不经过入口代理。`tools/dev/env.sh up` 在它后面加上 `[admin]` 一节再交给目录，管理接口只认 hs2 签的断言，见 [server/deploy/dev/README.md](../deploy/dev/README.md)；所以 `dev-compose.toml` 自己不写 `[admin]`。端到端的检查是 `tests/e2e/wp10/directory_admin.py`。

## 开发和测试

```sh
docker run -d --name usir-dir-pg -p 127.0.0.1:55432:5432 \
  -e POSTGRES_USER=directory -e POSTGRES_HOST_AUTH_METHOD=trust postgres:18-alpine
export USIR_DIRECTORY_TEST_DATABASE_URL=postgres://directory@127.0.0.1:55432/directory
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo deny --locked check
```

工具链固定在 [rust-toolchain.toml](rust-toolchain.toml)，与核心库同一个版本。[deny.toml](deny.toml) 规定依赖的许可、漏洞公告和来源：只用宽松许可，不用 OpenSSL 和 ring，TLS 统一走 rustls 加 aws-lc-rs。流水线是 `.github/workflows/directory.yml`，归集成值守。

集成测试每个用例新建一个数据库，用完删除，所以测试用的账号要有建库的权限。没有设置 `USIR_DIRECTORY_TEST_DATABASE_URL` 时集成测试直接失败，不会跳过。

- `tests/directory_loop.rs`：上架的闭环、别的服务器冒名提交、没有 U社 模块的服务器被拒收、404 和 7 天连不上（用手动时钟压缩时间）、问得太勤的服务器放慢了拉、关键词审核、运营者的下架和拒收名单、拉取还在路上时运营者的改动照样管用、请求校验、翻页和限速。
- `tests/order.rs`：同一个社群的几次拉取碰在一起，先开始的后到，不会把已经下架的放回来，也不会把重新上架的去掉；没有答复的那一次也不会；运营者这时通过、下架再恢复、拒收再放回、加了关键词，都照新的算；排着队的提交不会忘掉。
- `tests/random.rs`：两台服务器随机地上架、改、下架、连不上又恢复，回答有时隔很久才到，运营者随机地处理，时间随机地过去；每走一步，搜得到的、在等审核的和下次什么时候去拉，都和测试里一个简单的模型对照。种子是固定的；`USIR_DIRECTORY_SEEDS=100..200` 换别的。
- `tests/limits.rs`：没有哪个调用方能挡住别人。替别的服务器提交和发通知、占满当场拉取和取件的位置、一大批拖着不答的服务器、很大的举报、只发一半的请求体、一直问 `/health`，每一项都照限额做到头，再看另一台服务器的事办不办得成。
- `tests/fetch_safety.rs`：内网地址一次都不连，配置写明的同机服务器是唯一的例外，慢的、过大的和重定向的应答被中止。
- `tests/reports.rs`：已上架社群的举报进入队列，带着很长的消息和 U+0000 的也一样；冒用名义的通知和连不上的服务器被丢弃；同一条举报只取一次，新的通知换上能用的口令；口令不进网址；消息的密钥和举报人的账号不进队列；目录不认识的社群、私聊的举报、格式不对的详情被丢弃；拒收的服务器交不了举报，已经在等的也不收；通知的格式检查、等待数和每台服务器的上限；运行中的服务自己取件。
- `tests/admin.rs`：只有官方服务器签的、没过期的断言能用管理接口，别的密钥签的、过期的、发给别的目录的、别的服务器名义的和有效期太长的都被拒绝（每一项检查的单元测试在 `src/admin.rs`）；没有 `[admin]` 一节时全部拒绝；只有后台的来源能跨域读到应答；运营者下架、恢复、审核通过社群，整份替换拒收名单、关键词和分类，处理和重新打开举报，处理完的举报到期离开队列；每一步都记进操作记录，记不下来的不改，操作记录按登录、按对象都列得出来，翻页时新记的不会挤乱；按名称、服务器名和空间编号找得到社群，下架的也一样；拒收名单管所有端口和 `*.` 下面的名字；运营者下架的社群，所在的服务器被拒收又放回以后仍然是下架的；写给群主的理由和话，只有资料里写着口令的哈希的那台服务器听得到，改了、收回了、恢复了都跟着变；翻页，很大的举报一页少几条；举报按理由列得出来，“伤害未成年人”的另外数。
- `src/admin.rs` 的单元测试 `assertions_of_the_module_are_accepted`：目录接受官方服务器的模块签出的断言（`tests/fixtures/directory_assertion.json`，由同目录下的脚本用模块的代码生成，模块的测试检查它签出的还是这一份），到期后拒绝。
- `tests/privacy.rs`：库和日志里没有账号和地址，举报队列里没有举报人的账号、消息的密钥和取件口令；运营者处理举报和下架之后，日志里没有断言、会话编号、备注和写给群主的话，提交时带的口令不在日志里，也不在库里；服务认得出数据库的日志会不会写出值。
- `tests/migrations.rs`：旧版本的数据库升级以后，拒收名单不带端口，管到所有端口；队列里原有的举报也能按理由筛选；更新的版本迁移过的数据库，不启动。
- `tests/create_event_fixtures.rs`：建房事件的哈希算法和 Synapse 算出的房间编号一致。`tests/fixtures/create_events.json` 由同目录下的脚本用 Synapse 生成。

在开发环境旁边运行：`cargo run -- --config config/dev.toml`。

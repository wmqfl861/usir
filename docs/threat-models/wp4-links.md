# WP4 威胁模型：链接、二维码和它们的入口

- 负责方：wp4
- 范围：用户链接和社群链接、迁移二维码、第三方登录的回调，它们从哪个入口进入核心库，各入口能做什么；旧手机扫迁移二维码到连上新手机之前的检查，和连上以后两台手机怎样互相认出来（[wp4-migration.md](../protocol/wp4-migration.md)）。身份声明和核对的结论见 [wp4-identity.md](wp4-identity.md)，直连通道的握手和加密见 WP5 的 [wp5-session.md](../protocol/wp5-session.md)，迁移的内容见 [wp4-backup.md](wp4-backup.md)，登录和接管见 [WP1 的威胁模型](wp1-login.md)。
- 依据：C7 的 [links.md](../../contracts/formats/links.md)、[account-id.md](../../contracts/formats/account-id.md)、[oidc-nonce.md](../../contracts/formats/oidc-nonce.md)；C2 的 `usir_types::transport::local_address_allowed`；C3 的 `auth/oidc/*` 和 `takeover/status`（`contracts/http/client-auth.yaml`）；审核线程对 #181 的设计级评审和对后续修改的复核（一般 2），对 #601 的评审（重要 1、一般 3）
- 日期：2026-12-23

## 要保护的资产

| 编号 | 资产 | 为什么要紧 |
| --- | --- | --- |
| S1 | 核对的结论：当面扫码后标为已核对，标的是用户以为的那个人 | 点开的链接也算核对的话，不诚实的服务器自己造一个链接就能让用户“核对”它换上的主公钥；说不清核对的是谁的话，冒充的人能借真人的二维码给自己作保 |
| S2 | 迁移送出的全部内容：聊天记录、密钥、身份种子 | 一次就是全部，拿到就能以这个人的身份做任何事、读他所有的历史 |
| S3 | 新手机收下的存档和对方登记 | “私聊只有两个人”依赖这份登记，假的登记让别人插进私聊 |
| S4 | 第三方登录登进的是用户自己的账号；身份令牌里的邮箱 | 登进别人的账号，以后他能用自己的 Google 或 Apple 账号接管 |
| S5 | 隐私：谁点开了链接、他在哪台服务器上；链接里的账号和空间不让官网知道 | 自建的小服务器上，知道哪台服务器就差不多知道是谁 |
| S6 | 用户的手机：认不出的链接不让 App 打开危险的地址或协议 | 扫码和粘贴的内容来自任何人 |

## 参与方和信任边界

```text
别人的手机、网页、聊天消息 ──链接、二维码──> 用户的 App（平台层：系统链接、Auth Tab、intent；核心库：open_link 带入口）
官网的跳转页和回调页（前面有内容分发网络）──井号后面的内容只在浏览器本地──> App
用户的 App ──TLS──> 用户的服务器 ── 联邦 ──> 链接里写的服务器
新手机（显示迁移二维码，在局域网上等待）<──局域网，NKpsk0──── 旧手机（在迁移页面里扫码）
Google、Apple（经浏览器把回调交给官网的回调页或直接交给 App）
```

- App 和核心库：可信。核心库按链接和入口一起决定能做什么。
- 平台层（Android、iOS 的系统）：按登记的路径和包名把链接交给 App，可信；但 Android 上任何应用都能登记 `usir://`，也能向 App 发任何链接。
- 官网和内容分发网络：对链接的内容不可信，井号后面的内容只在浏览器本地读，不经过它们。
- 服务器：同 wp4-identity.md，对身份不可信，链接里写的服务器由写链接的人决定。
- 局域网：不可信，同一个网络里的人看得到、改得了流量。

## 攻击者和他们的能力

| 编号 | 攻击者 | 能做什么 | 假设做不到的 |
| --- | --- | --- | --- |
| A | 服务器运营者，包括链接里写的服务器 | 给出任意的资料和主公钥，造链接发给用户；记下哪台服务器来取了哪个账号或空间 | 伪造签名 |
| D | 拿到旧密钥的人（同 wp4-identity.md）；更换做到一半、交叉签名还没重置时，他也有主密钥的私钥 | 以链上的旧密钥签声明，配上对方真实的主公钥 | 拿到更换之后的种子 |
| B | 同一局域网里的攻击者：公共 Wi-Fi 的运营者，做 ARP 欺骗的人 | 看到、截住、篡改局域网上的连接，往新手机监听的端口发任何东西 | 破解 Noise 握手 |
| E | 其他用户 | 发任何链接和二维码（二维码的图片也算），用别人的名字和头像，写钓鱼的说辞 | — |
| F | 看得到屏幕的人：旁边的人、摄像头、截屏和录屏、被转发的截图 | 看到屏幕上的迁移二维码 | — |
| G | 同一部手机上的别的应用 | 登记 `usir://` 抢链接，向 App 发任何链接 | 冒充 App 的包名和签名，读 App 的数据 |
| H | 攻破官网或内容分发网络的人 | 改跳转页和回调页的脚本，读页面拿到的一切 | 改 App 的代码 |
| I | 能登录用户账号的人：骗到了邮箱验证码，或者进了邮箱 | 登录，让用户的手机显示“另一台设备正在登录”，发起接管 | 不经迁移拿到密钥和聊天记录（端到端加密还在） |

## 威胁、应对和测试

Rust 的测试在 `core/usir-security`（`src/links.rs` 的单元测试和 `tests/vectors.rs`，两台手机互相认的在 `src/provider/tests/migrating.rs` 和 `src/migration/` 的单元测试），Python 的复核在 `tools/tests/test_testvectors_wp4.py`，样例在 `contracts/testvectors/links/links.json`（下表只写样例的 `id`）。C1 的 `open_link` 带上了入口（`LinkEntry`），链接在哪个入口做什么由 `src/links/entry.rs` 的 `Site::step` 决定，测试在同一个文件里，加上 `app/test/host_core/security_test.dart` 的 `links do what belongs where they came in`；Mock 也按入口处理（`app/test/mock_core/mock_core_test.dart` 的 `a link does what belongs where it came in`，下表写“Mock”）。当面核对的比对，和从链接打开资料时的比对，在 `core/usir-ffi` 的 `src/contacts.rs`，测试在 `src/contacts/tests.rs`，从 App 的接口走到替身的服务器。迁移页面的扫码由 `core/usir-ffi` 的 `src/backup/migration.rs` 接到账号上，测试在 `src/backup/migration/tests.rs`，同样从 App 的接口走起；现问服务器谁在接管、搬完以后两台手机怎样，在 `core/usir-core` 的 `src/online/moving.rs`，测试在 `src/online/tests/moving.rs`。界面的部分由做那个页面的 WP7 或 WP8 测。

| 编号 | 威胁 | 攻击者 | 应对 | 测试 |
| --- | --- | --- | --- | --- |
| T1 | 点开的用户链接被当作核对：服务器造一个带它自己主公钥的链接发给用户 | A、E | 只有当面核对的扫码起核对的作用；别的入口只打开资料，不改变核对状态，主公钥和服务器给出的不一致时照样警告 | Rust `a_link_does_what_belongs_where_it_came_in`；Mock；警告：Rust `a_user_link_names_one_identity_of_one_account`，`core/usir-ffi` 的 `a_link_names_the_identity_that_the_servers_show_or_not`、`a_key_identity_proves_who_it_is` |
| T2 | 网页或别的应用向 App 发 `usir://m`，旧手机正停在迁移页面时尤其危险 | E、G | 只收迁移页面里的扫码；别的入口一律只提示，不连接，不进入迁移流程 | Rust `a_link_does_what_belongs_where_it_came_in`、`the_app_hears_why_it_cannot_move`；Mock；界面只提示去旧手机的迁移页面里扫：`app/test/shell/opened_links_test.dart`（“says why a link leads nowhere”）、`app/test/features/scan/scan_page_test.dart`（“says why a code leads nowhere, and goes on”） |
| T3 | 钓鱼：骗到登录验证的人发起接管，再发一张写着自己公网机器地址的迁移二维码（账号和设备号都是真的），说“扫码取消这次登录”（谷歌威胁情报小组 2025 年 2 月报告的 Signal 关联设备钓鱼是同一类） | I、E | 格式上排除未指定、环回、组播、广播、IPv6 链路本地和 IPv4 映射地址；旧手机只连同一网段的地址；扫码时现取 `takeover/status`，取不到就不迁移；连接前确认，写明要发送全部内容、对方必须是自己手里的另一台手机，并说没有人有理由让用户扫码来“取消登录”，先过 App 锁（没有设的用手机自己的解锁验证） | `migration-loopback-ipv4`、`migration-loopback-ipv4-other`、`migration-loopback-ipv6`、`migration-multicast-ipv4`、`migration-multicast-ipv6`、`migration-broadcast`、`migration-link-local-ipv6`、`migration-zero-ipv4`、`migration-zero-ipv6`、`migration-ipv4-mapped`、`migration-forbidden-after-good`；Rust `migration_codes_refuse_what_links_md_forbids`；WP5 的 `only_hosts_on_a_subnet_of_this_phone_are_dialed`、`a_phone_on_another_network_tries_nothing`；连接前的确认：`app/test/features/moving/send_page_test.dart`（“says what is at stake, and asks for the owner”，写明说是为了“取消登录”也一样）；现取接管状态，只认正在接管的那一台，取不到、对不上都不连：Rust `only_the_phone_that_takes_the_account_over_gets_it`、`the_app_hears_why_it_cannot_move` |
| T4 | 拍到二维码、又能在同一网络里截住连接的人冒充新手机，收下全部内容 | F、B | 二维码带新手机为这张二维码新生成的 X25519 公钥，握手用 NKpsk0，旧手机只和持有私钥的设备完成握手 | `migration-without-public-key`、`migration-zero-public-key`、`migration-short-public-key`、`migration-seven-segments`；WP5 的 `contracts/testvectors/p2p/handshake.json`（面对面的公钥不同时拒绝）、`every_part_of_the_invite_and_the_device_must_match` |
| T5 | 看到二维码的人冒充旧手机，往新手机里灌假的存档和假的对方登记；服务器配合时更容易：常规账号的新手机这时只有登录、没有任何密钥，设备属于谁只能问服务器，拍到二维码又在同一个网络里的人完成握手（他有公钥和一次性密钥），用服务器替他登记的设备签第一帧（审核线程对后续修改复核的一般 2） | F、B，加上 A | 一张二维码只接受一次握手；两台手机各签一份握手摘要，核对过之前新手机不读别的内容，10 秒内等不到就换一张二维码。密钥身份的由种子推导的当前密钥签，两边都有种子，不问服务器。常规账号的由设备密钥签，另外请用户把旧手机上的六位数字输到新手机上，新手机自己不显示，错三次就结束。冒充的人连上时，真的旧手机上没有数字，用户没有东西可输；问“两边一样吗”，用户会以为旧手机慢，点“一样”（#601 的评审，一般 3） | `migration/hello.json` 的 `read`；Rust `somebody_else_who_used_the_code_is_not_the_old_phone`、`a_device_of_the_account_is_not_enough`、`three_times_wrong_digits_end_it`、`a_hello_has_nothing_else_in_it`；WP5 的 `a_whole_message_that_fails_spends_the_invite`；Mock 的 `wrong digits or a dropped object move nothing`（`app/test/mock_core/mock_backup_test.dart`）；页面 `app/test/features/moving/migration_page_test.dart`（新手机上看不到数字；错三次，或者用户说旧手机上没有数字，都停下并提醒可能有人冒充） |
| T6 | 二维码长时间有效，被截屏、录屏或转发 | F | 每次显示都新生成公钥和一次性密钥，最多显示 2 分钟，离开页面即作废；页面不允许截屏和录屏；安全不靠这一条（T4） | Rust `an_old_code_is_no_good`、`stopping_on_either_phone_stops_both`、`a_state_does_not_show_its_secrets`；页面 `app/test/features/moving/migration_page_test.dart`（显示二维码时不许截屏和录屏，离开就停下，两台都停） |
| T7 | 同一网络里的人发错误的握手消息让二维码作废，或者重放旧手机的第一条消息让新手机接下没人能用的通道 | B | 只能捣乱：新手机换一张二维码；等不到签名的第一帧就当作失败。连着三张都被别人用掉就结束，告诉用户换一个网络 | WP5 的 `connections_without_a_whole_message_do_not_count`、`connections_from_outside_the_local_networks_are_turned_away`；Rust `somebody_else_who_used_the_code_is_not_the_old_phone` |
| T8 | 别的应用抢到回调链接，或者回调页被攻破，拿走身份令牌 | G、H | 令牌本身登录不了：C3 同时要求 `server_nonce`，它只在 App 手里，令牌里的 `nonce` 只是它的哈希；回调尽量不经过 `usir://` 和网页（Auth Tab，App 认领的 https 回调，写明包名的 intent 链接） | `oidc-nonce/nonce.json`；WP1 的服务器测试（`USIR_AUTH_OIDC_NONCE_MISMATCH`）；回到 App 的方式由 WP9 测 |
| T9 | 账号调包：看得到回调的一方用同一个 `nonce` 给自己的账号要一个令牌，换进回调交给 App，用户登进他的账号 | G、H | 同 T8 少给他看到回调的机会；提交之前显示令牌里的账号（Google 的邮箱）请用户确认；`new_account` 为真时明说这是新注册的账号 | `app/test/features/account/service_page_test.dart`（“goes no further with the account of somebody else”）；剩下的见 R3 |
| T10 | 别人发来的回调链接起作用，或者 `state` 不对的回调打断正在进行的登录 | E | 只在入口是点开的链接、有一次登录正在进行、`state` 相同时处理；`state` 不同直接忽略，登录照常等待 | `oidc-*` 的解析样例；入口：Rust `a_link_does_what_belongs_where_it_came_in`、Mock；没有登录在等的，界面不理会：`app/test/shell/opened_links_test.dart`（“says why a link leads nowhere”）；`state` 的核对，和只认第一个回答：`core/usir-core/src/login/service/tests.rs` 的 `only_the_first_answer_with_the_right_state_counts`，从点开的链接一直到登录：`core/usir-ffi/src/api/app.rs` 的 `the_answer_of_a_login_service_comes_with_a_link` |
| T11 | 回调页把参数漏出去：查询参数、Referer、缓存、日志、第三方资源 | H | 只从井号后面取参数，查询里的不转交；先去掉地址栏里的内容；严格的内容安全策略、`no-store`、`no-referrer`，不加载第三方资源 | WP10 的 `web/site/test/oidc.test.ts`、`web/site/test/rules.test.ts`，真浏览器里的 `tests/e2e/wp10/browser/site.mjs` |
| T12 | 打开链接就让自己的服务器去联系链接里的服务器，对方由此认出是谁点开的 | A、E | 通用扫码、点开的链接和粘贴进来的，服务器不是用户自己的时，先显示服务器名和编号，确认后才请求（C1 的 `LinkTarget` 里的 `ask_first`） | Rust `another_server_than_ones_own_is_asked_only_when_the_user_agrees`；界面由 WP7 和 WP8 测 |
| T13 | 认不出的链接：危险的协议，和官网域名只差几个字符的地址 | E | 只有 `http` 和 `https` 才提示打开，先显示完整地址、突出域名，确认后用浏览器打开；显示的和打开的是同一个地址，按浏览器的读法整理过，全是 ASCII：看着像官网的别的文字写成 `xn--`，能打乱顺序的字符写成百分号编码；别的协议一律不打开 | `other-domain`、`subdomain`、`user-info`、`full-width-scheme`；Rust `an_address_is_shown_as_the_browser_opens_it`；Mock；界面：`app/test/features/scan/scan_page_test.dart`（“opens a web address only when the user says so”）；消息里的地址由 WP8 测 |
| T14 | 同一台服务器的两种写法（大小写）绕过按字节的比较：迁移时“账号是自己的”、扫码时和服务器给的比对、签名和随机数里的服务器名 | E、C（wp4-identity.md） | 服务器名只认小写，账号 ID、签名、随机数和链接用同一条规则（`account_id::is_server_name`） | `user-upper-case-server-name`、`user-upper-case-ipv6-server`、`community-upper-case-server-name`、`migration-upper-case-server-name`；`identity/declarations.json` 的 `upper-case-server-name`；`oidc-nonce/reauth.json` 的 `refused`；Rust `server_names`、`only_server_names_the_app_may_sign`、`links_are_written_only_when_they_read_back` |
| T15 | 解析的宽严不一，官网和核心库对同一个链接给出不同的结果：首尾空白、按 UTF-8 还是按字符计长度、各种编码写法、段首的字节序标记（不少 UTF-8 解码器默认丢掉它） | E | 解析的顺序写死，首尾只去掉五种空白，长度按 UTF-8 计，解码不去掉任何字符（官网的 `TextDecoder` 设 `ignoreBOM`）；三套互相独立的读法对同一组样例 | `byte-order-mark`、`byte-order-mark-in-community-link`、`leading-space`、`trailing-newline`、`surrounding-tab-and-crlf`、`only-white-space`、`no-break-space`、`zero-width-space`、`too-long-in-utf8-only`、`longest-trimmed`；Rust `white_space_around_a_link_is_trimmed_and_nothing_else`；审核线程对 22 万个变形链接的差分测试 |
| T16 | 链接里的账号和空间被官网和内容分发网络看到，或者别的路径也被交给 App | H | 标识都在井号后面，跳转页不发出去；系统按整段路径交给 App，不按前缀 | `prefix-path`、`longer-path`、`trailing-slash`、`query-on-web-link` |
| T17 | 当面核对时，服务器摆出拿旧密钥签的、绑定对方真实主公钥的分叉声明，扫码的人把分叉链当作当面核对过的接受下来，从此本人的声明对他反而是分叉（#294 复核的重要 1） | A、D | 密钥身份的用户二维码带当前密钥，当面核对只接受 `current_key` 就是它的声明的链，旧密钥签不出这样的声明；更换做到一半、主密钥的私钥还在旧种子手里时也成立。声明另加主密钥的签名（#294 的后续 PR） | `user-key-identity-web`、`user-key-identity-rotated-app`、`user-key-identity-without-current-key`、`user-regular-with-current-key`、`user-key-identity-33-characters`；Rust `links_read_back`、`links_are_written_only_when_they_read_back`；替身和真实实现共用的 `the_fork_is_not_accepted_in_person`、`verifying_in_person_is_the_way_past_a_wrong_memory`；从 App 的接口扫一个当前密钥不对的二维码：`core/usir-ffi` 的 `a_key_identity_proves_who_it_is` |
| T18 | 隔着网络的“当面核对”：服务器或者冒充的人发来一张二维码的图片，说“扫这个核对我”，用户在当面核对的页面里从相册选它，服务器给常规账号换上的主公钥、“没有绑定”的密钥身份就都放行了；迁移的页面同样（#601 的评审，重要 1 乙） | A、E | 当面核对和迁移的页面只用相机，不提供相册；从图片里认出来的二维码按通用扫码处理，不改变核对状态，不进入迁移 | 通用扫码不起核对的作用：Rust `a_link_does_what_belongs_where_it_came_in`、Mock、`app/test/features/scan/scan_page_test.dart`（“goes on to the person whose code it is”，打开的是资料页）；各页面共用的扫码组件只有相机：`app/test/features/scan/code_scanner_test.dart`；当面核对的页面 `app/test/features/messages/verify_in_person_page_test.dart` 和迁移的页面 `app/test/features/moving/send_page_test.dart` 都用它；图片走 `LinkEntry.scan` 由 WP8 测 |
| T19 | 借真人的二维码给冒充的人作保：冒充 Alice 的人和用户私聊，用户从这个私聊里点当面核对，扫了真的 Alice 的二维码，App 说“已当面核对 Alice”（#601 的评审，重要 1 甲） | E | `InPersonScan` 带上用户从谁的页面进来；扫到别的账号时谁也不标，结果是 `AnotherAccount`，App 说面前的人用的是另一个账号，请用户当面问刚才那个是不是他的；不是从谁的页面进来的，除了名字还显示账号 ID | Mock 的 `the code of another account verifies nobody`；`core/usir-ffi` 的 `a_scan_in_person_says_who_somebody_is`（扫到别的账号、自己的二维码，或者那段私聊已经没有了，都谁也不标）；界面 `app/test/features/messages/verify_in_person_page_test.dart` |
| T20 | 夹在中间的人两头都连着，把一边签的第一帧转给另一边，或者原样送回去 | B、F | 签的是这条通道的握手摘要，还写明签的是旧手机还是新手机；两条通道的摘要不同。常规账号的六位数字也由握手摘要算出来 | `migration/hello.json` 的 `other-channel`、`same-role`、`changed-after-signing`；`migration/digits.json` 的 `other-channel`；Rust `a_hello_is_for_one_channel_and_one_side_of_it`、`the_digits_depend_on_everything` |
| T21 | 冒充旧手机的人（服务器配合他）挑自己的随机数，试出一组数字，正好是用户会输的那六位，例如真的旧手机上一次显示、还留在屏幕上的 | F、B，加上 A | 旧手机先在签过名的第一帧里承诺自己的随机数，再看到新手机的；新手机核对承诺。剩下的是猜，一次百万分之一，三次就结束 | `migration/digits.json`；Rust `a_device_of_the_account_is_not_enough`、`the_old_phone_tells_its_number_last` |
| T22 | 骗用户在旧手机的迁移页面里扫别人屏幕上的二维码，服务器配合着说那台设备正在接管（R1） | I、A | 密钥身份：新手机要签出种子推导的当前密钥的签名，旧手机核对过才发第一个字节，服务器帮不上忙。常规账号只核对得到那台设备的密钥，见 R1 | Rust `the_old_phone_gives_nothing_to_another_phone`、`a_regular_account_knows_its_devices_from_the_server` |
| T23 | 认出来以后，传过来的是别的账号的内容，或者传到一半断了、停了，两台手机都以为对方在用，消息没有人收、没有人发 | — | 新手机对正文照样判断来历，不是本人的一样都不要。旧手机停下自己的同步和私聊引擎之后，没有等到“全部收好了”就照常继续；重新再来只补缺的。等到了，就继续停着，直到新手机有了账号；它不时问服务器，新手机不要账号了就照常继续。新手机一直没有做完接管的，用户在旧手机上把那一台退出登录就行，停着的时候也做得到；服务器要是连这个也不认，关掉 App 再打开就照常用 | Rust `only_a_backup_of_the_account_is_taken`、`a_break_in_the_middle_leaves_the_rest_for_the_next_time`、`stopping_on_either_phone_stops_both`、`the_reason_of_the_other_phone_gets_through`、`an_old_phone_that_does_not_stop_sends_nothing`、`the_new_phone_goes_on_for_the_old_one`、`the_old_phone_goes_on_when_the_new_one_does_not_get_the_account`、`the_old_phone_looks_twice_in_a_row`、`what_breaks_off_begins_anew` |
| T24 | 新手机先说出自己已经有哪些图片和文件（`have`）：冒充旧手机的人从中看出它有哪些消息；冒充新手机的人报上来一大堆，把旧手机的内存占满 | B、F | 认出旧手机以后才说（密钥身份：`hello` 核对过；常规账号：数字也对了），说的是散列，不是消息的编号。旧手机最多收 1,000,000 个，多了就停下，也只在 `ready` 之前收；自己没有的不管它。新手机说有、其实没有的，只亏了它自己：消息照样都传，“全部收好了”里的数是它自己数的 | `migration/frames.json` 的 `have-nothing`、`have-half-a-name`，`migration/files.json`；Rust `the_new_phone_names_every_file_that_it_has`、`the_old_phone_leaves_out_what_it_is_told`、`what_the_new_phone_has_does_not_come_again` |

## 接受的剩余风险

- R1 只剩常规账号：和用户在同一个网络里、又能让他在迁移页面里扫自己的二维码并通过确认的人，能收下全部内容。他还得先能登录用户的账号（攻击者 I），二维码里的设备才会是正在接管的设备；服务器配合时这一条也不需要，`takeover/status` 是服务器答的（攻击者 A）。六位数字帮不上忙：它们让新手机认旧手机，他的手机不问数字也能说“可以发了”。确认页写明对方必须是用户自己手里的另一台手机。密钥身份的旧手机只发给有种子的手机（T22）。
- R2 拍照挡不住。服务器诚实时，拍到二维码的人只能捣乱（T7），冒充不了任何一方（T4、T5）。服务器配合时，密钥身份靠种子，他仍然冒充不了；常规账号靠用户输进新手机的六位数字，剩下的是猜数字（一次迁移三次机会），以及有人用别的办法让用户输了他给的数字。
- R3 看得到回调的一方（T9）仍然能调包账号。Google 有邮箱可以给用户看；Apple 的网页流程不要邮箱，令牌里没有可以显示的账号，靠 `new_account` 的提示和登录后的账号资料让用户发觉。Android 上没有 Auth Tab、浏览器又不支持 intent 链接时，回调走裸的 `usir://oidc`，别的应用可能先拿到它。
- R4 回调被截走时，泄露的是 Google 令牌里的邮箱（T8）。
- R5 用户自己的服务器看得到他打开了哪些链接里的账号和空间，所以联系服务器之前的确认只针对别的服务器（服务器对可用性可信，它本来就看得到这些请求）。
- R6 服务器名带大写字母的其他 Matrix 服务器的账号没有用户链接（T14 的代价）。
- R7 相机分不出屏幕上是对方的 App 还是一张图片：用户在另一台设备上打开别人发来的图片，再用当面核对的页面去扫，照样算当面核对（T18）。页面写明要对方当着面打开自己的二维码。

## 以后补进来的部分

- 当面扫码对不上时，警告不只在当时的页面上：核心库记着扫到的是什么，直到再扫一次对上，或者用户确认（[wp4-identity.md](wp4-identity.md) 的 T45、R22）。

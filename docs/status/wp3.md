# WP3 客户端核心底座

- 阶段：第一阶段（到 G1）
- 更新时间：2027-01-02

## 做到哪一步

断网时关掉 App 再打开，不再说“聊天记录正在被占用”（PR #1768，[ADR 0028](../adr/0028-sync-loop.md) 第 5 条，WP9 在安卓 7 的模拟器上抓到的）。关掉的那一刻要是正好有一次同步，回答来了一半、网络断了，前一个 App 就一直等剩下的那一半，最长半分钟，这段时间里打不开。

- 现在关掉、一切停下、没有网络、换网络时，只来了一半的马上不等了，下一次再问同样的。用户只是离开一下的，还是让它来完：慢的网络上不用从头下载。
- 回答全都到了以后 SDK 要存它，不能丢。SDK 存完还要问服务器别的，那几个请求也可能卡住，所以关掉以后最多再等 8 秒。
- 发给这台手机的消息（私聊的请求、撤回、换了密钥的通知）只拆得开一次。以前等 SDK 问完别的才记下，这中间 App 被关掉或者被系统结束，就丢了；现在一拆开就记。
- 真的客户端上，一条测试在一次同步的每一步都打断一次，每条消息都恰好来一遍。故意改坏十二处，每一处都有测试不过。

换手机那几天别人在加密频道里写的，新手机过几分钟自己就读得出来（PR #1745，[ADR 0041](../adr/0041-room-keys-that-a-phone-asks-for.md)，[#1634](https://github.com/wmqfl861/usir/issues/1634)）。以前永远读不出来：写的人的手机把密钥给了旧手机，或者谁也没有给到，因为新手机还没有输恢复口令。

- 写的手机记下一把密钥是给哪些账号的，连同他们当时的加密身份，留 30 天。读不出来的手机过两分钟去问，核对过才给。在 `core/usir-matrix/src/given_keys.rs` 和 `missing_keys.rs`。
- 服务器编出来的设备、没有恢复口令的登录、后来才进来的、已经离开的，都要不到。假的和真的服务器上跑同两条测试（`core/usir-testkit/src/matrix/conformance/asked_keys.rs`）；故意改坏真实客户端的七处，每一处都有测试不过。
- 还差刚批准进来的人头一两秒：写的人那时还不知道有这个人。

写备份文件、搬到新手机时，房间密钥一个房间一个房间地读（PR #1703）。以前一次全部读进内存，20 万把多占约 940 MB，手机多半会把 App 结束掉。

| 一共 | 以前多占 | 现在多占 |
| --- | --- | --- |
| 2 万把，100 个房间 | 99 MB | 9 MB |
| 20 万把，1,000 个房间 | 936 MB | 9 MB |
| 2 万把，2 个房间 | 97 MB | 57 MB |

- 和一共有多少把无关，只看最大的那个房间；花的时间一样（开发机，调试版，各量一次）。
- matrix-sdk 的加密库能按房间取，房间却只存了哈希，列不出有哪些。所以存房间密钥的时候，同一个库里另外记一份有哪些房间（`core/usir-matrix/src/key_rooms.rs`）。开始记以前就有的，第一次导出时照旧一次读完，顺便补记。
- 手机边读边给，中途可能读不出来，所以 C2 的 `export_room_keys` 每一项都是 `Result`；接着读就从停下的地方继续。
- 测试：真的 SDK 加密库读到一半关上、再打开（`core/usir-matrix/src/stores.rs`），以前的库，退出了的房间和再下一台手机（假的和真的服务器上跑同一条，`the_room_keys_of_every_room_go_along`），备份文件写到一半读不出来（`core/usir-security`）。

断网时写的频道消息，先听完最新消息再发（PR #1703，[ADR 0033](../adr/0033-messages-of-channels.md) 第 19 条）。以前打开 App 就马上发，手机还没听说这段时间里谁进了社群、谁换了手机，他们拿不到密钥，一直读不出来（在真的 Synapse 上试过）。现在等第一次同步，最多 10 秒。测试是 `core/usir-core/src/online/tests/channels.rs` 的 `whoever_has_come_meanwhile_reads_what_waited`。

自己发的一条，手机还没有听到它排第几就被删掉了的，不再把别人更早的消息挤到后面（PR #1703，ADR 0033 第 21 条）。每晚的随机测试那一条换新种子查出来的：重新登录以后往前翻，手机把它所在的位置当成服务器说过的，以为前面什么也不缺。测试是 `core/usir-core/src/channels/tests/sending/places.rs` 的 `a_deleted_message_does_not_hide_what_is_missing` 和 `cuts.rs` 的 `a_deleted_message_says_nothing_about_what_came_late`。

苹果手机上回到 App，刚问过服务器的不再问一遍（PR #1680，[ADR 0028](../adr/0028-sync-loop.md) 第 14 条）。离开 App 15 秒以后系统就要冻住它，回来时各模块重新做起来，以前每次都把资料、账号的状态、服务器的说明、密钥的设置全部重问一遍，安卓不会。

- 在真的服务器上量（一个普通账号，有一个社群和一个私聊）：以前每回来一次多问 8 次，现在多问 1 次。剩下的一次是私聊引擎查自己的推送规则，后来这一次也不问了：先看同步带来的那一份，一样就够了。
- 隔多久再问，以前有几处看手机的日期，用户把日期调回去就很久不问；现在都照手机开着多久算。
- 代码在 `core/usir-core/src/online/pace.rs` 的 `Rounds`，测试在 `core/usir-core/src/online/tests/returns.rs`：没有到时候的不问，到了的（日期改过也一样）都问，离开前刚做的和离开时发生的不漏掉。

频道里被管理员删掉的消息，不会因为又发了一次而再显示出来（PR #1665，WP0 用几万段随机的经过找到的）。要同时碰上：发出去没有等到回答，管理员马上把它删了，手机听说的时候他已经不是管理员，服务器又不肯收第二次，用户点了“再发一次”。以前点了以后，手机把“他说删了它”忘掉了。做法见 [ADR 0033](../adr/0033-messages-of-channels.md) 第 31 条，测试：`core/usir-core/src/channels/tests/sending/recalls.rs` 的 `an_admin_can_delete_what_had_no_answer`。随机的那一条（`sending/random.rs`）从环境变量 `WALK_FROM`、`WALKS` 拿种子，可以每晚换新的走；WP0 找到的五段都过了，另走了三万段新的，没有不过的。

手机上 SDK 的数据库坏了，App 自己换一份新的接着用（PR #1663，[ADR 0026](../adr/0026-account-on-the-phone.md) 第 13 条）。以前坏了一页，要么打开 App 就请用户重新登录，要么每次同步都失败，一直写着“正在连接”，再也收不到消息。四个数据库里有三个只装着同步带来的东西：App 删掉它们，从头同步，设备和密钥还是原来的，用户什么也不用做。只有加密库坏了，才请用户重新登录。

- 把数据库的每一页各写成零一次（状态库隔一页试一页），看 App 用不用得下去：那三个试了 547 页，342 页用不下去，现在都自己换好，从头同步；加密库 45 页里有 24 页，照旧要重新登录。
- 换的是 `core/usir-matrix/src/mend.rs`，什么时候换在 `core/usir-core/src/account/mending.rs` 和 `account/device.rs`。测试：真的 SDK 数据库坏了一页（`core/usir-matrix/tests/requests.rs` 的 `a_device_goes_on_without_its_damaged_stores`），整个 App 正聊着天时坏了（`core/usir-core/src/online/tests/mending.rs`），换过以后认得对方的新手机，假的和真的服务器上跑同一条（`a_mended_device_goes_on`）。
- 还差什么写在 ADR 0026 的“剩下的缺口”。

存档坏了几页，用户可以修复了（PR #1633，[ADR 0014](../adr/0014-local-archive.md) 第 10 条）。手机的存储会坏，以前坏了一页，轻的是一个会话读不出来，重的是整个存档打不开，只能从头再来。现在 App 读到坏的地方就说，用户点“修复聊天记录”：读得出的抄进一份新文件，抄完整了才换上，说清楚丢了几条消息、设置要不要看一眼。登录照旧；模块自己记的东西丢了时，才要重新登录一次。

- 存档：`core/usir-store/src/archive/repair.rs`，不经过 SQLite，一页一页自己读。测试把每一页各弄坏一次，也随机弄坏，丢的只是坏页上的：`core/usir-store/tests/repair.rs` 的 `each_damaged_page_loses_only_what_stood_on_it`、`whatever_is_lost_the_rest_is_as_it_was`；中途 App 没了的 `the_app_may_end_at_any_moment`。
- 账号和整个 App：`core/usir-core/src/account/repair.rs`、`online/repairing.rs`。整理的时候别的都停下，App 看到的会话状态不变。测试：小账号的存档有 20 页，每一页各弄坏一次，账号都接着用（`account/repair/tests.rs` 的 `whatever_page_is_lost_the_account_goes_on`），和另一台手机在私聊和频道里接着说话（`online/tests/repairing.rs` 的 `a_talk_goes_on_after_a_repair`）。
- C1：`AuthApi` 的 `archive_state`、`repair_archive`、`mark_losses_seen`。界面是 `app/lib/features/account/repair_page.dart`。
- 还不能的：丢了的频道消息，服务器上还有的也不会自己取回来。整理以后要重新登录的，手机自己接着用原来的加密密钥（PR #1704）。

登录已经结束的手机上，频道也能标成看过（PR #1584；私聊在 #1203 里做了）。退出登录、换到别的手机或者账号被停以后，留在手机上的消息还能看，以前看过了也一直显示未读。写进存档的是 `core/usir-core/src/channels/seen.rs`，和登录着的时候同一套规则：自己写的、还没有排好位置的那条，不当作看到了那里。测试：`core/usir-core/src/channels/tests/sending/writing.rs` 的 `what_waits_can_be_marked_as_seen_without_a_login`，从 App 调的 `core/usir-ffi/src/conversation/channel/tests/flows.rs` 的 `what_waits_can_be_marked_as_read_when_the_login_is_over`。

手机的日期差得很远时，App 说是日期的事（PR #1584，WP0 提的）。没电太久的手机会回到几年前，也有人把日期设错；这时服务器的证书看起来过期了或者还没有生效，每个请求都失败，App 以前只说“连不上服务器，请检查网络”。现在登录页、出错的提示和页面顶上那一条都请用户看看日期。认得出的是证书的错误（`core/usir-types/src/tls.rs`），证书真的过期时也是同一种，所以话里两种都说到。日期改对以后自己接上，不用重开 App。测试：两种证书的真的连接 `core/usir-core/src/server/tests.rs` 和 `core/usir-matrix/tests/requests.rs` 的 `a_certificate_that_is_not_good_today_is_told_apart`，顶上那一条 `core/usir-core/src/online/tests.rs` 的 `a_wrong_date_shows_until_it_is_right`；安卓上由 `app/integration_test/https_test.dart` 每晚连一台证书过期的服务器。苹果的系统只给一句话和一个编号，照它的源码认，还没有在 iPhone 或模拟器上试过。

开发计划里 WP3 的 11 条验收标准逐条对过（PR #1584），证据列在[后面的表](#已经达到的验收标准)里。补了两处：传 100 MB 的文件时量内存，`UsirApp` 和 `AuthApi` 里三个还没有测试的函数。一直是空壳的命令行客户端 `usir-cli` 去掉了，它要做的由整个 App 的测试做。

安卓上退出再打开 App，前一个还有事在等网络也打得开（PR #1577，WP9 发现的）。系统收走了界面、进程还在时，App 会在同一个进程里再打开一次。以前等前一个自己放手，断网时有一张图片没有取到，就怎么再试都打不开；现在先把前一个关掉（`Core::open_anew`），登录、退出、注销做到一半的停在能收尾的地方。做法见 [ADR 0028](../adr/0028-sync-loop.md) 第 13 条。测试：`core/usir-ffi/src/session/tests/reopen.rs`，`core/usir-core/src/account/tests.rs` 的 `it_closes_for_everybody_who_has_it`、`it_closes_after_what_has_begun` 和 `it_does_not_wait_long_for_a_server_when_it_closes`。

往回翻消息，晚到的不再漏掉（PR #1573）。两台服务器有一阵连不上，过后才补来的消息，服务器那一半由 WP1 做好了（#1442、#1471），这是手机这一半。做法和理由见 [ADR 0033](../adr/0033-messages-of-channels.md) 第 34 到 38 条。

- 晚到的放在缺口那里，算未读，显示的时间还是发出的时间。以前手机碰到已经有的消息，就当作前面都有了，晚到的会漏掉。
- 重新登录以后往回翻一页，经过的几处缺口一起补上；刚被人删掉的，不会让别的消息放错地方。
- 同一个频道同时只问一页（#1423 里手机这一半）：翻到顶，又点了引用，后一个等前一个，前一个已经补上的就不再问。
- 点一条引用，服务器还没有从别处拿来的，也往回找，最多 10 页；已经删掉的不找。
- 代码在 `core/usir-core/src/channels/history.rs`、`arrivals.rs` 和 `work.rs`。还差什么写在 ADR 0033 的“剩下的缺口”。
- 测试：`core/usir-core/src/channels/tests/gaps.rs` 和 `cuts.rs`（假服务器的两边断开、再接上），`sending/random.rs` 把断开、重新登录、往回翻随机编在一起；C2 的两个新函数，假的和真的跑同一套（`core/usir-testkit/src/matrix/conformance/gaps.rs`）。

频道里能撤回自己的消息，群主和管理员能删除别人的（PR #1450）。做法和理由见 [ADR 0033](../adr/0033-messages-of-channels.md) 第 27 到 33 条，别的客户端照 [社群的协议](../protocol/wp6-communities.md) 第 5.3 节写。

- 自己手机上马上没有了。服务器和别人的手机，断网、关掉 App、重新登录都不要紧，以后接着做完，备份里也带着。从来没有发出去的，直接没有了；说不准发出去没有的，先占住它的位置，再看服务器收下的是哪一条。
- 加密的频道里，别人的手机不听服务器一句话，只听撤回的人发来的加密通知（`org.usir.community.recall`），通知至少要和那条消息一样可信，删别人的还要有权限。通知不显示、不算未读，服务器默认也不为它推送。
- 服务器不肯删（例如他被禁言了），那条消息又照原来的样子显示，写着“没有撤回，大家还看得到”和为什么。
- 账号被暂停时，仍然可以撤回自己的，不能删别人的。
- 代码在 `core/usir-core/src/channels/recalls.rs`，还要做什么记在 `queue.rs`。还差什么写在 ADR 0033 的“剩下的缺口”。
- 测试：`core/usir-core/src/channels/tests/sending/recalls.rs`（假服务器：断网、关掉 App、重新登录，以及服务器答错的各种情形），`sending/random.rs` 随机地撤回和删除；整个 App 在 `core/usir-core/src/online/tests/channels.rs`；两台真的开发服务器上，`core/usir-core/tests/devserver/channels.rs` 的 `what_was_taken_back_goes_from_all_phones`。

别的服务器的人刚发来的消息，不再一直标着“认不出是谁的设备”（PR #1404）。刚遇到别的服务器上的一个账号时，Synapse 会先给出他的设备，过一会儿才给出担保这台设备的加密身份；以前身份到了，我们不知道该再看一次，要重开 App 才好。现在存下身份时就说一声，频道和私聊都再看一次。测试：`core/usir-matrix/src/stores.rs` 的 `a_new_identity_says_whose_the_keys_from_its_devices_are`；两台真的开发服务器上，加密频道的场景以前 12 次里错 3 次，改好以后 30 次都对。

每次同步都写明“不在线”（PR #1354）。`/sync` 不写 `set_presence` 时，Matrix 当作用户在线，没有关掉在线状态的服务器会告诉同一个房间里的人；以前靠的是我们的服务器配置关掉了它。测试：`core/usir-matrix/tests/requests.rs` 的 `no_sync_says_that_the_user_is_there`。

频道里能发消息了，不丢也不重（PR #1284）：先存进手机再发，断网、关掉 App、重新登录以后都接着来，服务器上每条只有一份。做法和理由见 [ADR 0033](../adr/0033-messages-of-channels.md) 第 17 到 23 条。

- 在 `core/usir-core/src/channels/`：`outgoing.rs` 一条一条地发，`queue.rs` 记着每条走到哪一步，`echoes.rs` 认出同步带回来的是自己的哪一条、排在哪里。失败以后隔多久再发，由 `core/usir-core/src/online/channels.rs` 定。
- 同一条用同一个 ID 再发，服务器只收一次（C2 `send_message_as`）。过了一天，或者换了设备，服务器就认不出了：那时先看同步有没有把它带回来，还是不知道，才停下来让用户决定（`USIR_CHANNEL_MAY_BE_SENT`）。
- 会话页说得出每条走到哪一步：正在发、等着发、没有发成（为什么、要不要再发）、从备份里来的还没有发。
- 从手机上删掉社群时，没有发出去的也一起删。
- 测试：`core/usir-core/src/channels/tests/sending.rs` 和 `sending/`（假服务器；回答丢了、每一步都关一次 App、过了一天、换了设备，`random.rs` 再把这些随机编在一起）；`core/usir-core/src/online/tests/channels.rs`（整个 App）；`core/usir-ffi/src/conversation/channel/tests/flows.rs`（从 C1 看，两台手机）；`core/usir-core/tests/devserver/channels.rs` 的 `what_was_written_goes_once_although_the_app_is_closed`（两台真的开发服务器，每写一条就关一次 App）；C2 的新函数，假的和真的跑同一套（`core/usir-testkit/src/matrix/conformance/sending.rs`）。

对方换了手机，私聊马上知道；对方的服务器连不上，不再说成“没有加密身份”（PR #1169）。

- 私聊的对方换了设备，同步说一声（C2 `SyncItem::PeerDevices`），社群里几千个人的不说。身份把它变成 `IdentityEvent::DevicesChanged`，私聊的引擎本来就在等这个：马上看对方的新手机，没有回答的请求再发给它一次。对方在 App 关着时换的也会说：打开以后，同步常常比各个私聊先开始，那时还不知道这个人是谁的对方，就先记着，私聊的规则提到这个人以后的下一次同步再说（PR #1708）。
- 问别人的身份时，自己的服务器会说哪几台服务器没有回应，SDK 丢掉了这一段，所以看起来和“没有设置加密”一样。现在答 `USIR_MATRIX_OTHER_SERVER_UNREACHABLE`，可以重试：App 说对方的服务器没有回应，私聊的请求留着，过一会儿再发。
- 剩下的：对方没有进过私聊的房间、又没有共同的社群时，没有谁告诉我们他换了手机，私聊的引擎每天看一次照旧（WP5）。
- 测试：`core/usir-testkit/src/matrix/conformance.rs` 的 `new_phones_of_the_peer_are_noticed` 和 `an_account_whose_server_does_not_answer_is_unknown`（假的和真的都跑），`core/usir-matrix/tests/requests.rs`（回答里只有一半的各种情形），`core/usir-dm/tests/engine/requests.rs` 的 `a_chat_waits_for_the_other_server`，`core/usir-core/src/online/tests/modules.rs` 的 `a_request_reaches_the_peers_new_phone`（整个 App）。

人很多的社群，新登录的手机第一次同步快了很多（PR #1159）：同步只说写过东西的人，整份成员名单要用时再问。断网回来，每个房间一次给最新的 50 条，原来是 10 条，缺口少了。做法和理由见 [ADR 0028](../adr/0028-sync-loop.md) 第 15 到 17 条。

- 量过（5000 人、30 个频道，开发机）：第一次同步从 54 秒降到 1 秒上下，内存最高从 614 MB 降到 88 MB。
- 名单由谁问、什么时候问，在 `core/usir-matrix/src/lists.rs`：发加密的消息之前一定要全；读的人最多等 10 秒，以后问到了用 `SyncItem::Members` 说；名单比同步旧时，以同步为准。
- 频道里有人不在社群里（`OutsideCommunity`），要等空间的名单全了才说。
- 假服务器（`core/usir-testkit/src/matrix/lists.rs`）照 Synapse 的做法只说写过东西的人。没有模仿的：一个人的成员事件隔 30 分钟、或者说过另外 100 个人以后，Synapse 会再给一次。
- 测试：`core/usir-testkit/src/matrix/conformance/members.rs`（假的和真的都跑），`core/usir-matrix/tests/requests.rs`（名单晚到、答错、不答），`core/usir-core/tests/devserver/channels.rs`（整个 App，断网时漏掉 54 条）。
- 刚进的房间往前翻，不再少一截（#1135，WP8 走查时发现）：服务器从别处补来的旧消息，以前有的给两遍，有的一直不来。
- 同一个 PR 里：安全存储里的一个秘密读不出来、又不像是过一会儿就好的，打开 App 时当作没有，不删任何东西（ADR 0026 第 14 条，WP4 在 #1092 上提的）。

频道的消息收得下来了（PR #1049）：照自己服务器的次序存进手机，缺的地方留着记号，要看的时候才去要。做法和理由见 [ADR 0033](../adr/0033-messages-of-channels.md)。

- `usir_core::Channels`（`core/usir-core/src/channels/`）是唯一往存档里写频道消息的地方，跟着同步走（`core/usir-core/src/online/channels.rs`）。会话页（WP8）、通知（WP9）和举报（WP6）都从存档里读。
- 往前翻、补缺口、跳到一条消息：`fetch_older`、`fill_gap`、`fetch`。到了频道的开头、自己加入的那一刻或者服务器的保留期就停，不再问服务器。
- 每条消息记着认不准是谁说的、读不出来的原因；密钥晚到了自己打开，App 关着时到的也算。服务器把旧消息换个编号再给一次，认得出来；加密的频道里，服务器自己说删了的不算数。
- 未读数由它写，`mark_read` 记到哪一条；新登录的手机和刚进的频道不会一下子全是未读。
- 看到了哪里：`usir_core::channels::read_up_to`，会话页把“以下是新消息”放在它后面的第一条前面，补回来的消息也按它算。
- 测试：`core/usir-core/src/channels/tests.rs` 和 `tests/`（假服务器）；`core/usir-core/src/online/tests/channels.rs` 是整个 App；`core/usir-core/tests/devserver/channels.rs` 是两台真的开发服务器上的整个 App，公开的和加密的社群各一条；C2 的新函数，假的和真的跑同一套（`core/usir-testkit/src/matrix/conformance/`）。

登录以后，手机自己把账号的加密身份建好（PR #942）：注册完不用做别的，就能和别人私聊。做法见 [ADR 0029](../adr/0029-modules-follow-the-login.md) 第 11 条。

- 同步循环（`core/usir-core/src/online/set_up.rs`）在第一次同步以后、每天、自己的设备或者密钥有变化时，调用 WP4 的 `DeviceIdentity::set_up`；没做成就隔 1 分钟到 1 小时再试，用户回到 App 或者手机换了网络就马上再试；换手机时只由拿着账号的那一台做，别的手机正在接管时停下，除非更换密钥已经提交、或者重新设置加密服务器已经收下，那两件照样接着做，一分钟之内再试。
- 做到哪一步在 `Modules::set_up` 里，WP4 接 C1 `SecurityApi` 时用。
- 测试：`core/usir-core/src/online/tests/modules.rs` 的 `a_new_account_gets_its_identity`、`only_the_phone_that_has_the_account_sets_it_up`；两台真的开发服务器上的两个 App（`core/usir-core/tests/devserver/apps.rs`）也都由自己建好，不再由测试代劳。

App 在哪一刻被停掉，同步带来的东西都不丢（PR #933）。做法和理由见 [ADR 0028](../adr/0028-sync-loop.md) 第 6 到 8 条。

- 接口（C2，`core/usir-types/src/matrix.rs`）：`position`、`taken`、`repeat`。用的人都存好了，才告诉设备“到这里都收下了”；App 重开以后，没有收下的再来一次。
- 真实的客户端（`core/usir-matrix/src/syncs.rs`）自己记着收到哪里，打开数据库时把 SDK 记的位置退回到这里。发给这台设备的消息和这个位置写在一起，直到收下，最多 1 MiB。
- 手机满了的时候，SDK 拆开的消息和里面的房间密钥也不丢（`core/usir-matrix/src/taking_in.rs`，由 WP7 写）：要么整个存好，要么这次同步算失败，隔一会儿再要一次同样的。剩下不到 32 MB 时不向服务器要，连接的状态是 `StorageFull`，有了空间自己接着同步。
- 同步循环（`core/usir-core/src/online/unstored.rs`）等身份、私聊、社群都存好。手机满了就等到写得进去；一直写不进的一项试 4 次就跳过；换上来的一套模块补上前一套没有存好的；私聊读不出来时隔 1 分钟到 1 小时再读。
- 测试：`core/usir-testkit/src/matrix/conformance/syncs.rs` 里新的 4 个（假的和真的都跑）；`core/usir-core/src/online/tests/modules.rs` 的 `what_nobody_has_stored_comes_again`、`chats_that_cannot_be_read_keep_nobody_from_working`；`syncs.rs` 和 `unstored.rs` 的单元测试。私聊和社群的引擎测试里，手机重开以后都会收到没有存好的。

登录着的时候，各模块一起工作（PR #887）：身份、私聊和社群接到了同步循环上。做法和理由见 [ADR 0029](../adr/0029-modules-follow-the-login.md)。

- `usir_core::Online` 每次登录做一套模块（`core/usir-core/src/online/modules.rs`）：身份，私聊（连同手机之间的直连和自己服务器的中继），社群，存档，服务器的介绍。登录结束时全部停下，放开存档。等待接管的新手机只有身份在运行。社群到了时间要做的事，只在 App 开在前台、有网络时做。
- 别的代码怎样用（`online/present.rs`）：`online.with` 调一次，`online.follow` 一直看着，退出、换账号时流不断。C1 的流经 `Core::forward` 交给界面。
- C1 的 `PushApi::place_of`、`PushApi::badge` 和 `SettingsApi::server` 是真的了（`online/notices.rs`、`online/own_server.rs`）。
- `online/rest.rs` 让全部停下、再接着做，WP4 的导入备份文件（`online/importing.rs`）和面对面迁移（`online/moving.rs`）用它。
- 测试：`core/usir-core/src/online/tests/modules.rs`（假服务器，用手拨的钟，模块都是真的），`core/usir-core/tests/devserver/apps.rs`（两个完整的 App 各在一台真的开发服务器上：请求私聊，互发消息，一起进一个社群，一方关掉再打开），`core/usir-ffi/src/session.rs` 经 C1 走一遍。
- 还没有接上的：C1 的 `ChatsApi` 和 `CommunitiesApi`（WP5、WP6 写）。

同步循环（PR #844）：开着 App 就连着自己的服务器，断了自己接上，没有人看的时候停下。做法和理由见 [ADR 0028](../adr/0028-sync-loop.md)。

- `usir_core::Online`（`core/usir-core/src/online/`）跟着登录走，是唯一同步的地方。App 在后台、手机没有网络时不问服务器；回到前台、换了网络马上重来；失败了隔 1 秒到 30 秒再试，每次随机错开。C1 的 `UsirApp::connection` 说这台手机上的是不是最新的。
- 旧手机自己发现有新手机在登录（C1 `SessionState.new_phone`），那边放弃、过期或者完成以后提示消失。
- `usir_core::Host`（`core/usir-core/src/host.rs`）是 C2 `AppLifecycle` 和 `Connectivity` 的真实实现，由 App 报给核心库。
- C2 多了 `interrupt_sync` 和 `SyncItem::OwnDevices`。真实的客户端（`core/usir-matrix/src/http.rs`）换了自己配的 HTTP 客户端：连接安静 15 秒就问服务器还在不在，10 秒没有回音就换一条；一次同步的回答还没有开始来时可以提前结束，开始来了就一定做完，不丢东西。
- 同一份存档在一个进程里只能打开一次（`core/usir-store/src/claim.rs`），`account.json` 也只有一把锁：App 的界面被系统收走、在同一个进程里再打开时，先把前一个关掉，它还有事在等网络也一样（[ADR 0028](../adr/0028-sync-loop.md) 第 13 条）。
- 测试：`core/usir-core/src/online/tests.rs`（假服务器，用手拨的钟）、`core/usir-core/tests/devserver/online.rs`（真的开发服务器，路断了自己接上）、`core/usir-testkit/src/matrix/conformance/syncs.rs`（两边都跑）。

社群要用的服务器接口（PR #799，WP6 要用）：预览、建立、目录、文件用量、对方的服务器连不连得上。

- 接口（C2，`core/usir-types/src/server_api.rs`、`server_api/communities.rs`）：`ServerApi` 加了 `client-community.yaml` 里 App 要用的七个，举报和上传文件前的登记由后面的 PR 加。建立社群带一个编号，没有收到回答就用同一个编号再发一次，不会建出两个。`CommunityRef` 和 `JoinMode` 放进了 `usir-types`。
- 真实实现（`core/usir-core/src/server/`、`server/wire/communities.rs`）：社群的名字、简介、入群问题都是别人写的，去掉控制字符和会让旁边的文字倒着显示的字符，截到约定的长度；目录和文件列表里坏的一项丢掉，不会让整页打不开；服务器名和空间 ID 放进网址前转义；文件列表带着全部成员的用量，所以单独放宽到 2 MiB，别的回答照旧最多 256 KiB。
- 假服务器（`core/usir-testkit/src/server_api/communities.rs`、`matrix/communities.rs`）建的社群是 `FakeMatrix` 里真的房间：空间、综合聊天、群公告、群文件和频道列表，群主已经在里面。群主把社群列进目录，搜索就找得到。
- 同步（`core/usir-matrix/src/convert.rs`）：时间线末尾的状态排在时间线后面交给调用方，以服务器给的为准。
- 测试：一致性测试多 9 组（`core/usir-testkit/src/server_api/conformance/communities.rs`、`conformance.rs`），假服务器和本地的两台开发服务器都跑；服务器不守约定时怎样做，另有 9 个单元测试（`core/usir-core/src/server/tests/communities.rs`）。

手机上的账号和登录（PR #780）：App 用邮箱或手机号注册、登录、换手机、退出，走的是真实的核心库。

- `usir_core::Account`（`core/usir-core/src/account/`）：手机上是哪个账号，处在哪种状态（C1 `SessionPhase`），登录、完成接管、退出、登录失效。数据目录里的 `account.json` 说了算；每个存档、每台设备各有一个目录和一个秘密，写全了才换过去，停在哪一步都不会留下半个登录。服务器说的话只让登录结束，不删消息；用户退出时，密钥身份的钥匙一定离开手机（WP4 的 `usir_security::stored_key`）。做法和理由见 [ADR 0026](../adr/0026-account-on-the-phone.md)。
- `usir_core::Logins`（`core/usir-core/src/login/`）：找服务器，提前解难题，发验证码，用验证码登录。地址和号码容得下空格、横线和全角的数字；同一个地址要过几次验证码，还有效的都能用；登录口令要过以后，同一个验证码接着用；手机这一边出错或者服务器的回答丢了，用原来的验证码再试一次就接着往下走，最多再要一个新的。
- 换手机：等待接管时每 150 秒告诉服务器一次还在，App 关掉重开接着等；服务器说没有这回事时，凭设备名单分清是已经完成、没有成，还是服务器还没有退出其中一边（#805）。
- C2 多了退出登录、已登录设备的名单、打开一台设备（`Devices`），错误里能分清登录失效的两种。C1 的 `AuthApi` 对应的函数接上了，签名不变（`core/usir-ffi/src/{core,session}.rs`）。电脑上没有系统的安全存储，秘密放在数据目录里只有本人读得到的文件，手机上的版本不编译它。
- 通知要用的登录信息由 `usir_core::account::kept_login` 读出来，不打开 App 的数据库（WP9 用）。
- 手机重启以后还没有解锁时，安全存储读不出来，登录和存档都原样留着，App 请用户再试一次；安全存储说再也读不出来的，和没有这个秘密一样处理（ADR 0026 第 14 条）。以前设备的秘密一时读不出来，就算登录丢了（#1025）。
- 测试：`core/usir-core/src/account/tests.rs`（登录和退出的每一步断一次电，回答丢了，写不进，各种损坏）、`core/usir-core/src/login/tests.rs`、`core/usir-ffi/src/session.rs` 经 C1 走一遍；对着本地的开发服务器，注册、重启、换手机、放弃接管（`core/usir-core/tests/devserver/account.rs`）。

登录用的服务器接口（PR #724，`ServerApi`，WP4、WP5、WP6 要用）。

- 接口（C2，`core/usir-types/src/server_api.rs`）：`Servers` 按名字找到一台服务器，`ServerApi` 调这台服务器的 `/_usir/client/v1` 接口。这次是 `contracts/http/client-auth.yaml` 的全部：服务器的介绍，登录难题，邮箱和短信的验证码，Google 和 Apple，密钥身份的登录和更换，换手机的接管，二次验证，注销，登录保护口令，中继的凭证。社群、目录的接口由后面的 PR 往里加。
- 真实实现（`core/usir-core/src/server/`）是手写的，没有照计划“由 OpenAPI 生成”：约定用的是 OpenAPI 3.1，Rust 的生成器读不了；大部分工作也在生成器不知道的地方，也就是防着不诚实的服务器。只走 HTTPS；服务器自称的名字和用户输入的不一样就不用，不然它能骗到别的服务器的登录签名；回答里的账号必须是这台服务器自己的；回答的大小、时间和跳转次数都有上限；太重的难题不做。
- 验证码、难题的到期时间都换算成“从现在起还有多久”（按回答里的 `Date`）：手机的钟可以差几个小时。`server_time` 给出服务器的钟，用来提醒用户。
- 登录难题（`core/usir-core/src/puzzle.rs`）：最多 4 个线程，合起来最多 64 MiB 内存；界面不要了就停。
- 假服务器（`core/usir-testkit/src/server_api/`）用 `FakeMatrix` 的账号和设备：登录完成后真的有一台设备，接管完成后旧手机真的被退出。测试可以改服务器的介绍，加邀请码，让验证码送不出去，丢掉请求或者回答。
- 测试：一致性测试 17 组（`core/usir-testkit/src/server_api/conformance.rs`），假服务器和本地的开发服务器都跑；后者是真的客户端、难题和签名，验证码从 Mailpit 和短信替身里读（`core/usir-core/tests/devserver/main.rs`）。服务器不守约定时客户端怎样做，另有 16 个单元测试（`core/usir-core/src/server/tests.rs`）。
- 开发服务器放宽了每个地址能要的验证码条数（WP1 的 `common.yaml`），不然这些测试一小时只能跑一遍。

社群的消息只给社群的成员，建房信息由房间 ID 证明（PR #693，WP6 和安全评审提出）。

- 原来的漏洞有三处。服务器可以把一个账号只加进频道、不加进空间，App 的成员列表取自空间，看不到它，它却收得到房间密钥；服务器可以说频道是别的账号建的，服务账号就成了普通成员；频道里的成员可以在加密的消息里自己写 `state_key`，一条 `m.room.member` 就能让别人的 App 以为第三个人退出了频道（matrix-sdk 照原样交出）。
- 接口（C2，`core/usir-types/src/matrix.rs`）：`KeyRule::Community { space }`，收件人要既在频道里又在空间里；`room_creation` 用服务器给的建房事件重算房间 ID，对得上才给（`core/usir-types/src/room_creation.rs`，和 `server/directory` 的算法一样）；`complete_members` 给出先补齐了的成员名单；`CreateRoom::creation_content`；`RoomEvent::replaces` 说明一个状态事件换下了哪一条，WP6 用它分清改名和加入；加密的消息没有 `state_key`。
- 真实实现（`core/usir-matrix`）：两个存储的包装按空间的名单收窄和核对，发之前先把两份名单补齐，有人只在频道里时再问一次服务器；同步里看到有人离开空间，就换掉各频道的房间密钥，因为他可能已经从历史密钥包里拿到了当前那把。空间和频道的差别每 5 分钟比一次（一次同步最多比 8 个频道，免得大社群里一次同步要等很久），超过 10 分钟的报告给用户。做法、理由和升级 SDK 时要核对的见 [ADR 0008](../adr/0008-key-recipient-rules.md)。
- 实测：5000 人的空间和频道，每条消息多读几次名单，每次约 11 毫秒（开发机，发布构建），所以不缓存。
- 假实现照做，房间都是版本 12，ID 是算出来的。WP6 的引擎给频道设规则时写上空间（一个频道有几个社群认领时，先写加密的那个）；WP5 的引擎不用改行为。
- 测试：一致性测试新增 8 个（`core/usir-testkit/src/matrix/conformance/community.rs`），假实现和本地 Synapse 都跑，其中说谎的建房事件由测试里的网关改写。故意把每一处改回去，对应的测试都失败（ADR 0008 里有表）。

错误带着服务器给的参数，410 有了自己的种类（PR #653，#403、#404）。

- `UsirError` 多了 `params`（`core/usir-types/src/error.rs` 的 `ErrorParams`）：登记表里文案用得上的几个，例如验证码还能再试几次、碰到的是哪一条社群上限。C1 照样映射给 Dart。`USIR_` 的码多久以后可以重试（`retry_in_ms`）原来丢了，现在放进 `retry_after_ms`。
- 服务器的回答变成错误只剩一处 `UsirError::from_answer`，SDK 的请求（`core/usir-matrix/src/error.rs`）和测试用的开发登录都走它，以后的 `/_usir` 接口也走它。410 是 `NotFound`；Synapse 的回调一律答 403，登记成可以稍后再试的码算 `RateLimited`。
- 服务器写的文字一个也不进 `message`：码和参数只认短的、机器用的词，别的当成没有。
- 测试：对照 `contracts/testvectors/errors/callback.json`，每个用例都先经 ruma 解析再变成错误，看码和参数一个不少。

备份文件用的密钥，举报只交一条消息的密钥（PR #603，#519）。

- 接口（C2，`core/usir-types/src/crypto.rs`）：`export_private_keys` 给出本机持有的交叉签名的三把私钥和密钥备份的密钥，写法和密钥存储里一样；`import_private_keys` 收下它们，走 `recover` 的后半段：先向服务器问账号现在的身份，三把公钥都对得上才动手，清掉以前的信任，再写进本机、给本机签名。备份密钥只在它就是服务器现在那个版本的密钥时才要，而且要有三把私钥（一起带来的，或者本机本来就有）。更换密钥停着的时候两个都不做。`export_room_keys` 一把一把给出本机的全部房间密钥（Matrix 规范“Key exports”的 `ExportedSessionData`），`import_room_keys` 收下一批，答收下几把、读不出几把。从文件来的房间密钥没有人担保是谁发的，算没有备份过（接着传进密钥备份），带历史的邀请不交出去。文件是谁写的由 WP4 先认，见 C7 `backup.md`。
- `message_keys(room, events, is_shown)` 取代原来的 `export_room_keys(room, events)`：每条被举报的消息一把 32 字节的密钥，只打得开那一条（ADR 0003 的第 3 种做法）。整个会话的导出和棘轮不出 `core/usir-matrix/src/room_keys.rs`。
- 安全评审之后改的（前四处都是评审用本地 Synapse 加一个说谎的网关重现过的，最后一处是写这些测试时发现的）：
  - 重置过加密身份的手机，不再收回换掉的那一套：不诚实的服务器把旧的身份再拿出来，配上用户自己的旧备份文件或者那时的密钥存储，原来手机会退回去，拿着旧私钥的人就读得到之后的消息。本机记下持有过的身份（`core/usir-matrix/src/held.rs`），`last_held_master_key` 把最后一个交给 WP4 认备份文件。见 [ADR 0010](../adr/0010-secret-storage-account-data.md) 第 18 条。
  - 举报时服务器拿另一条消息来回答，原来换得走那一条的密钥。现在先解开服务器的同一份回答，调用方说就是界面上显示的那条（`is_shown`）才交，否则答新的错误码 `USIR_MATRIX_EVENT_NOT_AS_SHOWN`。
  - 没有东西要上传的手机拿到新版本的备份密钥以后，SDK 还往旧版本传，被拒一次就停到重开 App 为止。现在换版本时先让 SDK 停下旧的（`disable_backup`），`recover` 也一样。
  - 房间密钥要写在自己的会话编号下面（编号就是会话的公钥）。原来别的密钥写在真会话的编号下面也收，真的那把以后就进不来了。加密存储在存的时候核对，文件、密钥备份和历史密钥包都管。
  - 登录以后客户端留在给它的地址。SDK 默认换到登录回答里写的地址，那个地址没有人核对过，也可以不是 HTTPS。
- 测试：一致性测试假实现和本地 Synapse 都跑，新增 `private_keys_go_to_another_phone`、`private_keys_need_the_accounts_identity`、`backup_keys_need_the_current_key_backup`、`room_keys_go_to_another_phone`、`imported_room_keys_are_backed_up_but_not_handed_over`（`core/usir-testkit/src/matrix/conformance/backup_file.rs`）；`reported_messages_open_with_their_own_keys` 和 `reported_messages_need_a_session_known_from_there` 取代原来的 `room_key_exports` 两个，在 Synapse 上用密钥去验服务器存的那份密文。单元测试 `message_keys_match_the_test_vectors` 对照和服务器共用的 `contracts/testvectors/report/megolm-evidence.json`。评审之后又加了 `replaced_identities_do_not_come_back`、`backup_files_bring_no_other_identity`（`conformance/replaced_identity.rs`）和 `room_keys_go_to_the_key_backup_taken_last`，两边都跑；只在真服务器上跑的 `swapped_messages_give_no_key`、`a_rotation_does_not_end_once_the_upload_has_stopped`；`core/usir-matrix/tests/requests.rs` 的 `logins_stay_at_the_given_address`。这几处故意改回去，对应的测试都失败。
- `export_room_keys` 原来一次读出全部房间密钥，再一把一把交出去，每把占 4.2 KB 内存；后来改成一个房间一个房间地读，见最上面。

存档的登记表、导出和导入（PR #624，WP4 的备份文件用），和 #522 的评审意见。

- 接口（C2，`core/usir-types/src/archive.rs`）：`RECORD_KINDS` 和 `SETTING_KINDS` 登记每种记录和设置，写明随不随备份文件走，没有登记的写不进去；`export(after, limit)` 按 C7 `backup.md` 的顺序一批一批给出要带走的行，从任何一行都能接着往下取，那一行已经没有了也行；`import(rows)` 一批一个事务，只补没有的，跳过不该在备份里的并计数。各模块的记录和会话的 `data` 怎样并进去由各模块决定，不经这个方法。
- 评审的三条“一般”和补充的一条都改了：iPhone 上每次提交等存储芯片写下去（`fullfsync`）；打开之前先比文件开头的 24 个字节，不一样就不碰它；坏了、丢了密钥以后 App 和用户怎么办，写进了 [ADR 0014](../adr/0014-local-archive.md)；读不回来的值（嵌套超过 127 层，或者带着 serde_json 自己的记号）写入时拒绝（新错误码 `USIR_ARCHIVE_NOT_STORABLE`），万一已经在里面，也只少那一行。
- 建议也做了：打开时确认用的真是 SQLCipher，报错里没有文件的路径，App 退到后台时用 `SqlArchive::settle` 把日志搬进文件，密钥只留在这台手机上（写给 WP9）。
- 测试：一致性测试新增 6 个，内存版和 SQLCipher 版都跑；`tests/like_memory.rs` 的随机步骤加上了导入，每一步之后比对整个导出；`tests/damage.rs` 把开头的 24 个字节逐个改错，文件一个字节也没有动。
- 100 万条消息（开发容器，发布构建，每批 1000 行）：导出 7 秒，装进一个空的存档 14 秒，见[验证报告](../verification/08-local-archive.md)。备份文件的编码和加密在 WP4 那边。

同步漏掉的消息，服务器删掉的房间（PR #622，WP5 要的补取，#526）。

- 接口（C2，`core/usir-types/src/matrix.rs`）：`SyncItem::Gap` 告诉调用方一个房间的时间线前面缺一段，`fill_gap` 从新到旧一页一页补，给出的消息和同步里的一样。`SyncItem::Gone` 告诉调用方服务器已经把房间连同里面的人一起删了：Synapse 删房间不通知任何人，在线的手机也不知道。
- 真实实现：缺口是时间线的 `prev_batch` 到这次同步的起点，和带历史的邀请往回翻的是同一段（`core/usir-matrix/src/history.rs`）；补取走 SDK 的 `Room::messages`，每页一个请求。`Gone` 比的是 `/joined_rooms`：名单在同步之前要，名单里没有、同步也没提到的才算；缺了房间的那次同步不等新消息。启动后的第一次同步不比，新消息不会因此晚到。
- `leave` 收到 404 时在本机记成已离开：SDK 只认 403，服务器删掉了的房间，它的邀请原来拒绝不了。
- 假实现照做。开发包多了一个删房间的接口（WP1 的 `usir_synapse_dev`，C3 `http/dev.yaml`），走的就是对账器删频道的 `common/deletion.py`，真服务器上的测试用它。
- 测试：一致性测试新增 6 个（`core/usir-testkit/src/matrix/conformance/gaps.rs`），假实现和本地 Synapse 都跑：离线时来了 25 条，补完一条不多、一条不少、次序不变；新加入的人和新登录的设备一直补到建房；看不到的历史、私聊里第三个账号的事件不会从缺口里出来；服务器不认的缺口；删掉的房间只告诉一次，被移出的房间不算。多久比一次名单由 `core/usir-matrix/tests/requests.rs` 的 `rooms_missing_from_the_servers_list_are_gone` 查。

更换密钥的方法重做（PR #560，WP4 的 #474 和 #539 是步骤，C7 `identity.md`）。

- 原来的三个分步方法把每个旧的秘密先在新密钥下面加一份，违反“旧值一个也不写到新密钥下面”，去掉了。现在旧值只有一处：过渡秘密 `org.usir.key_rotation`，装着更换声明和旧的备份密钥。它的格式和读法在 `core/usir-types/src/key_rotation.rs`，真实客户端和假客户端共用，对照 C7 的 `own-chain.json`；规范 JSON 的读写（WP4 写的）因此移到 `core/usir-types/src/canonical_json.rs`。
- 接口（C2，`core/usir-types/src/crypto.rs`）照步骤分成：准备（`prepare_key_rotation`，写完读回来核对）、读链（`key_rotation_chain`）、停下和继续（`pause_for_key_rotation`、`resume_after_key_rotation`、`paused_for_key_rotation`）、放弃（`abandon_key_rotation`）、换默认的密钥（`set_default_recovery_key`、`create_default_recovery_key`、`default_recovery_key_id`）、收尾（`finish_key_rotation`）。重置交叉签名分成 `start`（只在内存里生成，答新的主公钥）、`submit`（上传）、`finish`（带二次验证的凭据再传）和 `store_cross_signing_keys`（存进密钥存储）。`held_master_key` 不联网，答本机持有三把私钥的那个身份的主公钥，WP4 的记录密钥要认它。
- 停下由加密存储和密钥规则执行，重启以后接着算：旧的备份版本里不再传进东西，加密的房间不发消息，别的设备来要房间密钥不给，它们给的备份密钥不收；新的备份密钥和 App 的秘密，等账号有了停下以后本机自己生成的那套交叉签名密钥才存。
- 本机每次写进交叉签名私钥（重置和 `recover`）之前，清掉只记在本机的对其他设备的信任，连同收件箱里的备份密钥：不然 SDK 会把新的私钥交给以前比对过表情的旧手机（`core/usir-matrix/tests/old_phone.rs` 演示）。
- 收尾自己下载、解密旧的备份，像从文件导入那样交给 SDK，传进新的版本以后才删，只删取回来的那几个；新的一套缺一样就什么也不改。
- 收尾不丢房间密钥（安全评审在 #560 上发现第一处，修的时候又找到第二处，都在本地 Synapse 上重现过）：SDK 只按会话 ID 记“已备份”，取回更早的那份时要是晚的那份正在上传，早的那份就再也传不上去；从旧备份取回来的那份上传以后，另一台设备直接收到的、开始得更晚的那份会把它顶掉。现在加密存储只认真的传上去的那一份，上传时不写“转来过”；删旧版本之前再到服务器的新版本里对一遍，对不上就重传，还不行就留着旧版本、答 `USIR_MATRIX_SECRET_NOT_KEPT`。
- 做法、理由、升级 SDK 时要核对的地方见 [ADR 0015](../adr/0015-key-rotation.md)。
- 测试：两边都跑的 17 个用例在 `core/usir-testkit/src/matrix/conformance/rotation.rs`，直接看服务器上留下了什么；只在真服务器上看得出来的 6 个在 `core/usir-matrix/tests/devserver.rs`，其中 3 个让上传在半路上停住、失败或者丢掉。去掉的用例和接替它们的，PR 里有一张表。

本地存档（PR #522，验证 08）。

- `core/usir-store` 的 `SqlArchive` 实现 C2 的 `Archive`：一个账号一个 SQLCipher 文件，密钥是随机的 48 字节（32 字节密钥加 16 字节盐），只经 `SecretStore` 存取。消息按时间线的顺序存放，一个线程写、两个线程读，读不等写。做法和理由见 [ADR 0014](../adr/0014-local-archive.md)。
- 迁移器（`core/usir-store/src/migrate.rs`）：每个模块自己的升级脚本和版本号，要加表的工作包在 `core/usir-store/src/schema/` 里放脚本、在 `MODULES` 里登记。文件比 App 新时不动它。
- 错误码（C2，`usir_types::archive::codes`）：`USIR_ARCHIVE_KEY_MISSING`、`USIR_ARCHIVE_UNREADABLE`、`USIR_ARCHIVE_TOO_NEW`、`USIR_ARCHIVE_STORAGE_FULL`、`USIR_ARCHIVE_BUSY`。前三种都不动原来的文件。
- 验证 08（[报告](../verification/08-local-archive.md)）：100 万条消息时三项门槛在 Linux 上都有几十倍的余量，待真机复核。测速程序是 `core/usir-store/examples/archive_bench.rs`，WP9 的测量 App 照它的步骤做测试页。
- 测试：`tests/like_memory.rs` 让内存版和 SQLCipher 版跑同一串随机的写入，每一步的变更和读出的内容都要一样；`tests/archive.rs` 查重新打开、文件里没有明文、丢了密钥不动文件、读不等写；`tests/damage.rs` 改坏一页（只丢那一页上的内容），再把正在写的子进程杀掉五次（确认过的提交一条不少）；`migrate.rs`、`connection.rs` 和 `archive.rs` 的单元测试查升级、每个连接的参数和查询计划。

消息由谁担保，同步补上漏掉的状态变化和申请（#423，PR #477）。

- 设备 ID 服务器编得出来：它可以用对方真设备的 ID 造一台假设备，用对方的名义发房间消息和设备间消息，matrix-sdk 解得开，报出来的设备 ID 一样。所以认人改用公钥：`DeviceInfo` 带 `key`，解开的消息带 `sender_master_key`（签过发送设备的主公钥，没有就是 `None`），设备间消息另带 `sender_key`。对方更换密钥以后，那台手机的消息归新的身份，离线的一方回来时也是：matrix-sdk 随房间密钥记下的是旧身份、之后不再看，所以交出时再看一次现在的身份（审核线程看 #477 时用真的客户端重现）。做法和理由见 [ADR 0013](../adr/0013-senders-by-device-key.md)。
- 同步的时间线每个房间只有最新的几条（Synapse 10 条），手机离线过或者房间很忙时，更早的状态变化（改名、角色、成员）原来没有交给调用方。现在作为 `SyncItem::State` 排在时间线前面交出，时间线里有更新的就不重复。新加入的房间和新登录的设备由此得到房间的全部状态，别人的成员事件不在里面：大社群有几千条，要用时读 `members` 或 `room_state`。
- `SyncItem::Knocked`：账号申请加入了一个房间，每台设备都知道。一次同步里既有离开又有邀请（或申请）时，先离开、后邀请，最后的才算数。
- 密钥规则补了四处（前三处是审核线程复核 #402 时提的，第四处是 WP6 提的）：换规则的过程里什么也不发；没有收件人的规则，连只给自己设备的房间密钥也不存；该加密的房间记成了不加密时再问一次服务器；私聊的规则不能换成别的。房间密钥发出之前的最后一道还核对加密给的公钥，同一个设备 ID 换了密钥也混不过去。见 [ADR 0008](../adr/0008-key-recipient-rules.md)。
- `invite_with_history` 可以带上被邀请人的主公钥，历史只发给它签过的设备：申请人的服务器在批准的那一刻换掉他的身份也拿不到。`core/usir-matrix/tests/swapped_device.rs` 用一台会说谎的服务器在邀请途中的每一步换人，冒充者一次也没有拿到。WP6 的引擎现在传 `None`，核对申请人的那一步由 WP6 接上。见 [ADR 0009](../adr/0009-history-key-bundles.md)。
- 假实现：同步也只给每个房间最新的 10 条、更早的状态放在前面，带历史的邀请照样往回翻；设备有自己的公钥，和真的客户端一样，同步过、问过或者发过东西才知道一个人的身份；测试控制 `FakeMatrix::forge_message`、`forge_to_device`、`make_remote_applicant`。
- 测试：一致性测试新增 12 个，假实现和本地 Synapse 都跑：`made_up_devices_are_told_from_real_ones`（Synapse 上用真设备的 ID 另造一套密钥发消息）、`strangers_are_known_by_their_device_key`、`new_members_are_known_from_their_first_message`、`own_messages_name_the_own_master_key`、`messages_go_by_the_new_identity_after_a_key_change`、`state_changes_left_out_of_the_timeline_come_as_state`、`new_rooms_bring_their_state_without_the_members`、`leaving_and_a_new_invite_come_in_order`、`knocks_are_seen_by_every_device_of_the_knocker`、`accounts_learn_of_their_own_bans`、`direct_chats_stay_direct_chats`、`history_invites_go_only_to_the_expected_identity`。

发消息的保险：该加密的消息，服务器说房间没加密时不发（#402，安全修复，审核线程 2026-12-22 发现）。

- 原来的漏洞：服务器在同步里不给房间的 `m.room.encryption`、单独问时答 404，matrix-sdk 就把房间当成不加密，`send_message` 把私聊的原文发给服务器，也不报错。受邀的一方和换了新手机的一方都会这样，设了 `KeyRule::Direct` 也一样。
- 接口（C2，`core/usir-types/src/matrix.rs`，形状和 WP6 对过）：加不加密由 `KeyRule` 决定，服务器说了不算。没有规则的房间一律不发（`USIR_MATRIX_KEY_RULE_MISSING`）；`Community` 和 `Direct` 的房间不加密时答新的错误码 `USIR_MATRIX_ROOM_NOT_ENCRYPTED`；新的规则 `KeyRule::Unencrypted` 给自由加入的社群的频道用，房间其实加密了就不发（`USIR_MATRIX_KEY_RULE_MISSING`）。加密的房间里，服务器仍然读得到内容的消息也不收（`check_encryptable`，`InvalidInput`）：`m.reaction`，matrix-sdk 总是不加密地发它；`m.relates_to` 里有事件 ID 和关系种类以外的东西，它整个在密文外面。表情回应要用我们自己的事件类型，表情放在 `m.relates_to` 外面。
- 房间换成另一条规则时，下一条消息用新的房间密钥（WP5 提出：对方换了密钥，旧的房间密钥还在它旧的备份里）。
- 加不加密由我们自己问服务器，不用 SDK 的询问：SDK 会把晚到的 404 盖在同步给出的加密上面，服务器掐准时间就能让一条消息发成原文（审核线程复核 #402 时重现）。答 404 只拒绝这一条，下一条再问，所以服务器答错一次不会让私聊一直发不出去。SDK 里会自己去问的五个方法写进了 `core/clippy.toml`，一用就报错。
- WP6 的引擎给自由加入的社群的频道设 `KeyRule::Unencrypted`（`core/usir-community/src/engine.rs` 的 `key_rule`，和 WP6 商定由这里改）。
- 收的一边不变：不加密的消息事件照样交给调用方，标着 `EventEncryption::Plain`。私聊里丢掉它们由 WP5 做，频道里标出来由 `conversation` 做。
- 测试：一致性测试新增 4 个，假实现和本地 Synapse 都跑：`rooms_that_must_be_encrypted_never_send_in_the_clear`、`unencrypted_rooms_send_nothing_once_encrypted`、`messages_the_server_could_read_are_refused`，加上 `another_key_rule_starts_a_new_room_key`；`messages_need_a_key_rule` 改成不加密的房间也要有规则。`core/usir-matrix/tests/requests.rs` 用藏起加密设置、故意晚答、先答错一次的小服务器确认没有一条发成原文。做法和理由见 [ADR 0008](../adr/0008-key-recipient-rules.md)。

matrix-sdk 升到 0.20.1（安全修复）。

- 0.20.0 有六条安全公告（RUSTSEC-2026-0699 到 0704，2026-12-17 公布），`core / deps` 因此拦下所有动到核心库的 PR。0.20.1 只修这六条，源码的改动不到 800 行，存储、备份、房间密钥的分发都没动，ADR 0008、0009、0010 里“升级 SDK 时逐项核对”的各项逐条对过。
- 和我们有关的两条：建房时要求了加密、服务器却扣下 `m.room.encryption` 时，SDK 会当成没加密的房间、明文发出（0704）；用户身份里多出来的、没核对过的主密钥会被采信（0699）。其余四条在互相验证和高层的恢复接口里，现在没有用到。
- 测试：新增 `rooms_created_encrypted_never_send_in_the_clear`（`core/usir-matrix/tests/requests.rs`），测试里的小服务器建好房间之后不承认加密，消息不发出；在 0.20.0 上它会失败。0.20.1 只管这台设备自己建的房间，别人建的见上一项。

第七批：从密钥备份取回房间密钥（PR 4c：恢复以后取回旧消息用它）。这一批里的 `delete_other_key_backups` 由最上面一项的 `finish_key_rotation` 取代了，它的说明和测试已从这里去掉。

- 接口（C2，`core/usir-types/src/crypto.rs`）：`restore_room_keys_from_backup()` 把本机持有密钥的那个备份版本（通常是服务器的当前版本；更早的版本只在当前版本里没有密钥时才认）里、这台设备同步过的房间（加入的、被邀请的、看到离开的）的会话取回本机，答导入了几个，再做一次是 0；登录之前就离开的房间、上一次同步之后加入的房间不在里面，所以取回之前要同步，从没同步过答新的错误码 `USIR_MATRIX_NOT_SYNCED`。取回的会话不算“见过被用到”，带历史的邀请要等这台设备见过才交出（ADR 0009）。取回要本机持有服务器还留着的某个版本的密钥：没有备份答 `M_NOT_FOUND`，没有这样的密钥答新的错误码 `USIR_MATRIX_BACKUP_KEY_MISSING`，什么也不取；本机只有更早版本的密钥、当前版本里却有密钥（别的设备重置以后往里传过）时也答这个码，先 `recover` 再取回，不然漏读了当前版本。本机持有当前版本的密钥、SDK 却不往里传时，等上传的方法答新的错误码 `USIR_MATRIX_BACKUP_UPLOAD_STOPPED`，再 `recover` 一次或者重开客户端就接着传。新的错误码都在 `core/usir-types/src/matrix.rs`。请求不重试，都能重做。默认实现答 `Unsupported`，别的替身不用改。
- 真实实现（`core/usir-matrix/src/recovery.rs`）：按房间用 SDK 的 `download_room_keys_for_room`，个数从 SDK 的导入通知数，每个房间的下载拿着带历史的邀请也用的锁（SDK 在带历史的邀请里也下载房间的备份，通知发在同一个通道上）；没有 SDK 存的同步令牌时拒绝。等上传时数本机的会话是不是都在当前版本里，不全就让 SDK 传一轮再数，最多三轮。SDK 记“已备份”不带版本，所以 `recover` 恢复了别的版本时先让正在进行的一轮上传结束、再把本机的会话全记成没备份；`reset_key_backup` 先等 SDK 的启动任务，再让旧版本的上传赶上（正在进行的一轮结束，没有在进行的就把还没传进旧版本的传完），旧版本的上传请求才不会在新版本建好之后到服务器、让 SDK 停传。加密存储（`stores.rs`）不给从备份导入的会话记“见过”的时间：SDK 把从密钥包导入过的会话和备份里更早位置的那份合并、本机那份更可信时留着包的标记，不加这一道就会被记成现在用过。做法、理由和升级 SDK 时要核对的地方见 [ADR 0010](../adr/0010-secret-storage-account-data.md) 的第 13、14、16、17 条。
- 假实现：密钥备份有了版本和房间密钥，版本按账号编号、号不重用；设备记着往哪个版本传、哪些会话算已备份，同步时上传，服务器只收当前版本，别的版本停传；取回只给这台设备同步过的房间的会话，同步之前拒绝，不记“见过”。新的测试控制 `FakeMatrix::key_backup`、`delete_key_backup`、`add_key_backup`、`fail_next_key_upload`。
- 测试：一致性测试假实现和本地 Synapse 都跑：`room_keys_come_back_from_the_key_backup`（恢复后同步之前取回答 `USIR_MATRIX_NOT_SYNCED`；同步之后取回之前读不出、之后读得出；看到账号离开的房间也取回，登录之前就离开的不取回）、`key_backup_restores_need_the_current_key`（没有备份、没有密钥；取回认服务器还留着的更早版本；有密钥也要先同步）、`restores_take_an_earlier_version_only_while_the_current_one_is_empty`（当前版本里有别的设备传的密钥时，持有更早版本密钥的取回答缺密钥，`recover` 以后从当前版本取回；当前版本是丢了回答的空版本时从前一个版本取回全部会话）、`restores_take_earlier_message_indexes`（只从更晚位置知道的会话也取回）、`restored_room_keys_count_as_unseen`（取回的会话，带历史的邀请不交出）。`MatrixHarness` 加了必须实现的 `key_backup`、`delete_key_backup`、`add_key_backup`，真实这边直接问 `/room_keys/version`（`DevServer` 加了 `post_json`、`delete_json`）。假实现单独的测试 `failed_key_backup_uploads_delete_nothing`、`restored_room_keys_count_as_backed_up`，单元测试 `sessions_from_the_key_backup_are_not_seen_used`。故意改坏代码复核过（ADR 0010 的“验证”）。

第六批：重置交叉签名、主密钥的私钥、丢弃外发的房间密钥（WP4 换身份要用）。分步更换恢复密钥的三个方法和重置的做法后来由最上面一项取代，这里只留还在用的。

- 接口（C2，`core/usir-types/src/crypto.rs`）：`cross_signing_master_secret` 读密钥存储里的主密钥私钥（WP4 签身份声明用），和服务器上现在的主公钥核对，不一致答 `USIR_MATRIX_CROSS_SIGNING_MISMATCH`。`discard_outbound_room_keys` 丢掉这台设备在每个房间的发送会话。重置交叉签名要二次验证：App 按 C3 用服务器给的 UIA 会话做二次验证（`reauth/start` 带 `purpose: matrix_uia`，再 `reauth/verify`），把拿到的 `ReauthCredential` 交给 `finish_cross_signing_reset`。凭据被拒（过期、用过、别的账号或会话的）答 `USIR_MATRIX_REAUTH_REFUSED`，新密钥接着等，再验证一次就能重试；没有等着的重置答 `USIR_MATRIX_CROSS_SIGNING_RESET_NOT_STARTED`。`ReauthCredential` 和口令一样，`Debug` 不显示内容。
- 真实实现：`core/usir-matrix/src/reset.rs` 只接受服务器给出唯一一步 `org.usir.reauth` 的流程。
- 假实现有了 UIA 会话和二次验证的凭据（测试控制 `FakeMatrix::reauth_credential`）：重置之后这台设备持有新的私钥，其他设备不再被签名；丢掉发送会话后下一条消息换新会话。
- 开发服务器：`DevServer::google_login` 用开发环境里假的 Google（`fakes`，地址可用 `USIR_DEV_FAKES` 改，默认 `http://127.0.0.1:8090`）注册新账号，`google_reauth` 给一个 UIA 会话做二次验证。第三方登录的随机数按 C7 `oidc-nonce.md` 算，单元测试对照 C7 的测试向量。服务器按客户端地址限制 Google 登录的次数，所以只有重置和更换密钥的测试用这种账号。
- 测试：一致性测试假实现和本地 Synapse 都跑：`the_master_key_comes_from_secret_storage`、`cross_signing_resets_after_a_second_verification`、`first_cross_signing_keys_need_no_verification`、`outbound_room_keys_can_be_discarded`。`MatrixHarness` 加了必须实现的 `new_reauth_account` 和 `reauth_credential`。

#296 的配套（WP2 的 #312 由社群的服务器告诉别的服务器上的申请人申请结果，WP6 接进引擎）。

- 接口（C2，`core/usir-types/src/matrix.rs`）：不加密的设备间消息原来一律不交给调用方，现在开一个窄口子，允许清单 `PLAIN_TO_DEVICE_TYPES` 里只有 C4 的 `org.usir.community.application_closed`。清单里的类型只交出不加密的（服务账号的设备没有密钥），加密发来的同类型丢掉；别的类型照旧只交出解密的，所以类型本身就说明有没有加密（`ToDeviceEvent::encrypted()`）。不加密的消息 `sender` 是服务器给的原样，`sender_device` 为 `None`，由调用方核对。`SyncItem` 和 `ToDeviceEvent` 的形状不变，别的工作包的穷举匹配和构造都不用改。
- 新增 `room_creator(room)`：本机知道的 `m.room.create` 的发送者，已加入的房间读状态，被邀请和敲门的房间读精简状态（敲门的要等下一次同步）；WP6 用它核对通知的发送者。真实实现读 SDK 房间信息里的创建事件，它在敲门被拒、房间变成“已离开”、SDK 删掉精简状态之后还留着。不含 `additional_creators`。
- 测试：一致性测试新增 `only_listed_to_device_types_come_unencrypted`（不加密的普通类型和加密发来的通知都不交出，交出的保持顺序）和 `room_creators_are_known_before_joining`（建房后、被邀请、敲门、敲门被拒之后、不相干的和不存在的房间），假实现和本地 Synapse 都跑；Synapse 上敲门的人确实看到自己的离开之后仍然知道创建者。`MatrixHarness` 加了 `send_plain_to_device`，真实这边直接调 `sendToDevice`；假实现加了测试控制 `FakeMatrix::send_plain_to_device`。

修 #295：离线过的手机交出的历史密钥包缺会话（WP6 按验证 05 重测时发现）。

- 原因：同步的时间线被截断时（Synapse 每个房间默认只给最新 10 个事件，离线回来或者消息很密时都会这样），房间密钥照样到，消息却没见到，“见过被用到”的时间就缺了。
- 做法：每次截断按房间记一个缺口（时间线的 `prev_batch` 到这次同步的起点），`invite_with_history` 先从新到旧往回翻这些缺口（`/messages`，只要加密消息，每页 1000 条），按消息的时间记下用到的会话，翻到截止时间为止，剩下的留给以后的邀请。一次邀请最多翻 10 万条，下次接着翻。没有选“按收到密钥的时间算”：离线回来时一次收齐，截止时间就失效了。C2 只改说明，做法和理由见 [ADR 0009](../adr/0009-history-key-bundles.md)。
- 测试：一致性测试新增 `history_invites_page_back_through_gaps`（邀请人离线期间两人各发一条，再来 15 个事件把同步截断，截止时间之后的那条交出，之前的不交出）；去掉翻页时它在本地 Synapse 上失败，复现了 #295。翻页每一步怎么走、缺口的保存和合并有单元测试。

第五批：恢复和密钥存储（WP4 的密钥身份要用：C7 `identity.md` 的“恢复”和记录密钥 `org.usir.record_key`）。

- 接口（C2，`core/usir-types/src/crypto.rs`）：`RecoverySecret` 是口令（`RecoveryPassphrase`，至少 12 个字符：种子推导出的 43 个字符的口令，或者用户自己定的）或者恢复密钥（`RecoveryKey`，Matrix 的写法，`generate_recovery_key` 生成，只给用户看一次）。新增 `recovery_state`（`Disabled`、`Enabled`、`Incomplete`）、`enable_recovery`、`recover`（答 `Complete` 或者 `WithoutKeyBackup`）、`change_recovery_secret`、`reset_key_backup`、`secret` 和 `set_secret`（App 自己的秘密，名字以 `org.usir.` 开头，记在账号数据 `org.usir.secret_names` 里，换密钥时一起换），还有总是问服务器的 `fetch_peer_cross_signing`。新的错误码 8 个：`USIR_MATRIX_RECOVERY_*` 6 个、`USIR_MATRIX_CROSS_SIGNING_KEYS_MISSING`、`USIR_MATRIX_CROSS_SIGNING_MISMATCH`。`OwnCrossSigning::has_private_keys` 更严：本机私钥的公钥要是服务器上现在的那一套。
- 口令的参数：设置时是 `m.pbkdf2`、500000 次、256 位、SDK 随机的盐（单元测试核对 SDK 确实这样设）；读的时候按 C7（WP4 的 #294）只算 `m.pbkdf2`、1 到 1000000 次、256 位、盐不超过 256 字节的，在推导之前检查，免得服务器拿极大的迭代次数拖住恢复。
- 每一步都能重做：秘密先在新密钥下面加一份，再换默认的密钥，最后删掉旧密钥下面的那份和没人再用的密钥描述（写成 `{}`）。恢复和读秘密不只看默认的密钥，也试秘密的密文里写着的其他密钥（更换做到一半时，新口令打开的是还不是默认的新密钥）。新的秘密只写在默认的密钥下面。
- 恢复交叉签名之前先和服务器上现在的公钥比对，不一致答 `USIR_MATRIX_CROSS_SIGNING_MISMATCH`，本机什么也不改：服务器塞来的另一个账号的、或者以前那套身份的密钥都没用。读不出的备份密钥只让结果变成 `WithoutKeyBackup`。
- 真实实现（`core/usir-matrix/src/recovery.rs`）直接读写账号数据，用 SDK 的密码学，不经 SDK 的 `SecretStore`：它会自己再取一次密钥描述（检查和推导之间服务器可以换掉），写秘密时留着旧密钥下面的那份，也不能拿调用方已有的恢复密钥建新的密钥。恢复用 SDK 导入秘密包的方法（扫码登录用的那个），它不核对，所以先比对公钥。调试构建里 PBKDF2 推导一次要 8 秒，`core/Cargo.toml` 让 sha2、hmac、pbkdf2 在调试构建里也优化，降到 2 秒。做法、理由和升级 SDK 时要核对的地方见 [ADR 0010](../adr/0010-secret-storage-account-data.md)。
- 假实现有了全局账号数据、密钥存储和密钥备份：账号数据的样子和真实的一样，一致性测试两边都直接读改；密码学是假的；恢复密钥的写法和 SDK 一样（两边的单元测试互相核对）。每台设备记着自己持有哪一套交叉签名私钥；密钥备份只有版本和密钥，不存房间密钥。新的测试控制 `FakeMatrix::account_data` 和 `set_account_data`。
- 测试：一致性测试新增 10 个，假实现和本地 Synapse 都跑，Synapse 上一共 14 秒：`recovery_restores_cross_signing_on_a_new_device`、`recovery_keys_open_secret_storage`、`secret_storage_needs_the_app_parameters`（服务器改了参数：40 亿次、0 次、1000001 次、带小数、128 位、别的算法、太长的盐、没有校验值）、`enabling_recovery_needs_the_private_keys`、`enabling_recovery_again_starts_over`、`changing_the_recovery_secret_moves_every_secret`、`interrupted_changes_can_be_run_again`（两种中断的状态，其中一种在另一台没有私钥的设备上重做）、`key_backups_are_recovered`、`app_secrets_in_secret_storage`、`recovery_refuses_keys_of_another_identity`（把另一个账号的密钥存储抄过来）；`peers_see_the_master_key` 加上 `fetch_peer_cross_signing`。`MatrixHarness` 加了 `new_device`、`account_data`、`put_account_data`，`DevServer` 加了 `put_json`。
- 重置交叉签名见第六批，恢复以后从密钥备份取回房间密钥见第七批，更换密钥见最上面一项。

第四批：带历史的邀请（WP6 的社群批准新成员要用，处理 #214）、按 ID 取事件、举报用的会话导出。

- 接口（C2）：`invite` 不交出任何历史；新增 `invite_with_history(room, user, since)`，用密钥包（MSC4268）把这台设备见过在 `since` 或之后的消息里用过的会话交给被邀请人经交叉签名的设备，WP6 传“现在减保留期”，包就不再随频道的年纪变大。只在 `KeyRule::Community` 的房间里，永远不给创建者；私聊和没有规则的房间不交。`event(room, event)` 按 ID 向服务器取一个事件，能解密就解密，按房间的历史可见性显示（`shared` 时后加入的成员也能取到加入前的事件，`joined` 时取不到，答 `M_NOT_FOUND`）。`export_room_keys(room, events)` 给举报证据导出会话：每个会话一份，导出在所给事件里最早的那条消息的位置，格式是 Megolm 的会话导出格式（165 字节）；这台设备只从更晚的位置知道这个会话时答新的 `USIR_MATRIX_ROOM_KEY_INDEX_UNAVAILABLE`，宁可失败也不少交。
- C2 里新加的方法有默认实现，答 `Unsupported`（`USIR_CLIENT_UNSUPPORTED`），别的工作包的测试替身（WP4 的 `Federated`、WP6 的 `Flaky`）不用跟着改；替身要转给真实客户端的新方法，在用到时自己加上。真实客户端和 `FakeMatrixClient` 实现每一个方法，一致性测试会发现漏掉的。
- 真实实现：“见过被用到”的时间按会话存在加密存储里（同步和按 ID 取到的消息记服务器的时间，自己发的消息和从包里导入的会话记 `MatrixConfig::clock` 的时间）；建包时加密存储只给出截止时间之后用过的会话，带历史的邀请之外一个也不给。不改 SDK。做法、理由、已知的缺口和升级 SDK 时要核对的地方见 [ADR 0009](../adr/0009-history-key-bundles.md)。
- 实测 SDK 的一个行为：这台设备邀请别人或者加入之后，下一条消息换一个新会话（SDK 重新读成员列表时的预防措施）。一致性测试和假实现都照这个来。
- 假实现有了 Megolm 会话的模型（没有密码学）：每台设备在每个房间用自己的会话，收到密钥的设备从拿到它的那条消息的位置起能读；换会话的时机和真实的客户端一样；带历史的邀请、密钥包、按 ID 取事件和导出都按同样的规则。
- 测试：一致性测试新增 8 个，假实现和本地 Synapse 都跑：`events_by_id`、`invites_hand_over_history_only_when_asked`、`history_invites_leave_out_older_messages`、`members_who_joined_with_history_pass_it_on`、`history_invites_hand_over_messages_just_sent`、`history_invites_need_a_community_rule`、`room_key_exports`、`room_key_exports_need_the_earliest_index`；`direct_chats_keep_third_accounts_out` 加上按 ID 取不到第三个账号的事件。故意改坏代码复核过历史部分的测试会失败（ADR 0009）。`usir_testkit::devlogin::DevClock` 是对着开发服务器测试的客户端用的真实时钟。

第三批：资料字段（WP4 发布和核对身份声明要用，字段是 `org.usir.identity`）。

- 接口（C2）：`profile_field(user, field)` 读任何账号的资料字段，每次问服务器，别的服务器的账号由服务器经联邦去问；没有这个字段和没有这个账号都是 `None`（Synapse 对两者都答 404 `M_NOT_FOUND`）。`set_profile_field(field, value)` 写自己账号的字段，`None` 删除，删除没有的字段也算成功。`displayname` 和 `avatar_url` 不经它写（服务器会连带改写每个房间的成员事件，以后另有方法）。
- 服务器的限制照原样交回（`InvalidInput`，保留服务器的码）：值不能是 `null`（`M_INVALID_PARAM`），字段名最长 255 字节（`M_KEY_TOO_LARGE`，读和删也一样），整份资料的 JSON 最多 64 KiB（`M_PROFILE_TOO_LARGE`）。这些都在本地 Synapse 1.167 上实测过。
- 假实现按账号存一份资料，限制相同。
- 测试：一致性测试新增 `profile_fields_are_public`、`profile_fields_have_limits`；`usir-matrix/tests/devserver.rs` 的 `profile_fields_across_servers` 由 hs1 的账号写、hs2 的账号经联邦读到。`usir_testkit::devlogin::DevServer::second_from_env()` 给以后的联邦测试用（默认 `http://127.0.0.1:8009`，可用 `USIR_DEV_SECOND_HOMESERVER` 改）。

第二批：房间和成员的操作（WP6 的社群要用）。

- 接口（C2）：`join_via`（按 `public`、`restricted`、`knock_restricted` 的加入规则加入，带 `via` 服务器；受限规则拒绝时是单独的码 `USIR_MATRIX_RESTRICTED_JOIN_DENIED`，被拉黑这类拒绝仍是服务器的码）、`knock`（带理由，比如入群问题的答案）、`kick`、`ban`、`unban`（都带理由）、`room_state`（一次向服务器取房间的全部当前状态事件，带发送者和事件 ID）。
- 请求不再在 SDK 里重试：SDK 默认对 429 和 5xx 在真实时间上最多重试 15 分钟，现在失败立刻交回，429 带 `retry_after_ms`，调用方按 `Clock` 重试，界面也能显示“还在发”。
- 假实现模拟加入规则和权限等级（没有 `m.room.power_levels` 时创建者 100、其他人 0，踢人和拉黑要 50），邀请被拉黑的账号答 `M_BAD_STATE`，和 Synapse 一致。
- 测试：一致性测试新增 4 个，假实现和本地 Synapse 都跑：`restricted_rooms_let_in_members_of_the_named_rooms`、`knocking_asks_to_join`、`kicks_and_bans`、`room_state_lists_every_state_event`。`usir-matrix/tests/requests.rs` 用测试里的小服务器确认 429 和 502 都只发一次请求、受限规则的 403 换成自己的码而不带服务器的原文。

第一批：密钥接收者的规则。

- 接口（C2，`core/usir-types/src/matrix.rs`）：每个加密房间一条 `KeyRule`（不加密的房间后来也要有，见最上面一项），社群的房间是 `Community`（房间的创建者，也就是服务账号，永远收不到房间密钥），私聊是 `Direct { peer, master_key }`（只有登记的对方，而且只在它当前的主密钥是登记的那把时）。没有规则的房间不发任何房间密钥。新增 `set_key_rule`、`key_rule`、`members`（不收窄的成员列表），同步里的 `KeyRuleAlert`（创建者有带密钥的设备、私聊里多出的账号、对方的主密钥变了），错误码 `USIR_MATRIX_KEY_RULE_MISSING` 和 `USIR_MATRIX_PEER_KEY_CHANGED`。私聊里第三个账号的事件不交给调用方。
- 真实实现（`core/usir-matrix`）：包装 matrix-sdk 的状态存储和加密存储，前者让 SDK 挑收件人时只看到规则里的账号，后者在房间密钥发出之前核对每一台收件设备，不对就整个拒绝，什么也不发。不改 SDK。做法、理由和升级 SDK 时要核对的地方见 [ADR 0008](../adr/0008-key-recipient-rules.md)。
- 假实现（`usir_testkit::matrix::FakeMatrix`）按同样的规则发密钥、报告和过滤。
- 测试：Matrix 一致性测试新增 4 个，假实现和本地 Synapse 上的真实实现都跑：`messages_need_a_key_rule`、`community_creators_never_get_room_keys`、`direct_chats_keep_third_accounts_out`、`direct_chats_need_the_registered_master_key`。真服务器上的两个对抗测试直接检查创建者和第三个账号没有收到发送方的任何 to-device 消息。`usir-matrix` 的单元测试覆盖加密存储那一道的每种拒绝，其中“服务器替对方换身份”一项用真实的 `OlmMachine` 造出两套交叉签名身份。故意改坏代码复核过这些测试会失败，见 ADR 0008。

## 下一步

1. 整理存档以后要重新登录的，把原来加密库里的密钥交给新的登录，就不用恢复密钥了。WP4 来做（#1633 上说好的），WP3 看 `account/enter.rs`。
2. C2 的其余部分：身份变化的事件（WP4 要用；停下时不核对，写进新的私钥之前取消进行中的核对，见 ADR 0015）。
3. `DiagnosticsApi`（WP9 写第一版，WP3 审签名）。

2026-12-24 商定由 WP7 写、WP3 审的：二次验证、登录口令、注销账号、Google 和 Apple 登录，`SettingsApi` 的其余部分。

同一天商定由 WP8 写、WP3 审的：图片、语音和文件（上传、下载、存进手机，含社群和个人的头像），占用空间的统计和清理。

## 已经达到的验收标准

| 开发计划里 WP3 的验收标准 | 证据 |
| --- | --- |
| 1. 注册登录，收发文字、图片、语音和文件，重启后都在 | 整个 App 的核心库对着两台真的开发服务器走：邮箱注册和再打开 `core/usir-core/tests/devserver/account.rs::a_mail_makes_an_account_that_stays`，文字 `core/usir-core/tests/devserver/channels.rs::a_channel_says_what_has_happened`，图片和文件 `core/usir-core/tests/devserver/files.rs::an_image_goes_from_phone_to_phone`、`core/usir-core/tests/devserver/files.rs::a_file_comes_from_another_server`；语音在每晚的三台手机随机走里（`tests/e2e/wp8/three_phones.sh`）。计划里写的是“命令行客户端”：这些测试直接用 App 的核心库，做的就是它要做的事，所以没有另外写一个，空壳的 `usir-cli` 去掉了 |
| 2. 两种存档、两种 Matrix 客户端各过同一套测试 | 存档：`usir_testkit::archive::conformance`，SQLCipher 的另有随机的对照 `core/usir-store/tests/like_memory.rs`；Matrix：`usir_testkit::matrix::conformance`，真的那一边在 `core/usir-matrix/tests/devserver.rs` |
| 3. 存档里没有明文，密钥只经过 `SecretStore` | `core/usir-store/tests/archive.rs::the_files_are_encrypted`、`core/usir-store/tests/files.rs::nothing_on_the_storage_says_what_is_there` |
| 4. 不发已读回执和输入状态 | `tools/ci/app_requests.py`：核心库和整个 App 的测试跑完以后，看服务器记下的每一个请求，integration 流水线的最后一步 |
| 5. 房间密钥只给该给的人 | 见表格下面 |
| 6. 100 万条消息时的速度 | `docs/verification/08-local-archive.md`，标着待真机复核；手机上的由 WP9 的测量 App 量 |
| 7. 断网、重连、杀进程，消息不丢也不重复 | `core/usir-core/src/channels/tests/sending.rs::wherever_the_app_ends_a_message_goes_once`，随机的 `core/usir-core/src/channels/tests/sending/random.rs::whatever_happens_each_message_goes_once`，真的服务器上 `core/usir-core/tests/devserver/channels.rs::what_was_written_goes_once_although_the_app_is_closed`；私聊的由 WP5 测 |
| 8. 账号没有了，存档还打得开、导得出 | `core/usir-core/src/account/tests.rs::a_deleted_account_says_so`、`core/usir-core/src/online/tests/standing.rs::the_operator_stops_an_account`、`core/usir-core/src/online/tests/backups.rs::a_backup_has_what_the_phone_has` |
| 9. 附件先预留、再声明、最后确认；100 MB 的文件多占不到 50 MB 内存 | `core/usir-testkit/src/server_api/conformance/media.rs::only_the_declared_file_gets_there`、`core/usir-testkit/src/server_api/conformance/media.rs::only_its_own_message_confirms_a_file`；内存 `core/usir-core/tests/devserver/large_files.rs::a_file_takes_little_memory`，流水线里是 32 MB，多出来的不许到一半；2026-12-30 在开发机上用 100 MB 跑过，传上去多 4 MB，取回来多 2 MB |
| 10. 往回翻到保留期、到自己加入的时候就停 | `core/usir-core/src/channels/tests/gaps.rs::nothing_is_asked_for_that_the_server_has_deleted`、`core/usir-core/src/channels/tests/gaps.rs::nothing_is_asked_for_from_before_the_account_came` |
| 11. C1 里自己的每个函数都有测试，绑定和 Mock 一致 | `app/test/host_core/`（真的核心库）、`app/test/mock_core/` 和 `core/usir-ffi/src/session/tests/`；绑定由流水线的 bindings 一项核对。会话里的 `loadNewer` 和 `transferProgress` 要有账号才用得上：里面的一层在 `core/usir-ffi/src/conversation/` 测，整个 App 对着真的服务器时也会用到（`app/test/three_phones/`、`app/integration_test/two_people_test.dart`） |

第 5 条（密钥接收者的对抗测试）：社群的创建者收不到房间密钥，它有带密钥的设备时报告；私聊里的第三个账号从双方都收不到房间密钥，它的消息也不交给双方；没有规则的房间不发任何密钥；对方的主密钥和登记的不一致时不发，接受新密钥之后才发；历史密钥包同样只给社群的成员、永远不给创建者，私聊不交出历史。证据：`usir_testkit::matrix::conformance` 里第一批的 4 个测试和 `invites_hand_over_history_only_when_asked`、`history_invites_need_a_community_rule`，在 CI 的 `test`（假实现）和 `devserver`（本地 Synapse）两项里运行；`usir-matrix/src/key_rules.rs` 的单元测试，包括 `peers_get_room_keys_only_on_devices_of_the_registered_key`。WP5 的 #340 在私聊模块里也对着本地 Synapse 测了一遍：运营者关掉服务器的两人规则、把第三个账号拉进按模板建的私聊，它拿不到房间密钥，它的消息不交给双方，双方都收到警报（`core/usir-dm/tests/devserver.rs`）；改 `KeyRule` 的过滤或者 `ExtraMember` 警报时也要让它通过。

## 没有解决的问题

- 更换密钥收尾取得回来的只是这台设备同步过的房间的会话，它登录之前就离开的房间的会话随旧版本删掉（WP4 在更换密钥的说明里写了这一点）。先下载一次整个备份拿到房间 ID、再逐个房间取回，能把它们也移过去，代价是多下载一遍整个备份；计划和 WP4 都接受了现在的做法，所以不做（ADR 0010 的“考虑过而没有选的做法”）。从 `reset_key_backup` 到 `finish_key_rotation` 返回之间丢了这台设备，还没传进新版本、旧版本里也没有的会话别的设备取不回（WP4 的威胁模型草稿记作 R15）。
- `reset_key_backup` 只把“旧版本的上传请求在新版本建好之后才到服务器、SDK 连新版本一起停传”缩小到正好那时结束的一次同步，没有完全排除；碰上了更换密钥收尾答 `USIR_MATRIX_BACKUP_UPLOAD_STOPPED`，什么也不丢，再 `recover` 一次或者重开客户端。
- `reset_key_backup` 新建了版本、存密钥时失败又没有重做的话，密钥存储里没有当前版本的密钥：别的设备 `recover` 只答 `WithoutKeyBackup`，读不了当前版本；更早的那一版，拿着口令用 `restore_room_keys_with` 还取得回来（ADR 0010 第 21 条）。更换密钥收尾这时什么也不删，先要重做 `reset_key_backup`（ADR 0010 第 17 条和“影响”）。
- 没有取回过的旧备份版本留在服务器上：过渡秘密丢了或者坏了、旧的备份密钥读不出来时，用不了的旧版本没有人去删（以前按 Synapse 的版本号删，去掉了，理由见 ADR 0015）。
- 带历史的邀请：一次最多往回翻 10 万条加密消息，保留期很长又离线很久的繁忙频道，第一次邀请可能交不全（ADR 0009 的“已知的缺口”）。

## 正在等什么

- 私聊规则的使用：WP5 每次启动后给登记的私聊设 `KeyRule::Direct`，这不挡 WP3 的其余工作。

## 需要的真实凭据

无

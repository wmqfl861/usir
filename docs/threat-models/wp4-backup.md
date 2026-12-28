# WP4 威胁模型：备份文件

- 负责方：wp4
- 范围：备份文件 `usir-backup-v1` 的导出、打开、导入和只读打开，和不加密的联系人和社群清单（T26、R9）。密钥身份的密钥文件是只有清单和种子两项的备份文件，下面说备份文件的地方都包括它。面对面迁移传的是同一份正文，导入的规则也一样；两台手机怎样互相认出来、旧手机上的六位数字和逐步的做法见 [wp4-migration.md](../protocol/wp4-migration.md)，它们的威胁在 [wp4-links.md](wp4-links.md) 的 T4 到 T7、T20 到 T24。
- 依据：C7 的 [backup.md](../../contracts/formats/backup.md)、[identity.md](../../contracts/formats/identity.md)、[sealed-record.md](../../contracts/formats/sealed-record.md)；C2 的存档和各模块的导入（`core/usir-types/src/archive.rs`）；审核线程 2026-12-22 的两次评审：对草稿的（重要 2 条、一般 5 条、建议 12 条），连同它只照文字另写的一套读写程序和两个测试；对第二版的（2 处）。
- 日期：2026-12-28

## 要保护的资产

| 编号 | 资产 | 为什么要紧 |
| --- | --- | --- |
| S1 | 备份里的种子、交叉签名私钥、备份密钥和记录密钥 | 一次就是全部：有种子就能以这个身份登录、签声明、更换密钥；常规账号的交叉签名私钥，和服务器串通就能冒充本人 |
| S2 | 备份里的聊天记录和房间密钥 | 他所有的历史 |
| S3 | 正在用的存档：私聊对方的登记、对联系人的记忆、等着发出去的消息、管理员手头的活儿、设置 | 收进一份假的，手机就会以用户的名义发消息，把消息加密给别人，替管理员邀请人 |
| S4 | 备份以后打得开 | 旧手机可能已经不在了，这是唯一的一份，直连的聊天记录服务器上也没有 |
| S5 | 手机的内存、存储空间和时间 | 文件可以是别人给的，图片可以有几个 GB |
| S6 | 隐私：这是谁的备份，什么时候导出的 | 文件会放在网盘、U 盘和聊天里 |

## 参与方和信任边界

```text
旧手机（导出）──文件──> 网盘、U 盘、聊天 ──文件──> 新手机（导入，或者只读打开）
任何人 ──自己写的文件，连同密码──> 用户的手机
用户的服务器：导入时答账号现在的主公钥和备份的版本；身份上不可信，同 wp4-identity.md
```

- 核心库和旧手机：可信。解密之后的正文不写到磁盘上。
- 存放和转交文件的地方：不可信，看得到、改得了、换得了文件。
- 写文件的人：文件里除了种子和私钥，什么都由他定，包括密码、账号和时间。
- 联系人和同一个频道里的人：存档里每条消息的内容由发它的人定。

## 攻击者和他们的能力

| 编号 | 攻击者 | 能做什么 | 假设做不到的 |
| --- | --- | --- | --- |
| A | 服务器运营者（同 [wp4-identity.md](wp4-identity.md)） | 换掉账号的主公钥和备份的版本，和下面的人串通 | 伪造签名 |
| D | 拿到旧种子的人（同 wp4-identity.md） | 写一份种子和更换链都对的“更换密钥之前的备份” | 拿到更换之后的种子 |
| E | 其他用户 | 发内容古怪的消息；写一份文件，填上用户的账号，连同密码一起给他，说“这是你的聊天记录” | 拿到用户的种子或者私钥 |
| F | 拿着解了锁的手机的人 | 打开 App，点导出 | 过 App 锁 |
| J | 拿到备份文件的人：网盘的运营者，捡到 U 盘的人 | 离线猜密码，次数不限；改、截断、拼接文件再放回去 | 不猜密码就读到内容 |

## 威胁、应对和测试

Rust 的测试在 `core/usir-security`：`tests/backup.rs` 用全部样例，`src/backup/` 和 `src/password.rs` 各有单元测试，`src/provider/tests/moving.rs` 把一个账号从一台手机整个搬到另一台，`src/contacts/tests.rs` 是对联系人的记忆怎样并到一起。Python 的参考实现是 `tools/testvectors/wp4/backup_ref.py`，不依赖它的另一套读法在 `tools/tests/test_testvectors_wp4.py`。样例在 `contracts/testvectors/backup/`，下表只写样例的 `id`。

| 编号 | 威胁 | 攻击者 | 应对 | 测试 |
| --- | --- | --- | --- | --- |
| T1 | 猜密码 | J | 密码至少 12 个字符，按规范化之后的数，全是数字和只有一两种字符的不接受；导出的页面给一个“替我生成”，生成的密码有 86 位；Argon2id 用 128 MiB 内存、3 轮，每个文件一份新的盐。剩下的是 R1 | `password.json`（`export`、`eleven`、`twelve`、`eleven-and-spaces`、`digits-only`、`two-characters` 等）；Rust `a_new_file_needs_a_good_password_and_gets_a_new_salt`、`a_generated_password_has_every_letter_as_likely_as_the_others`、`an_export_uses_parameters_that_a_reader_accepts` |
| T2 | 改文件的内容，截断，调换、重复或者拼接几份文件里的块，让用户收下假的或者残缺的内容 | J | 每一块都认证，随机数里有序号和“是不是最后一块”，每个文件的密钥不同；先认证再用；文件头由校验值认证；没有读到最后一块就不算完整，App 先把整个文件读一遍再开始导入 | `file.json` 的 `changed-*`、`cut-*`、`chunks-swapped`、`chunk-twice`、`first-chunk-missing`、`header-of-another-file`、`byte-after-the-end`、`last-chunk-empty`；Rust `a_damaged_file_brings_what_is_before_the_damage`（用户没有同意之前什么也不收，同意了也只收坏掉的地方之前的） |
| T3 | 一个文件用两个密码打开，得到两份不同的内容；或者用一个特别构造的文件，一次试很多个密码 | E | ChaCha20-Poly1305 自己不保证一份密文只对应一把密钥，所以文件头里放校验值：由密码和文件头的前 39 个字节派生，对不上就不往下读 | `changed-check-value`、`changed-last-byte-of-the-check-value`、`another-password` |
| T4 | 文件头里写很大的 Argon2id 参数，把手机的内存或者时间耗尽 | E | 先查范围再算，内存、轮数和两者的积都有上限；内存要不到时报错，不崩溃 | `memory-too-large`、`memory-of-32-bits`、`too-much-work`、`work-over-32-bits`；Rust `parameters_outside_the_range_are_refused` |
| T5 | 把自己写的文件冒充用户的备份。照单全收的话：伪造的待发消息以用户的名义自动发出去；假的登记和“当面核对过”让消息加密给别人；管理员的手机替他没批准过的人发频道邀请；设置被改掉；常规账号的备份密钥被换成写文件的人的，以后的房间密钥都传给他（评审重要 1，前一条有测试演示） | E，常规账号的备份密钥要加 A | 密码和清单都不算证据。只有种子或者交叉签名私钥是本人的，才全部导入；判断在读到存档之前。别的一律只能作为只读存档打开，和正在用的存档分开放。没有登录、登录着别的账号也一样 | Rust `a_key_identity_knows_its_own_backups_by_the_seed`、`another_account_is_never_ones_own`、`a_regular_account_knows_its_own_backups_by_the_master_key`；`body.json` 的 `chain-with-the-root-seed`、`chain-of-another-identity`、`secrets-without-a-seed`、`identity-of-a-regular-account`；一条也没有收进来，只读的那份里只有会话、消息，和写着社群、成员叫什么的记录 `a_backup_of_somebody_else_is_only_read`；界面用的那一层也这样认：`core/usir-ffi/src/backup/tests.rs` 的 `the_login_says_whose_a_file_is`；只收用户同意过的那一种，开始导入时再认一遍 `core/usir-core/src/online/tests/importing.rs` 的 `only_what_the_user_agreed_to_is_taken` |
| T6 | 拿着旧种子的人写一份“更换密钥之前的备份”：种子和链都对，登记是假的，或者说谁当面核对过，或者把编出来的话写成对方说过、已经核实 | D | 种子是本机的链上更早的一把时，用户确认之后只要房间密钥、会话、未读数和消息；登记、记忆、设置、种子和密钥都不要，会话的 `data` 换成空对象（私聊的登记写在那里面，WP5），这些私聊按只从服务器恢复处理（`Registration::Lost`），先问用户再发。里面的消息一律当作没有人担保是谁发的，存进本机时加上标记，界面上看得出来自更换密钥之前的备份（第二版评审）。加不上标记的不收。问过用户之后、开始导入之前又更换了密钥的，来历再认一遍，不同就停下 | Rust `a_key_identity_knows_its_own_backups_by_the_seed`（更早的种子是 `BeforeRotation`）、`a_backup_from_before_a_rotation_brings_only_messages` |
| T7 | 更换密钥之前的主密钥、备份密钥和记录密钥随备份回到手机上，再写进新口令的密钥存储，或者服务器把账号的公钥摆回旧的，手机接着用旧的 | D 加 A | 密钥只从本人的（种子就是当前的）那一档导入；导入之后也照“更换密钥的做法”的总规则，不写到新口令的密钥下面。三把私钥要推出的公钥就是账号现在的那一套，不是就一把也不导入，备份密钥和记录密钥跟着三把走；记录密钥还要写明属于这一套的主公钥（sealed-record.md）。导入是换一套私钥，前后清掉以前的信任（wp4-identity.md T30） | Rust `a_backup_from_before_a_rotation_brings_only_messages`（一把也没有交给 C2）、`the_key_of_the_key_backup_comes_after_a_reset`（重置之前的三把和记录密钥都不要，备份密钥还是账号现在的才要）；C2 的一致性用例 `core/usir-testkit/src/matrix/conformance/backup_file.rs`（WP3） |
| T8 | 联系人或者频道里的人发一条读不回来的消息，以后导出的备份整份都打不开（评审重要 2，有测试演示） | E | 一行读不出来只丢那一行，最后告诉用户有几条；写的一方每写一行先照读的办法读一遍，读不出来的不写，导出完就告诉用户，那时旧手机还在。图片和文件也一样：在手机上坏了的、文件里写得不对的，各只少那一个。收消息时也限制嵌套的层数：私聊 16 层（WP5），频道由 WP3 和 WP6 定 | `line-128-deep`、`line-not-utf-8`、`line-with-two-keys`、`value-not-an-object`；`file-not-json`、`file-cut-short`、`piece-too-short`；Rust `a_line_that_cannot_be_read_back_is_not_written`、`a_file_that_cannot_be_read_costs_only_itself`、`a_file_that_is_not_whole_costs_only_itself` |
| T9 | 正文写得不合规矩，让两个读取程序得出不同的内容，或者把文件写到不该写的地方：绝对路径、`..`、链接、重名、补零里藏内容、大小写成负数 | E | tar 只有一种写法：读的一方照名字和大小把头重写一遍，逐字节比较；名字的字符有限；认识的几项按固定的顺序各出现一次；读出来的内容只进存档，不按名字写文件。清单、种子和密钥按严格的规范 JSON 读 | `tar.json` 的 `refuse` 57 条；`body.json` 的 `manifest-twice`、`secrets-before-identity`、`archive-number-*`、`manifest-duplicate-key`；Python `test_the_tar_files_of_backups_agree_with_a_second_reader_and_tarfile` |
| T10 | 用很大的一项或者很多不认识的名字占满内存 | E | 不压缩，读出来的不会比文件大；认识的一项最多 8 MiB，看到大小就拒绝；不认识的边读边丢，名字最多记 100 个；图片和文件切成 1 MiB 的片，一片一片写下去，内存里不攒一整个文件。只读打开时在内存里记下每个文件在哪里，一个约五十个字节，最多记 100 万个；一条消息塞了再多文件，也只拿头几个去问它要不要，消息不用读那么多遍 | `item-of-8-mib`、`item-over-8-mib`、`unknown-item-over-8-mib`、`piece-over-one-mib`、`piece-over-8-mib`；Rust `the_size_of_an_item_is_checked_before_its_content`、`changed_bodies_are_read_or_refused`（4000 份随机改过的正文，不崩溃）、`it_holds_only_so_many`、`a_message_gets_no_more_than_the_first_of_each_kind`、`long_descriptions_come_one_by_one` |
| T11 | 拿着解了锁的手机导出一份，自己定密码 | F | 设了 App 锁的先过 App 锁，没有设的用手机自己的解锁验证，再选密码；另存密钥文件、查看或者准备新的密钥同样（C1 `security.rs` 的“The app lock”列出了全部） | App `app/test/features/backup/export_backup_page_test.dart`：nobody else can export the account |
| T12 | 用户拿别人给的文件登录，登进的是别人的账号，以后写的话对方都看得到 | E | 登录之前显示是哪个账号，写明别人给的文件不要用来登录；登录以后服务器答的账号要和清单里的一样 | `app/test/features/keys/key_file_test.dart`（“shows whose account it is first”）；账号的比较随 C1 的登录补 |
| T13 | 从文件看出是谁的、什么时候导出的：密钥文件常常放在网盘和邮箱里 | J | 文件头里没有账号 ID 和时间，默认的文件名里也没有；看得到的只有大小，密钥文件只有几 KB，看得出它是密钥文件 | 文件头的写法由 `seal` 的 4 条逐字节定住；默认的文件名：`app/test/features/keys/key_file_test.dart`（“is a backup once it has been read back”） |
| T14 | 更新的 App 写的文件，旧 App 当成坏文件，用户就把它删了；或者悄悄漏掉读不懂的部分 | — | `newer_format` 和 `unsupported_version` 单独报，请用户更新 App；不认识的项、种类和秘密跳过，导入之后告诉用户更新了再导入一次，重复导入不会重复 | `version-10`、`version-2`、`unknown-items`、`unknown-kinds`、`unknown-secret` |
| T15 | 自己的旧备份里有还没送达的消息，换了手机自己发出去，对方收到半年前的话，或者后来删掉的话 | — | 从备份文件来的待发消息停在“待发送”，用户点了才发；面对面迁移是现状，照旧自动发（WP5，第三阶段） | 从哪里来的如实告诉私聊引擎：Rust `the_direct_chats_take_their_own_rows`；停下来等用户随 WP5 的私聊引擎补 |
| T16 | 只读打开别人给的文件时联网：取里面写的图片地址、做链接预览，对方就知道是谁、什么时候打开的 | E | 只读存档不联网，装在另一个存档里，账号的种子和密钥都不留。文件里写的地址不交给界面：成员没有头像；图片和文件只取备份文件里带着的，没有的就是“已经不在了”，点了也不去下载；要联网的事一律不做，缺着的一段也不去补 | 分开存放：Rust `a_backup_of_somebody_else_is_only_read`；核心库交给界面的：`core/usir-ffi/src/conversation/archived/tests.rs` 的 `a_channel_shows_who_is_who_without_pictures`、`a_chat_shows_as_it_was`，图片只从文件里来 `the_pictures_come_from_the_file`；界面打开、列出和阅读存档的代码里没有能联网的东西，每一页写明它是存档、证明不了什么：App `app/test/checks/source_rules_test.dart`、`app/test/features/backup/archive_page_test.dart` |
| T17 | 备份里的声明被当成签好留着的那一份再发布，绑回早就不用的主公钥 | D、E | 只取它的 `ts`，而且要由文件里种子的密钥签名、链相同；原样再发布的只有本机存档里的那一份，那条记录登记成不带走 | `declaration-not-an-object`；Rust `the_next_declaration_is_later_than_the_one_in_the_backup`（别的链的不算） |
| T18 | 自己的旧备份里，私聊的登记比服务器上的对方记录旧，导入之后又把消息加密给对方早就换掉的主公钥 | —，拿着对方旧密钥的人 | 会话的 `data` 和各模块的记录不直接写进存档，交给私聊引擎（第二版评审；规则是 [backup.md](../../contracts/formats/backup.md)“私聊怎样并进来”）：用户在这台手机上确认过的、晚确认的算数，旧备份改不回去；算数的那一把和对方现在的不同，什么都不发，先问用户。新手机上除了旧备份什么都没有，服务器又和拿着旧密钥的人串通、重新拿出旧的那一把时，靠服务器上的对方记录认出来：导入以后引擎把它读一遍，里面写明用户后来确认过的算数。服务器连这份记录也扣下，就认不出来（[WP5 的威胁模型](wp5-dm.md) R18） | 都从引擎那里过，一行也没有直接写进去：Rust `the_direct_chats_take_their_own_rows`；WP5 的 `which_of_two_registrations_counts`、`an_identity_that_the_user_confirmed_on_the_new_phone_counts`、`an_old_backup_undoes_nothing_on_the_phone_that_wrote_it`；和对方记录比较：WP5 的 `tests/engine/restored.rs::an_old_backup_learns_from_the_record_what_the_user_confirmed_since`、`a_record_from_before_the_backup_gives_way_to_it` |
| T19 | 本人的旧备份让正在用的手机退回旧的加密身份：三把私钥被人拿走，用户重置了加密身份；服务器重新拿出重置之前的那一套，再放一台用旧私钥签好的设备进来，用户为了找回聊天记录导入自己的旧文件，手机就用回旧的那一套，什么也看不出来，之后的消息那台设备读得到（审核线程对 #603 的评审，重要 1，在真的 Synapse 上跑出来过） | A 加拿到旧私钥的人 | 这台手机认过自己的加密身份的，文件里的三把必须就是它认过的那一套，不管服务器给出什么；认过哪一套由 C2 自己记，不问服务器。还没有认过的新手机是 R2 | C2 的 `import_private_keys`（WP3 的 #603）；Rust `a_backup_from_before_a_reset` |
| T20 | 自己的旧备份把用户在这台手机上做过的决定改回去：对方早就换掉的主公钥又成了“确认过”“当面核对过”的，拿着它的人和服务器一起就能冒充对方 | A 加拿到对方旧密钥的人 | 用户在这台手机上做的决定不因备份改变；别处的决定按时间，晚的算数。“当面核对过”只有配着账号认可的、而且还在用的主公钥才要。备份只会让核对的结论更严，或者补上这台手机不知道的（[backup.md](../../contracts/formats/backup.md)“联系人的记忆”） | `src/contacts/tests.rs` 的 `the_later_decision_from_elsewhere_counts`、`verified_in_person_comes_along_while_it_is_used`、`the_same_decision_counts_for_the_most_it_says`；`joining_keeps_its_promises_on_every_way` 是随机走法：三台手机各自核对、确认、扫码、读对方记录、导出，再互相导入，两边都不放行的，合起来也不放行 |
| T21 | 抢在导入之前：新手机刚登录，服务器先给它看对方旧的链，或者换上自己的主公钥，让它记成第一次见到，指望导入之后以手机上的为准 | A，拿到对方旧密钥的人 | 第一次见到什么也说明不了，给备份里的决定让位，之后的结论和先有备份时一样；因此变了的，照常告诉用户 | `a_first_sight_gives_way_to_a_backup`、`a_change_that_the_new_phone_could_not_see_is_told` |
| T22 | 导入到一半停下（App 被系统结束，用户取消），会话在，对它的对方的记忆却不在，手机当成没见过这个人 | — | 联系人的记忆写在第一个会话之前；一批一个事务，只补没有的，从头再来结果一样；图片和文件完整了才归到消息名下，半个的不留。导入的时候别的模块都停着，谁也不会凭着只有一半的记忆发消息 | `an_import_can_stop_at_any_point`、`an_import_of_files_can_stop_at_any_point`、`the_direct_chats_take_their_own_rows`；整个 App 在每一段停下，`core/usir-core/src/online/tests/importing.rs` 的 `an_import_stops_when_it_is_told_to`、`an_import_ends_with_the_login_and_with_the_app` |
| T23 | 备份里的某条记忆写坏了，或者不是任何手机写得出的样子（根密钥推不出根 ID，账号不属于它），收进来以后每次核对都出错 | — | 写法和归属都查过才要，不对的只丢那一条，计入没有读出来的条数 | `a_memory_that_cannot_be_one_is_left_out`、`what_cannot_be_taken_is_counted` |
| T24 | 文件里一处写得古怪，整份就看不成：会话列表或者会话的页面打不开，App 崩溃。比如一条消息的时间晚到写不成日期，社群的记录缺了一半 | E | 读不出来的只算少了那一处：名字没有就空着，会话和别的消息照样列出来；写不成日期的时间，那一行不收；坏了的图片只是它自己看不成。图片先看有多大再交给界面，和账号自己的走同一段代码 | `core/usir-ffi/src/backup/tests.rs` 的 `no_record_keeps_the_conversations_from_the_user`，`core/usir-ffi/src/conversation/archived/tests.rs` 的 `no_message_keeps_the_others_from_the_user`（各 2000 份随机改过的内容）、`a_damaged_picture_stays_damaged`；`created-after-the-last-date`；Rust `a_line_with_a_field_that_is_not_right_is_no_row`；`core/usir-core/src/backup_files/attached/tests.rs` 的 `a_damaged_picture_costs_only_itself`、`a_backup_cut_short_has_the_pictures_before` |
| T25 | 看过的文件留在手机上：别人的手机上打开看完，内容还在里面 | F | 读出来的消息放进一个单独的、加密的存档，密钥只在内存里，哪里也不存；页面关掉就删，App 被系统结束的，下次启动时删。图片和文件不另外写到磁盘上，要看时从备份文件里读，那份文件本来就是加密的 | `core/usir-ffi/src/conversation/archived/tests.rs` 的 `an_archive_goes_with_the_last_page`，`core/usir-ffi/src/backup/tests.rs` 的 `a_task_that_is_stopped_leaves_nothing`、`what_an_open_file_left_behind_goes_with_the_next_start` |
| T26 | 联系人和社群的清单（[contacts.md](../../contracts/formats/contacts.md)）说的和手机上的不一样：给自己起名字的人放进换行，名字下面就多出一个假的联系人；名字里改变文字方向的字符让旁边的链接看起来是另一个；清单把人引到对方早就换掉的、或者用户没有接受过的密钥上 | E、A | 名字去掉换行、别的控制字符和改变文字方向的字符，一个联系人一段，链接总在最后一行。名字本身可以是一条链接，看文本的程序会让它也点得动；它只能把人引到对方自己选的地方，和他把自己的链接换掉一样，所以不拦。链接里的主公钥是私聊登记的那一把，密钥身份的当前密钥只取用户接受过、绑定的就是这把主公钥的那份声明里的，对不上的只写账号 ID。不问服务器 | `core/usir-core/src/online/contacts.rs` 的 `a_name_does_not_make_another_contact`，`core/usir-core/src/online/tests/contacts.rs` 的 `the_contacts_and_communities_are_written_down`；Rust `a_kept_link_names_what_the_user_accepted` |
| T27 | 把编出来的图片放到一条真的消息底下：拿着旧种子的人写一份“更换密钥之前的备份”，里面的图片写着属于对方真的发过的那条消息，看起来就像对方发了这张图；那条消息自己没有标记，界面上看不出来。绕一圈也一样：编的消息和图片先进了用户的一台手机，在那里带着标记；用户再从那台手机导出，或者当面迁移，那就是他本人的备份了，到了有真的那条消息的手机上，图片还是挂到真的底下。服务器从密钥备份里给出的、来历不明的消息也走得通这条路 | D、A | 备份和迁移里的每个文件都说明它的消息在写它的手机上有没有人担保（`unproven`），只归到不比那时更可靠的消息名下。更换密钥之前的备份，不管它自己怎样说，里面的文件只归到从这样的备份来的、带着标记的消息名下。有人担保的那条消息后来到了、代替没有的那一条时，原来那条的文件，内容不一样的和从更换密钥之前的备份来的，由存档一起删掉。已经有完整的文件的消息，哪一种备份都不换掉它；私聊里只认消息自己的 `id`，不按 `event_id` 找，那是服务器起的 | Rust `files_from_before_a_rotation_go_only_to_messages_from_there`、`files_go_to_no_message_that_is_more_certain`、`what_the_new_phone_is_not_certain_of_comes_again`、`whole_files_stay_and_others_make_way`、`a_file_finds_its_message_by_the_event_in_a_channel_only`；两种存档的共用用例 `core/usir-testkit/src/archive/conformance/files.rs` 的 `made_up_files_do_not_get_to_the_message_itself`、`files_of_a_message_in_doubt_stay_when_it_is_the_same` |
| T28 | 图片和文件比手机剩下的地方还多：导入把手机占满，聊天记录写不进去，App 和别的 App 都用不了；或者导出了半天才说放不下 | — | 图片和文件放在最后，聊天记录先收完。收每一个以前先看放得下放不下，手机上至少留 200 MB；放不下就停在那里，收下的留着，腾出地方再导入一次，只补还没有的；页面写明消息都在了，用户不会以为记录丢了。说明里写的 `size` 只用来算，不照它先占地方，后来的和它不一样的那一个不要。导出时写到图片以前先看剩下的够不够，不够就问用户：腾出地方，或者这一次不带它们 | Rust `a_full_storage_ends_an_import_after_the_messages`、`a_piece_of_another_length_is_a_mistake`；`core/usir-core/src/backup_files/tests.rs` 的 `the_pictures_come_last`、`pictures_that_do_not_fit_are_not_begun`；App `app/test/features/backup/export_backup_page_test.dart`、`app/test/features/backup/backup_file_page_test.dart`、`app/test/features/moving/migration_page_test.dart` |
| T29 | 用户打开别人写的备份文件看了一眼，里面编的图片混进他自己的聊天：App 把小图留在内存里，按会话和消息的编号找；写文件的人把编号写成和他那段私聊里某条消息一样的，用户回到自己的聊天，那条消息下面就是编的那张图，看不出来路。反过来，只读的那份里会看到账号自己的图 | E | 存档每打开一次，App 都给它另起一个名字，留着的小图只在这一次里用；核心库里两边本来就是分开的，谁也不从对方那里读 | App `app/test/features/backup/archive_page_test.dart`（“keeps its pictures out of the account”） |

## 接受的剩余风险

- R1 拿到文件的人可以一直猜密码。128 MiB 内存让每一次都要花时间，密码短或者常见还是猜得出来。旧的备份收不回来：密码泄露之后换个密码再导出没有用，要更换密钥（常规账号重置加密身份、换掉恢复密钥）并删掉旧的文件。导出的页面写明。
- R2 还没有认过自己加密身份的新手机，只能和服务器给出的那一套比。服务器重新拿出重置之前的那一套，用户导入自己的旧文件，手机就用回旧的（T19），密钥身份也一样；常规账号还有一种，服务器和写文件的人串通，先把账号的主公钥换成他的，他写的文件就会当成本人的（T5）。先用另一台手机核对过，或者用重置之后新的恢复密钥恢复过的，不受影响；密钥身份只重置过的见 wp4-identity.md 的 R17。和 [wp4-links.md](wp4-links.md) 的 R2 是一类。
- R3 知道密码的人什么都读得到，还能冒充本人。所以备份文件不能用来把聊天记录给别人看，页面写明。
- R4 只读存档证明不了里面的话真有人说过，它只是一份文件。
- R5 种子（常规账号的交叉签名私钥）已经泄露而用户还没有更换时，拿着它的人写得出“本人的”备份。他这时本来就能登录和冒充。更换之后，他写的只算更换之前的（T6）。
- R6 更换密钥之前的备份里，聊天记录是真是假分不出来：拿着旧种子的人写得出一份。用户确认时写明这份备份是更换密钥之前导出的，导入之后里面的消息一直标成没有人担保是谁发的（T6）。
- R7 解密之后的内容在内存里。种子、私钥、派生的密钥和 Argon2id 用过的内存用完清零；JSON 解析时和缓冲区变长时留下的旧副本清不掉。
- R8 当面核对没有记下时间。这台手机上当面核对过的链，别的手机见过两条走向不同的更换（有一把密钥已经泄露），导入时不带过来，因为分不出哪个在先：它在核对之前的话，核对已经了结了。真是之后的，这台手机下次核对时按普通的更换请用户确认，不是直接警告。
- R9 联系人和社群的清单不加密，拿到它的人看得出用户认识谁、在哪些社群里：需求要它不用 App 也读得出来。导出之前的页面写明。里面不写用户自己的账号 ID，也不写屏蔽了的、还没有回答的，和从社群的成员列表里请求、对方还没有接受的人。
- R10 两条都来历不明的消息，编号相同，内容却可能不一样，备份里的说明看不出这一点。所以一条编的消息的图片，随备份到了另一台手机，会归到那里同样来历不明的一条名下；以后又有一份备份带来有人担保的、和那边内容相同的一条，图片就留在它底下了。要做成，得让服务器先在一台手机上放进一条编号和真的相同的消息，用户又把两台手机的备份接连导入到第三台（T27）。在最后一步之前，那条消息一直标着来历不明。

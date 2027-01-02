# WP4 威胁模型：从服务器恢复，和旧手机验证

- 负责方：wp4
- 范围：新手机登录之后，把加密身份、密钥备份和记录密钥取回来的几种做法：旧手机验证（设备核对），恢复密钥，恢复密码，密钥身份由种子打开的密钥存储。密钥身份恢复时用哪条链、发布哪份声明见 [wp4-identity.md](wp4-identity.md)；从备份文件和面对面迁移恢复见 [wp4-backup.md](wp4-backup.md) 和 [wp4-links.md](wp4-links.md)。
- 依据：C2 的 `core/usir-types/src/verification.rs`（旧手机验证的步骤和状态）和 `crypto.rs`（密钥存储和密钥备份）；[ADR 0010](../adr/0010-secret-storage-account-data.md)、[ADR 0013](../adr/0013-senders-by-device-key.md)；C7 的 [identity.md](../../contracts/formats/identity.md)、[sealed-record.md](../../contracts/formats/sealed-record.md)；Matrix 规范的设备核对 `m.sas.v1` 和密钥存储 `m.secret_storage`。
- 日期：2026-12-24

## 要保护的资产

| 编号 | 资产 | 为什么要紧 |
| --- | --- | --- |
| S1 | 三把交叉签名私钥 | 有了它们就能给自己的设备签名，联系人和频道把以后的消息都加密给它，写出来的话也算本人的 |
| S2 | 密钥备份的密钥，和备份里的房间密钥 | 服务器上还留着的全部加密历史 |
| S3 | 记录密钥 | 读得到、写得出私聊对方是谁的登记 |
| S4 | 账号的加密身份给设备的签名 | 签过的设备就是本人的设备，不拿私钥也收得到以后的消息 |
| S5 | 恢复得回来 | 旧手机可能已经不在了 |
| S6 | 有人插手时用户看得出来 | 不然他会再试一次，直到成了 |

## 参与方和信任边界

```text
旧手机 ──设备之间的消息──> 服务器 ──> 新手机
   └───────── 用户的眼睛：两边的七个表情 ─────────┘

用户记着的恢复密钥或恢复密码 ──> 新手机 <──密文── 服务器上的密钥存储和密钥备份
```

- 两部手机上的核心库：可信。
- 服务器：不可信。账号有哪些设备、它们的公钥是什么、身份的公钥是哪几把都由它说；设备之间的消息经过它，没有加密的它编得出来，连是哪台设备发的也由它写；它可以扣下、重放、调换顺序。
- 用户：两部手机都在他手里，看得到两边的表情。
- 账号里登录着的别的设备：账号的加密身份签过的才算自己人。

## 攻击者和他们的能力

| 编号 | 攻击者 | 能做什么 | 假设做不到的 |
| --- | --- | --- | --- |
| A | 服务器运营者（同 [wp4-identity.md](wp4-identity.md)） | 上面说的那些；长期保存密钥存储和密钥备份的密文 | 伪造签名，不知道口令就解开密文 |
| D | 拿到旧的恢复密钥、旧的恢复密码的人 | 向服务器要密钥存储，用旧口令打开 | 知道换过之后的 |
| F | 拿着解了锁的旧手机的人 | 打开 App | 过 App 锁 |
| K | 偷到一个登录的人：有访问令牌，没有任何私钥 | 在账号里有一台自己的设备，收得到也发得出设备之间的消息，读得到账号数据里的密文 | 让账号的加密身份给它签名 |

## 威胁、应对和测试

旧手机验证的测试分在四处：`core/usir-testkit/src/matrix/conformance/verification.rs` 的共用用例，替身和真的客户端对着真的 Synapse 各跑一遍；`core/usir-matrix/tests/verifying/`，两个真的客户端对着一台会说谎、会断线的服务器（什么时候等、什么时候再发、什么时候停下在 `rules.rs`）；`core/usir-matrix/tests/old_phone.rs`，只看 matrix-sdk 自己怎样对待核对过的旧手机；`core/usir-security/src/provider/tests/verifying.rs`，最后一步交记录密钥。表里写函数名，别处的写全路径。

### 旧手机验证

| 编号 | 威胁 | 攻击者 | 应对 | 测试 |
| --- | --- | --- | --- | --- |
| T1 | 服务器站在中间，对旧手机冒充新手机，对新手机冒充旧手机 | A | 两边各显示七个表情，由双方的临时密钥和设备密钥算出（matrix-sdk 的 `m.sas.v1`）。一方先交出自己公钥的承诺再看对方的，所以插手的人只有一次机会，碰巧对上是 64 的 7 次方分之一，大约四万亿分之一。用户说不一样，两边都停下，答 `differed`，什么也没有给出去。只用表情：对方不会表情的不继续，也不改用十进制数字 | `different_emoji_give_nothing_away`（停下，什么也没给）、`a_key_swapped_on_its_way_is_found_out`（公钥在路上换掉，和承诺对不上，比对之前就停下）、`a_request_for_another_way_is_not_listed`（只会扫二维码的请求不列出来）；表情怎样算是 matrix-sdk 的，这里不另测 |
| T2 | 服务器给新手机看一套自己编的加密身份，让它给旧手机签名，别的照原样传。两边的表情一样，新手机却认了服务器的身份 | A | 比对之后双方各发一份校验值，盖住自己的设备密钥和主公钥，旧手机用的是自己手里的那一把，和新手机看到的对不上，两边都答 `differed`。新手机只有在主公钥经旧手机担保过之后才要私钥 | `an_identity_that_the_server_made_up_is_found_out` |
| T3 | 服务器给旧手机看另一台设备，编号和新手机一样，骗它签名，再把私钥给它 | A | 校验值也盖住新手机的设备密钥，旧手机那边对不上就停下，不签名，不给私钥，两边都答 `differed` | `another_phone_under_the_same_id_is_found_out` |
| T4 | 比对完、给私钥之前把新手机换掉：先说它没有了，再用同一个编号放一台别的上来，让它来要私钥 | A | 私钥只加密给用户比对过的那一把设备密钥；编号相同、密钥不同的是没有核对过的设备。旧手机发现核对过的那台没有了，也停下并告诉对方 | `a_phone_swapped_after_the_comparison_gets_nothing` |
| T5 | 偷到登录的人抢着应答新手机的请求，新手机屏幕上出现他那边的表情；或者一直等着，指望用户把两件事弄混 | K | 只认账号的加密身份签过的设备来应答，别的一应答就停下，答 `differed`。matrix-sdk 本来让账号里随便哪台设备应答。账号里没有一台签过的、别的手机时根本不发出请求 | `a_stolen_login_does_not_answer`、`phones_that_cannot_give_the_keys_are_not_asked`、`a_phone_does_not_ask_itself` |
| T6 | 偷到登录的人自己向旧手机发起核对，等用户随手点了接受 | K | 旧手机列出请求，不出声也不自己接受；接受之前先过 App 锁（C1 `security.rs` 的“The app lock”），页面写明只有自己正在新手机上做这件事时才接受；接受了也还要两边的表情一样。设备的名字是它自己取的，C2 写明证明不了什么。剩下的是 R1 | 接受之后不比对就什么也不给：`verifications_can_be_ended_at_every_step`；请求一直等到用户回答，拒绝了、登出了就没有了 `core/usir-core/src/online/tests/verifying.rs::the_user_need_not_accept`；旧手机的页面先确认是机主本人 `app/test/features/moving/verification_request_page_test.dart` |
| T7 | 不经过核对，直接向旧手机要私钥 | A、K | matrix-sdk 只给核对过的设备；别人冒充核对过的那台来要，也只加密给那一把密钥 | `a_phone_swapped_after_the_comparison_gets_nothing`（冒名来要）、`without_local_trust_the_old_phone_gets_nothing`（没有核对过的来要） |
| T8 | 旧手机手里的早就不是账号现在的身份（在别处重置过、更换过密钥），把旧的私钥给了新手机 | A 加 D | 只有持有账号现在那套私钥的手机才列出请求、才能接受，之后每一步再看一次，不再持有就停下。更换密钥的暂停、恢复、导入私钥、重置都先把进行中的核对结束掉，做完之前不开始新的 | `a_pause_ends_a_verification`、`recovering_ends_a_verification`、`a_reset_ends_a_verification`、`a_phone_that_loses_the_keys_gives_up`、`phones_that_cannot_give_the_keys_are_not_asked` |
| T9 | 核对早就停下了，迟到的私钥照样进了新手机；或者上一次没做完的核对留下的请求，让这一次收下别的 | A | 停下时忘掉要过什么，matrix-sdk 不收自己没有在等的；每一次开始之前也先忘掉以前的 | `whoever_gives_up_before_the_keys_come_tells_the_other`、`verifications_can_be_ended_at_every_step`、`a_new_verification_does_not_take_what_an_earlier_one_asked_for`、`an_earlier_try_does_not_make_it_ask_too_early`（新的身份还没有给它签名就不去要）；App 停在中间，重新打开以后账号的身份已经重置过：`keys_from_before_a_reset_are_not_taken_after_a_restart` |
| T10 | 请求一直挂在旧手机上，用户几天以后误点；或者做到一半，两部手机都不收场 | K、— | 十分钟没有人应答就过期，之后一分钟没有对方的消息就停下，两边都告诉对方；又发了一次的请求代替前一次，两部手机同时在要的都作废 | `a_request_does_not_wait_forever`、`a_phone_waits_ten_minutes_and_then_one`、`a_request_that_nobody_waits_for_is_dropped`、`a_request_that_is_over_does_not_come_back`；`another_request_takes_the_place_of_the_first`、`requests_at_the_same_time_end_each_other`，还有别的新手机时 `a_new_phone_takes_the_place_of_another_one`、`accepting_another_phone_ends_the_first_verification` |
| T11 | 新手机说好了，其实私钥没有收全；或者旧手机说好了就被用户收起来，新手机还什么都没有 | —、A | 新手机的签名和三把私钥都到了才说好，备份的密钥另外多等十秒（旧手机可能就没有）；旧手机等新手机说都收到了、自己也看到服务器上的签名才说好。服务器编得出“收到了”，见 R2 | `a_new_phone_gets_the_keys_from_the_old_one`、`a_backup_key_that_nobody_has_is_not_waited_for`、`the_keys_alone_are_not_enough`、`a_server_that_does_not_tell_of_the_signature_is_asked`、`the_old_phone_does_not_take_the_servers_word`（“收到了”是编的，签名还没有到），等不来的不等 `a_phone_does_not_wait_for_what_cannot_come`；别人的、别的核对的消息不算数 `messages_of_others_do_not_count` |
| T12 | 断网、App 被系统结束，做到一半的核对留下一部签过名却没有私钥的手机，或者再也做不成 | — | 没有发出去的下一次同步先发，两边都接得上；App 停了核对就没有了，已经应答过的，另一边最晚一分钟以后停下，再来一次就行。停之前已经要过的私钥，重新打开以后到了照样收下 | `it_goes_on_when_requests_do_not_reach_the_server`、`it_goes_on_when_answers_do_not_reach_the_phones`（两部手机的每一种请求都断过，第一次、第二次……直到没有可断的）；`a_request_goes_out_again_until_it_is_accepted`、`what_waits_goes_out_before_a_sync`、`a_message_that_the_server_refuses_is_dropped`、`whoever_gives_up_can_begin_again_at_once`；`keys_that_come_after_a_restart_are_taken`、`an_identity_that_came_after_a_restart_is_known`、`an_app_that_stops_loses_its_verification`、`a_phone_that_was_off_hears_of_the_request` |
| T13 | 重置之后，以前核对过的旧手机还登录着，它来要，就把新的私钥给了它 | D 加 A | 换私钥时清掉以前的信任，见 wp4-identity.md 的 T30 | `matrix_sdk_hands_new_keys_to_a_phone_compared_before_a_reset`（matrix-sdk 自己会给）、`without_local_trust_the_old_phone_gets_nothing`（清掉以后就不给） |
| T22 | 旧手机说好了就被登出，记录密钥却没有跟过来：新手机打不开旧手机写的对方是谁的登记，私聊里的对方要用户一个一个重新确认 | —、A | 记录密钥在说好了之前交：新手机收全了私钥，旧手机就发给它，发不出去再试，一分钟；新手机收到了才说好了，也最多等一分钟（[sealed-record.md](../../contracts/formats/sealed-record.md)“交给别的设备”）。过了还没有的，私聊照样显示，先问用户对方是谁；用户再输一次恢复密钥，或者那条消息晚些到了，就都认得出。服务器扣下这条消息，和它自己删掉那些登记一样，没有多给它什么 | `a_verified_phone_reads_the_records_of_the_account`、`the_record_key_is_sent_until_it_arrives`、`a_record_key_that_does_not_come_is_waited_for_a_minute`、`a_new_phone_that_cannot_ask_is_not_done` |

### 恢复密钥、恢复密码和种子

| 编号 | 威胁 | 攻击者 | 应对 | 测试 |
| --- | --- | --- | --- | --- |
| T14 | 拿密钥存储的密文离线猜恢复密码 | A、K | 至少 12 个字符；PBKDF2-HMAC-SHA-512，500,000 轮，每次一份新的随机盐。恢复密钥是 256 位的随机数，密钥身份的口令由种子推导，都猜不出来。剩下的是 R3 | `core/usir-matrix/src/recovery.rs::the_sdk_sets_passphrase_keys_up_with_the_app_parameters`、`core/usir-types/src/crypto.rs::passphrases_have_twelve_characters` |
| T15 | 服务器改掉密钥描述里的参数：几十亿轮拖住手机，或者去掉校验值，让什么口令都打得开 | A | 参数先查范围再推导，没有校验值的不认，检查和推导用同一份描述（ADR 0010 第 1、3 条）。口令不离开手机，参数被改低了服务器也得不到新的东西 | `core/usir-testkit/src/matrix/conformance.rs::secret_storage_needs_the_app_parameters` |
| T16 | 服务器塞来别的账号的，或者账号以前那套身份的密钥存储 | A、D 加 A | 解出的三把私钥要推出服务器现在说的那一套公钥，不是就什么也不改；这台手机换掉过的那几套，服务器再拿出来也不收（ADR 0010 第 6、18 条）。还没有认过自己身份的新手机是 R4 | `core/usir-testkit/src/matrix/conformance.rs::recovery_refuses_keys_of_another_identity`、`core/usir-testkit/src/matrix/conformance/replaced_identity.rs::replaced_identities_do_not_come_back` |
| T17 | 服务器把密钥备份换成自己的，以后的房间密钥都传给了它 | A | 备份的密钥只从密钥存储和核对过的旧手机来，推得出这个版本的公钥才用；推不出的不用，也不往里传，要重新建一份 | `core/usir-testkit/src/matrix/conformance.rs::key_backups_are_recovered`、`core/usir-testkit/src/matrix/conformance.rs::key_backup_restores_need_the_current_key`；新手机自己补上 `core/usir-security/src/provider/tests/setting_up.rs::what_the_server_lost_comes_back` |
| T18 | 服务器往密钥备份里放它自己造的房间密钥，再配上自己写的消息，历史里就多出别人没有说过的话：备份的公钥谁都有，谁都写得进去 | A | 凭备份里的密钥读出来的消息，一律标成没有人担保是谁发的（`sender_master_key` 是 `None`），界面照此显示 | `core/usir-testkit/src/matrix/conformance.rs::room_keys_come_back_from_the_key_backup` |
| T19 | 服务器把身份或者密钥存储藏起来，手机以为没有，重新建一套，把原来的顶掉 | A | 见 wp4-identity.md 的 T37；密钥存储读不出来时再读一次，还是不行就问用户 | `core/usir-security/src/provider/tests/setting_up.rs::a_hidden_identity_is_not_replaced` |
| T20 | 换了恢复密钥或恢复密码以后，旧的还打得开新的秘密 | D | 新的口令配一把新的密钥，每个秘密最后只留它下面的一份，旧密钥的描述清空，新的秘密只写在它下面（ADR 0010 第 4 条）。服务器自己留着的旧密文是 R5 | `core/usir-testkit/src/matrix/conformance.rs::changing_the_recovery_secret_moves_every_secret`；换过以后用新的恢复、旧的不行：`core/usir-security/tests/devserver/from_server.rs::a_regular_account_comes_back_with_its_new_recovery_password` |
| T21 | 恢复的手机少了一样，过了很久才发现：身份回来了，备份或者记录密钥没有 | —、A | 几种做法各在真的 Synapse 上走完，旧手机验证也在里面：别人认得它是账号的设备，服务器上还有的消息读得出来，旧手机写的登记读得出来。账号本来就少一样的（没有密钥备份，或者口令下面没有它的密钥、没有记录密钥，或者记录密钥的密文坏了），用户输入的口令打得开的时候当场补上，以后凭同一个口令取得回全部；房间密钥取不回来的，恢复完了就说出来。断在哪里，再输一次就接得上 | `core/usir-security/tests/devserver/from_server.rs`；`core/usir-security/src/provider/tests/restoring.rs::what_the_account_lacks_is_made_anew`、`core/usir-security/src/provider/tests/restoring.rs::it_goes_on_wherever_the_connection_broke`；整个 App：`core/usir-core/src/online/tests/restoring.rs::what_the_user_typed_brings_everything_back`、`core/usir-core/src/online/tests/restoring.rs::an_account_without_a_key_backup_says_so`、`core/usir-core/src/online/tests/restoring.rs::what_did_not_come_is_fetched_later` |
| T23 | 用户在新手机上恢复了，又反悔接着用旧手机，新手机却已经动过账号的东西：新建了密钥备份，旧手机没有它的密钥，从此新消息的密钥哪里也没有传，过了很久丢了手机才发现 | —、A | 接管之前，新手机只给自己的设备签名；密钥身份的别的什么也不写，常规账号的缺了才补（[identity.md](../../contracts/formats/identity.md)“接管之前”）。手机有账号的身份、却没有现在这份备份的密钥时，C2 答 `WithoutKeyBackup`，App 提醒用户再设一次恢复密钥；服务器自己把备份换掉、删掉的也一样看得出来 | `core/usir-security/src/provider/tests/restoring.rs::it_changes_nothing_that_works`、`core/usir-security/src/provider/tests/restoring.rs::a_key_identity_has_nothing_to_type`、`core/usir-security/src/provider/tests/restoring.rs::what_the_account_lacks_is_made_anew`；`core/usir-testkit/src/matrix/conformance.rs::key_backups_are_recovered` |
| T24 | 设恢复口令断在中间，或者换过一次又换回来都断了，用户接着换了手机。旧手机知道没有做完，新手机不知道：它说口令设好了，等到再换手机要用的时候，才发现少了记录密钥，或者以前的消息取不回来 | —、A | 手机做完最后一步，才在账号里记下默认的密钥恢复得了哪一套身份，动手之前先记下还没有（[identity.md](../../contracts/formats/identity.md)“账号里记着什么能恢复它”）。新手机对得上才说设好了，对不上就请用户再设一次；用户输入的口令打得开、却没有这样记着的，当场用它再做一遍。服务器编的是 R7 | 断在每一个请求，两种换手机的做法 `core/usir-security/src/provider/tests/changing_phones.rs::a_password_set_by_half_counts_as_missing_there`、`core/usir-security/src/provider/tests/changing_phones.rs::going_back_by_half_counts_as_missing_there`；旧手机丢了，凭口令恢复 `core/usir-security/src/provider/tests/changing_phones.rs::what_opens_the_account_there_counts_from_then_on`；真的客户端和服务器上走一遍 `core/usir-security/tests/devserver/changing_phones.rs::a_password_that_was_set_by_half_is_set_again`；随便怎么断、怎么换手机 `core/usir-security/src/provider/tests/walking.rs::whatever_happens_the_account_comes_back` |
| T25 | 换一份新的密钥备份，以前的消息跟着没有了。密钥存储里只有一把备份密钥，写进新的，旧的那一份就再也没有人打得开。这样的有几种：新的密钥写进去了、房间密钥还没有传到新的一份里，手机就丢了；新建了一份、密钥还没有写进去手机就丢了，下一台手机看到一份谁也打不开的，只好又新建一份；重置刚被服务器收下手机就丢了，账号现在的身份谁也没有私钥，用户只能再重置一次；用户还在用别的 Matrix App，它新建了一份，密钥自己留着 | — | 旧的用完才换（[identity.md](../../contracts/formats/identity.md)“换一份密钥备份”）：口令打得开的备份密钥不属于现在这一份的，先找出它的那一份，把房间密钥取回来，再新建；密钥身份重置之前也用种子这样取，不要账号现在的身份；新的密钥等房间密钥传进新的一份才写，最多等 10 秒。连不上服务器，手机存满了，或者还没有同步完一次，就先停下，不当作没有。剩下的是 R8 | 替身和真的客户端对着 Synapse 各跑一遍：用密钥存储里的密钥取 `core/usir-testkit/src/matrix/conformance/stored_backup_key.rs::room_keys_come_back_with_the_stored_backup_key`，它属于前面哪一份 `core/usir-testkit/src/matrix/conformance/stored_backup_key.rs::stored_backup_keys_open_earlier_versions`、`core/usir-testkit/src/matrix/conformance/stored_backup_key.rs::the_last_of_several_stored_backup_keys_counts`，先传再写 `core/usir-testkit/src/matrix/conformance/stored_backup_key.rs::new_key_backups_have_the_room_keys_first`；服务器不答、不收时不一直等 `core/usir-matrix/tests/devserver.rs::a_new_key_backup_waits_only_so_long_for_its_room_keys`。哪些时候要先取：重置 `core/usir-security/src/provider/tests/resetting.rs::the_seed_brings_the_messages_along`、`core/usir-security/src/provider/tests/resetting.rs::a_phone_that_is_lost_meanwhile_takes_no_messages_along`，连不上、存满了就先停下 `core/usir-security/src/provider/tests/resetting.rs::it_does_not_begin_without_the_messages`，更换密钥停在半路、换过手机又在原来那台登录 `core/usir-security/src/provider/tests/replacing.rs::a_later_login_fetches_the_messages`，密钥身份每天补齐时 `core/usir-security/src/provider/tests/setting_up.rs::a_key_backup_without_its_key_costs_no_message`，用户输入口令时 `core/usir-security/src/provider/tests/restoring.rs::nothing_takes_the_place_of_what_can_still_come`；整个 App，刚登录就做 `core/usir-core/src/online/tests/reset.rs::a_key_identity_that_starts_over_keeps_its_messages`、`core/usir-core/src/online/tests/restoring.rs::a_key_backup_that_nobody_opens_costs_no_message`；随便怎么断、怎么换手机、别的 App 什么时候新建一份 `core/usir-security/src/provider/tests/walking.rs::whatever_happens_the_account_comes_back`、`core/usir-security/src/provider/tests/walking_keys.rs::whatever_happens_the_words_bring_the_account_back` |
| T26 | 恢复断在只拿到身份的那一刻：用户在新手机上输入恢复口令，或者从备份文件导入，正好断了网，或者 App 被关掉。手机一有身份，App 就不再请用户输入，记录密钥却还没有来，也没有别的路来：从服务器找回来的每段私聊，都要用户再确认一次对方是谁。服务器挑着时候断开连接就做得到；用户确认惯了，它真的换了人也会点过去 | —、A | 身份最后才取（[identity.md](../../contracts/formats/identity.md)“接管之前”，[backup.md](../../contracts/formats/backup.md)“导入的顺序”）：记录密钥和别的手机记着的用过的口令先读出来存着，手机持有了身份才算数，备份文件带来的记录密钥也一样。断在哪里都只有两种情形：身份还没有来，用户再输一次；身份来了，那两样已经在手里。以前的 App 留下的、只有身份的手机，算作还没有设好恢复口令，用户再设一次就补上；补上以前读不到记录的，仍然先问用户对方是谁（wp4-identity.md 的 T26） | 断在每一个请求，服务器听到了没有、App 关过没有、账号本来就少一样的，都走一遍 `core/usir-security/src/provider/tests/restoring.rs::whoever_has_the_identity_need_not_type_it_again`；手机以前持有过另一套身份 `core/usir-security/src/provider/tests/restoring.rs::a_phone_of_before_need_not_have_it_typed_again_either`；备份文件 `core/usir-security/src/provider/tests/moving.rs::the_record_key_of_a_backup_comes_with_the_identity`，旧手机已经交来一把的 `core/usir-security/src/provider/tests/handing_over.rs::a_backup_leaves_alone_what_waits`；两个人聊着天，随便怎么断、怎么换手机 `core/usir-core/src/online/tests/walking.rs::whatever_happens_the_two_can_talk` |
| T27 | 重新登录的手机自己接过前一次登录的加密身份，不该有它的人也跟着得到：用户已经换了手机，或者在别处移除了丢掉的这台，捡到它的人用发到这台手机上的验证码再登录一次，不用恢复口令就成了本人的手机 | F | 只有前一次登录是要重新登录的（`LogInAgain`）才接，而且从那以后账号没有到过别的手机上（[identity.md](../../contracts/formats/identity.md)“重新登录的手机”）：设备被移除的、被接管的、用户自己退出的一律不接，下一次登录时把它们的库删掉；登录以后，设备名单里有别的手机，或者前一次的设备已经被人移除了，也不接；在等接管的，知道没有别的手机以前不接。收下私钥以前再和服务器现在给出的主公钥比一次，用户在别处重置过的就对不上。剩下的是 R9 | 别的手机正用着、用过又退出的 `core/usir-core/src/account/before/tests.rs::nothing_is_taken_over_when_another_phone_had_the_account_since`、`core/usir-core/src/account/before/tests.rs::nothing_is_taken_over_when_another_phone_has_just_gone`，整理存档以后也一样 `core/usir-core/src/account/repair/tests.rs::nothing_comes_from_that_login_once_another_phone_had_the_account`；被人结束的登录什么也不留 `core/usir-core/src/account/before/tests.rs::nothing_stays_of_a_login_that_somebody_has_ended`，整个 App 里这样的手机拿不到加密身份 `core/usir-core/src/online/tests/logging_in_again.rs::nothing_comes_from_a_login_that_somebody_has_ended`；用户退出的不留 `core/usir-core/src/account/before/tests.rs::whoever_leaves_takes_the_logins_from_before_along`；服务器给出另一套身份时不收 `core/usir-security/src/provider/tests/logging_in_again.rs::keys_that_the_server_hides_can_be_taken_later`；该接的都接得过来，在两台真的服务器上 `core/usir-core/tests/devserver/logging_in_again.rs::nobody_notices_that_both_had_to_log_in_again` |

记录密钥只发给谁、只收谁给的，见 wp4-identity.md 的 T31、T33。旧手机记着的，账号用过的恢复口令靠什么认出来，也在同一条消息里（wp4-identity.md 的 T44）；没有核对过的手机拿不到它，见 `core/usir-security/src/provider/tests/verifying.rs::a_phone_that_was_not_verified_gets_no_record_key`。

## 接受的剩余风险

- R1 用户没有比就说“一样”，或者照电话里别人念的点，等于把账号交给对方：这时站在中间的服务器，或者拿着偷来的登录的人，拿得到全部私钥。没有别的东西替他把关，页面要让他真的看两边。
- R2 没有加密的消息服务器都编得出来。它可以让一次核对做不成，拖到超时；可以编一个取消，让手机说“有人插手”，其实插手的只是这条消息；也可以替新手机说“收到了”，让旧手机早说一句“好了”，这时新手机还在等，最后停下，用户再来一次。哪一样都换不到密钥。
- R3 恢复密码短或者常见，运营者还是猜得出来，密文他一直有。App 给一个“替我生成”，也可以用恢复密钥。
- R4 没有旧手机、只凭恢复口令恢复的新手机，账号现在的身份是哪一套只能听服务器的。常规账号重置加密身份时要换新的恢复口令，以前用过的手机不收（wp4-identity.md 的 T44），摆回来的旧身份配着旧密文，新口令打不开；剩下的是手机不知道以前用过什么、用户又给了以前的口令的，和只重置过、没有更换密钥的密钥身份，见 wp4-identity.md 的 R17。用旧手机验证的没有这个问题：主公钥由旧手机担保。同一部手机重新登录以后也算新手机：前一次登录的私钥只在对得上时拿来用，对不上时不据此拒绝服务器给出的那一套，因为用户可能在别的手机上重置过，而有没有别的手机，又只有服务器说得出。
- R5 换恢复密码救不回已经泄露的旧密码：服务器留着旧密文，拿到旧密码的人和它串通就打得开当时的私钥和备份的密钥。这时要重置加密身份，密钥身份要更换密钥。换密码的页面写明。
- R6 用户在两边都说了一样、私钥还没有到就停下的，旧手机可能已经给新手机签了名。那是用户比对过的手机，不是别人的；不要它了就在设备列表里移除。
- R7 账号里记着的“默认的密钥恢复得了哪一套身份”（T24，wp4-identity.md 的 T46）不加密，服务器编得出来，也可以藏起来。没有哪一把密钥的保密靠它。藏起来，或者说恢复不了，用户多设一次口令；说成是另一套身份，手机把重置的后几步白做一次，用户原来的口令不再管用，马上听到要重新设，房间密钥先取回来了，不丢；说恢复得了，其实没有，和它平时好好的、等用户要恢复时才把密文藏起来一样，没有办法从手机上看出来，要不怕这个就另外留一份备份文件。没有给这一条加签名：签了名，服务器照样可以藏起来，或者拿出以前的一条。
- R8 换一份密钥备份时（T25），还有几种情形以前的消息取不回来，要以前的手机还在，或者有备份文件，才补得上。一是服务器慢，或者正好断网，10 秒里没有传完，新的密钥已经写进去了，手机又在下一次同步之前丢了。没有一直等下去：服务器不答，就能让用户设不成恢复口令、重置不完。二是常规账号重置，服务器刚收下，手机还没有把新的私钥放进密钥存储就丢了，正常只有一两秒。以前的恢复口令打得开以前的备份密钥，可是新手机只能请用户重置，页面不问以前的口令。密钥身份的种子不用问，所以没有这一种。三是用旧手机验证的新手机，只从旧手机得到现在这一份的密钥。用户的别的 App 新建过一份的，旧手机看得出来，会请他再设一次恢复口令；没有设就换了手机，更早的消息不从这里来。四是口令打得开的那一份已经在 10 份以前，服务器把它删了、藏了，或者给备份编的号不是数字：分不出哪一份在前面。服务器本来就说了算备份里有什么，账号里登录着的设备也都删得了它，藏起来、删掉都不多得到什么。五是两处断在一起：前一台手机新建了一份，还没有把密钥放进密钥存储就停下了，那里只有更早一份的；用户在新手机上输入口令，又断在身份刚取回来、那一份里的还没有取回来的时候。手机有了身份，就只请用户重新设一次恢复口令：设的还是原来那个，以前的消息取得回来（T26 的第一条测试）；设了另一个，那一份就再也没有人打得开。六是手机还没有设置完就断了网，没有等到接着做完就丢了：这段时间在它上面写的消息，房间密钥只有它自己有，最多还在它刚新建、密钥没有来得及放进密钥存储的那一份里，别的手机打不开。
- R9 重新登录的手机接过以前的加密身份（T27），有三种分不出来。一是手机已经在别人手里，账号又正好要重新登录，而他登录得进去：他得到的和捡到一台登录着的手机一样多，恢复口令拦不住他。用户设了登录保护口令的，他还要知道它；用户先在别的手机上登录了，他就接不成。二是整理存档时，这台手机自己登出了原来的设备，它不在名单里就说明不了什么：账号在这中间到过别的手机、又从那里退出了，这台手机又一直没有看见那台，就分不出来。三是设备名单由服务器说，它可以把别的手机藏起来。只有它自己时什么也得不到，私钥没有离开这台手机；和拿着手机的人合谋，得到的和第一种一样。

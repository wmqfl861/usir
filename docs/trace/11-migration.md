# 11 聊天记录的迁移与恢复

需求文档“需求”页“聊天记录的迁移与恢复”一节的逐条列表。来源的版本、列的含义和填写规则见 [README.md](README.md)。

| 编号 | 需求 | 范围 | 负责 | 测试或验收记录 |
| --- | --- | --- | --- | --- |
| R11-01 | 换手机时有两条途径恢复加密的聊天记录：本地导入导出，以及从服务器恢复。两条途径都列入首版。 | 首版 | wp4, wp3 |  |
| R11-02 | 途径：本地导入导出；能恢复什么：导出时手机上的全部聊天记录，包括直连传送的消息；需要什么：旧手机还能用，或事先导出过备份文件 | 首版 | wp4, wp3 |  |
| R11-03 | 途径：从服务器恢复；能恢复什么：社群消息和经服务器传送的私聊，限服务器保留期内。官方服务器上的私聊默认只保留 3 天；需要什么：登录原账号，并用旧手机验证或输入恢复密钥，取回解密密钥 | 首版 | wp4, wp3 |  |
| R11-04 | 以下几点是补充方案，已默认采纳。 | 说明 | - |  |
| R11-05 | 聊天记录以手机本地为准：服务器清除到期的消息后，手机上的记录仍然保留。 | 首版 | wp3, wp2 | `core/usir-store/tests/archive.rs::reopening_shows_everything_again`（存档不靠服务器，重新打开全都在）；`core/usir-store/tests/damage.rs::confirmed_commits_outlive_a_killed_app`；服务器清除之后翻页不会带回内容见 `tests/e2e/wp2/test_retention.py::test_each_server_purges_by_its_range_and_paging_back_brings_nothing_back`；计划：第二阶段的入库测试确认，服务器清除或删掉的消息不会让存档里的那一条消失 |
| R11-06 | 本地导入导出有两种做法：两台手机面对面直接迁移，或导出成备份文件再导入。备份文件用用户设置的密码加密，包含聊天记录和解密密钥，密码至少 12 个字符，这是暂定值。备份文件还可以在没有登录、或者登录了另一个账号的 App 里作为只读存档打开，可以阅读和再导出，不恢复加密身份。这样账号被封或服务器停掉以后，导出的聊天记录仍然读得到。备份文件的格式公开，联系人和社群的清单导出成可以直接阅读的文件。把聊天记录导出成可以直接阅读的文本或网页，放到后续版本。 | 首版 | wp4, wp3, wp7 |  |
| R11-07 | 从服务器恢复时，服务器上只有密文，还需要解密密钥。密钥的加密备份可以存放在服务器上，由用户自己保管的恢复密钥解开（[Matrix 规范](https://spec.matrix.org/latest/client-server-api/#server-side-key-backups)）。App 要在用户开始使用时引导保存恢复密钥。 | 首版 | wp4, wp7 |  |
| R11-08 | 恢复密钥较长，不便记忆，也可以让用户改用自己设置的恢复密码（[Matrix 的密钥保管提案](https://github.com/matrix-org/matrix-spec-proposals/blob/main/proposals/1946-secure_server-side_storage.md)）。密码至少 12 个字符，这是暂定值：6 位数字这样的短密码，保存着密钥备份的服务器运营者可以逐个试出来。 | 首版 | wp4, wp7 |  |
| R11-09 | 自由加入的社群不做端到端加密，重新登录后就能看到服务器保留期内的消息，不需要解密密钥。 | 首版 | wp3, wp6 | 计划：入库的端到端测试，在新设备上重新登录，自由加入的社群里保留期内的消息全部读得到，不用恢复密钥 |
| R11-10 | 直连传送的消息不在服务器上，只能通过本地导入导出恢复。 | 首版 | wp5, wp4 | 计划：见 R07-28（WP4 的迁移带走存档）；已有：面对面迁移的通道 `core/usir-p2p/src/local/tests.rs` |
| R11-11 | 旧手机丢失，又没有备份文件和恢复密钥时，聊天记录无法恢复，项目方也无法代为恢复。App 要事先提示这一点。 | 首版 | wp4, wp7 |  |
| R11-12 | 密钥身份的用户换手机时只需要身份备份：它先恢复身份，再解开聊天记录的密钥备份，不用另外保管恢复密钥。 | 首版 | wp4 |  |
| R11-13 | 官方服务器的私聊消息默认只保留 3 天，由此带来两点补充，已默认采纳。 | 说明 | - |  |
| R11-14 | 从服务器恢复只能找回最近 3 天的私聊，换手机主要靠本地导入导出。 | 说明 | - |  |
| R11-15 | 超过保留期仍未送达的私聊消息会从服务器清除。发送方的手机仍保留着这条消息，App 标出“对方未收到”，并在对方上线后自动补发。 | 首版 | wp5, wp8 | `core/usir-dm/src/delivery/tests.rs::the_server_drops_messages_after_its_retention`、`core/usir-dm/src/delivery/tests.rs::a_channel_brings_back_what_the_server_dropped`、`core/usir-dm/src/delivery/tests.rs::an_online_peer_gets_what_the_server_dropped`、`core/usir-dm/tests/delivery/main.rs::messages_the_server_dropped_arrive_over_a_channel`；`core/usir-dm/tests/engine/messages.rs::what_the_server_deleted_comes_again_once_the_peer_is_there`；`docs/verification/10-delivery-ack.md`；“对方未收到”的显示由 WP8 测；计划：第三阶段在两台开发服务器上用真实的保留期再过一次 |
| R11-16 | 聊天记录和密钥都保存在手机上，所以手机上的数据也要保护。以下四点是补充方案，已默认采纳。 | 说明 | - |  |
| R11-17 | 本地的聊天记录和密钥加密存放，密钥交给手机系统的安全硬件保管。 | 首版 | wp3, wp4 | `core/usir-store/tests/archive.rs::the_files_are_encrypted`（扫描文件找不到测试消息的文字，不带密钥打不开）；`core/usir-store/tests/archive.rs::a_lost_key_leaves_the_archive_alone`；`core/usir-store/src/connection.rs::keys_do_not_open_other_archives`；做法见 `docs/adr/0014-local-archive.md`；密钥放进手机的安全硬件：`app/integration_test/selfcheck_test.dart`（模拟器上存、换、删一个秘密），做法见 `docs/adr/0018-on-device-storage.md`；计划：真机走查时核对密钥在安全硬件里 |
| R11-18 | App 的数据不参加手机系统的云备份。安卓的自动备份默认开启，会把 App 的数据上传到用户的 Google 云端硬盘（[安卓自动备份文档](https://developer.android.com/identity/data/autobackup)），不排除的话，密钥会在用户不知情时离开手机。苹果的 iCloud 备份也要同样排除。 | 首版 | wp9, wp7 | 安卓：`tests/e2e/wp9/android_backup.sh`（模拟器上做一次云备份和一次换机迁移，App 的文件一个也不在里面）；iOS：数据目录标上不备份并读回来核对（`app/rust_builder/ios/Classes/SharedStorage.swift`），由 `app/integration_test/selfcheck_test.dart` 在模拟器上跑到；做法见 `docs/adr/0018-on-device-storage.md`；计划：真机走查时用电脑备份一次 iPhone，备份里没有 App 的数据 |
| R11-19 | 提供可选的 App 锁，打开 App 时要求密码或生物识别。 | 首版 | wp7, wp9 | `app/test/shell/app_lock_test.dart`（开启后冷启动和从后台返回都要验证，没通过之前看不到内容，读屏也读不到；关掉验证的框以后可以再试）；`app/test/features/security/app_lock_switch_test.dart`（打开和关掉都要先验证）；计划：密码和生物识别在两个平台的真机上走查 |
| R11-20 | 发送原图时默认去掉拍摄位置等附带信息。 | 首版 | wp3, wp8 | 计划：核心库发送图片之前去掉拍摄位置等附带信息，单元测试用带 GPS 信息的样例照片核对发出去的文件 |

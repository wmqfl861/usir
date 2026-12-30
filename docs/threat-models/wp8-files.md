# WP8 威胁模型：消息里的图片、语音和文件

- 负责方：wp8（配合：wp1、wp3、wp4、wp5）
- 范围：私聊、频道和群文件里的图片、语音和文件：要发的图片里去掉什么，经服务器时谁看得到什么，收到的怎样核对，在手机上怎样存，交给别的 App 时怎样交。两台手机直接互传的见 [WP5 的威胁模型](wp5-dm.md)，备份里的见 [WP4 的](wp4-backup.md)，服务器怎样保管和删除文件由 WP1、WP2 负责，被举报的文件见 [WP10 的](wp10-console.md)。
- 依据：
  - `docs/adr/0038-files-of-messages.md`（消息的图片、语音和文件），`docs/adr/0014-local-archive.md`（本地存档）
  - `core/usir-media/`（图片处理、加密、下载）、`core/usir-store/src/archive/{contents,files}.rs`（手机上的存放）、`core/usir-matrix/src/media.rs`（和服务器之间）、`core/usir-core/src/files.rs` 和 `app/lib/features/conversation/outside.dart`（交给别的 App）
- 日期：2026-12-25。标着“计划”的还没有实现，做完一条改一条。

## 要保护的资产

| 编号 | 资产 | 为什么要紧 |
| --- | --- | --- |
| S1 | 私聊和加密社群里文件的内容 | 只有参与者看得到，服务器运营者看不到（R09-01、R09-03） |
| S2 | 照片里附带的信息：在哪里、什么时候、用哪台手机拍的，改之前的样子，照片后面的一小段录像 | 发照片的人多半不知道有这些，住在哪里就这样说出去了（R11-20） |
| S3 | 文件的名字和种类 | 名字常常就是内容 |
| S4 | 收到的就是对方发的那一个 | 换过的合同、换过的安装包 |
| S5 | 手机上存着的文件 | 手机丢了，或者装了别的 App |
| S6 | 手机本身：内存、空间、流量，App 不崩溃 | 一条消息就能让会话打不开，等于不让用户用 |

## 参与方和信任边界

```text
手机的相册和文件 ──副本──> App 的缓存目录 ──> 核心库：图片去掉附带的信息（usir-media）
                                               │ 加密以后存进存档；经服务器的再加密一份上传
                                               ▼
            自己的服务器 ── 联邦 ── 对方、社群所在的服务器
                                               │ 密文（自由加入的社群是原文）
                                               ▼
对方的核心库：边收边解密，核对哈希，写进存档 ──> 会话页（Flutter 解码图片）、别的 App、相册
```

- 发送人的 App 和核心库：可信，别人的可能改过。
- 服务器：转交和保存可信，内容不可信；自由加入的社群里的文件不加密，服务器看得到（R09-02）。
- 别的 App 和手机系统：用户自己选的才交过去。

## 攻击者和他们的能力

| 编号 | 攻击者 | 能做什么 | 假设做不到的 |
| --- | --- | --- | --- |
| A | 服务器运营者，自己的、对方的、社群所在的 | 读、换、扣下、重放存着的文件；看到谁在什么时候传了、取了多大的一份；答任何内容，要手机去别的地址 | 破解 AES 和 SHA-256，读到加密的消息 |
| B | 发文件的人，用改过的 App | 消息里的大小、种类、宽高、名字随便写；文件是特意做坏的 | 让手机不看文件自己就相信他写的 |
| C | 收到文件的人 | 一个字节一个字节地看收到的文件 | 看到没有发出去的 |
| D | 拿到手机存储的人，手机上别的 App | 读存档的目录，看文件的大小和时间 | 拿到手机安全硬件里的密钥 |

## 威胁、应对和测试

没有写在哪里的测试，在 `core/usir-media/tests/files/`。

| 编号 | 威胁 | 攻击者 | 应对 | 测试 |
| --- | --- | --- | --- | --- |
| T1 | 从照片里读出拍摄的地点、时间和机型 | A、C | 不去找要删的，只把显示要用的抄过去：JPEG 只有解码用的几种段，PNG、WebP、GIF 只有认识的几种块，不认识的一律不要。压缩的、发原图的、当文件发的都这样做，没有不经过这一步的路。转发的也再过一遍，不管最早是谁用什么 App 发的 | `nothing_is_left_but_the_picture`、`a_jpeg_has_only_what_belongs_there`、`a_png_has_only_what_belongs_there`、`a_gif_has_only_what_belongs_there`、`a_webp_has_only_what_belongs_there`、`a_photo_goes_out_smaller`、`an_original_keeps_its_pixels_and_nothing_else`、`what_a_message_has_goes_on_with_another_one` |
| T2 | 藏在别处的：结尾后面的录像和增亮图、嵌在里面的小图（可能是裁剪以前的样子）、段和段之间的字节、表里多出来的字节、写成别的样子的方向 | A、C | 图片结束的地方以后都不要；段之间的字节跳过；每个表都要正好那么长，多一个字节就算读不懂；方向读出来以后重新写一份，只有这一个数 | 同上，和 `a_jpeg_has_tables_and_nothing_in_them`、`a_jpeg_has_one_picture_that_programs_can_read`、`what_the_new_file_says_itself` |
| T3 | 用颜色描述（ICC）带出文字和编号，例如校准屏幕的人、时间，屏幕的型号和序列号 | A、C | 没有它颜色就不对，所以要有一份，但不照抄：重做一份，只要算颜色用的数，每一样都正好那么长；一定要有的两处文字不说明任何事。原图、压缩的和头像都一样，JPEG、PNG、WebP 也都一样。剩下的见 R1 | `a_profile_has_only_what_its_colors_mean`、`a_value_goes_no_further_than_it_says`、`a_jpeg_says_what_its_colors_mean`、`a_png_says_what_its_colors_mean`、`a_webp_has_only_what_belongs_there`、`a_picture_keeps_what_its_colors_mean` |
| T4 | 透明的地方留着原来的颜色：看上去擦掉了，其实还在 | C | 压缩的，全透明的地方没有颜色。没有压缩的见 R9 | `what_is_clear_leaves_no_trace` |
| T5 | 读不懂的图片和别的文件（视频、文档）带着位置出去，用户以为去掉了 | A、C | 核心库读不懂就不发，答 `USIR_CLIENT_INVALID_INPUT`；App 写明去不掉，用户同意才照原样发。剩下的见 R2 | `what_is_no_picture_is_refused`；`app/test/features/conversation/attachments_test.dart`（“says when nobody can take out where it was taken”、“that is no picture after all asks once more”） |
| T6 | 做坏的图片，让解码的库越界、崩溃 | B | 要发的图片由核心库解开：五个库都是纯 Rust 写的，自己没有 `unsafe`，崩溃也只当成这张解不开。收到的，核心库用同样的办法解开两种：头像（T20），和没有带小图、要缩一张给会话用的图片；别的只看开头写的宽和高，再交给 Flutter。剩下的见 R3 | `what_cannot_be_unpacked_goes_as_it_is`、`a_broken_picture_is_not_unpacked`、`a_broken_file_gives_nothing_or_a_picture`、`a_broken_file_is_no_trap`、`a_small_version_is_of_what_can_be_seen` |
| T7 | 很小的文件，解开以后占满内存，或者半天解不完 | B | 解开之前先看文件自己写的宽和高，不看消息里写的：收到的超过 1.1 亿像素的不解；要发的，解开要用的内存最多 256 MB，最多 2.2 亿像素，每条边最多一百万像素。会动的算所有画面合起来的大小；JPEG 最多 100 遍，一张图最多十几万段。同时只解一张，已经没有人等着的那张也算；收到的每张只解一次，不管解不解得开 | `a_picture_that_is_too_large_is_not_unpacked`、`an_image_has_its_place_until_it_is_unpacked`、`the_app_shows_only_so_much`、`the_app_shows_what_fits_into_the_memory`、`frames_count_beyond_the_picture`、`a_jpeg_has_one_picture_that_programs_can_read`、`a_picture_has_only_so_many_parts` |
| T8 | 服务器看加密的文件 | A | 每个文件一把随机的 AES-256 密钥，只写在加密的消息里。密钥和起始值在上传之前就和地址一起记进存档，同一对只用来加密同一份内容、放在同一个地址；存档里写完的文件不能再改 | `only_those_who_get_the_message_read_its_files`、`what_broke_off_goes_again_to_the_same_place`、`a_file_that_has_waited_for_long_goes_anew`、`core/usir-matrix/tests/files.rs::the_sdk_can_read_what_this_app_encrypts` |
| T9 | 换掉、改动、截短一个加密的文件 | A | 消息里有密文的 SHA-256，全部收完、对过才算这条消息的文件，在那之前谁也看不到；多出来的一个字节也不收 | `an_encrypted_file_is_kept_only_as_it_was_sent`、`another_file_is_not_the_right_one`、`nobody_gets_more_than_the_message_says` |
| T10 | 从名字和种类猜内容 | A | 声明和上传时都不告诉服务器名字，加密的也不说种类，一律是 `application/octet-stream`；从相册选的图片，消息里也没有名字，因为那里的名字多半是拍摄的时间 | `only_those_who_get_the_message_read_its_files`、`an_image_is_called_what_it_is` |
| T11 | 要手机去别的地址取，拿到用户的 IP，或者去碰内网 | A、B | 只向自己的服务器要，不跟着转到别处；消息里的地址不是 Matrix 的写法的不要 | `core/usir-matrix/tests/files.rs::nobody_else_is_asked`、`a_message_needs_a_file_that_is_somewhere` |
| T12 | 不停地发大文件，用掉别人的流量和空间 | B | 自己来的只有小图，和没有带小图的图片，每张最多 3 MB，同时最多四张，等着的最多 60 张；别的都要用户点。手机始终留 64 MB，写不下的写明 | `an_image_shows_its_small_version`、`a_large_small_version_stays_where_it_is`、`a_large_image_gets_its_small_version_once_it_is_here`、`so_many_come_at_a_time_in_their_order`、`a_phone_that_cannot_keep_it_says_so` |
| T13 | 写着是图片，其实是别的东西 | B | 认种类看文件的开头，不看消息和名字：小图不是图片的不要，整张的打不开就写明 | `only_a_small_version_is_one`、`core/usir-ffi/src/conversation/channel/tests/files.rs::the_app_gets_only_what_it_can_show` |
| T14 | 骗用户安装 App、打开脚本 | B | 安装包只能另存，不给打开；别的文件交给手机上能打开它的 App，U社自己不显示也不运行 | `app/test/features/conversation/outside_test.dart`（“that installs an app is only kept”） |
| T15 | 从手机的存储里读出文件，或者看出是什么 | D | 每个文件一把密钥，内容分块加密，名字是随机的，密钥在存档的数据库里，数据库的密钥在手机的安全硬件里；没有写完的、没人要的，打开时清掉。大小看得出来 | `core/usir-store/tests/files.rs::nothing_on_the_storage_says_what_is_there` |
| T16 | 改掉手机上存着的文件 | D | 每一块都验过才交出去，坏了就当没有，再向服务器要一次 | `core/usir-store/tests/files.rs::a_damaged_file_is_reported`、`a_damaged_file_comes_again` |
| T17 | 交给别的 App 的副本留在手机上 | D | 副本写在 App 自己的缓存目录里，写完整了才有，用完或者没有交成马上删 | `core/usir-core/src/files.rs::a_file_is_written_whole_or_not_at_all`；`app/test/features/conversation/outside_test.dart` |
| T18 | 撤回以后文件还在 | A、D | 消息撤回、删除，存档在同一次提交里删掉它的文件，正在来的也停下。服务器上的跟着事件走：确认时说过是哪个事件，那个事件撤回了，服务器就删；没有发出去过的，和还没有说是哪个事件就撤回了的，发送人的手机请服务器放掉 | `a_message_that_goes_takes_its_file_along`、`a_message_that_goes_stops_its_file`、`a_message_that_never_went_out_takes_its_files_along`、`the_files_of_a_deleted_event_go`、`a_file_stays_once_its_message_is_out`；频道的队列里 `core/usir-core/src/channels/tests/sending/files.rs::what_is_taken_back_does_not_go` |
| T19 | 日志里出现地址、名字和密钥 | D | 装密钥的类型印不出内容，错误里只有原因 | `a_secret_stays_out_of_the_logs` |
| T20 | 用头像拖垮别人的手机：几十 MB 的、会动的、解开要占满内存的、让解码的库崩溃的。头像不用谁点，一翻成员列表就自己来 | B | 每张最多收 10 MB，同时最多四张，等着的最多 60 张。大的和会动的由核心库解开、缩小，一次一张，内存和崩溃照 T6、T7 管；交给 Flutter 和留在手机上的，只有长边不超过 512 像素、不会动的一张。留着的合起来最多 50 MB。用不了的，五分钟里不再取 | `any_other_picture_is_made_smaller`、`what_is_no_picture_is_not_there`、`what_the_user_looks_at_now_is_first`、`the_oldest_copies_make_way`（`core/usir-media/tests/files/copies.rs`） |
| T21 | 让一张假的图片留在真的消息名下：私聊里同一条消息可以先有一份没有人担保的（从备份来的），后来有人担保的那一份把它换掉 | 写得进备份的人，见 [WP5 的](wp5-dm.md) | 换掉的那一份连同它的文件一起删。正在取的，放到消息名下之前和以后各看一眼消息写的还是不是那一处，不是就删掉，照它现在写的重取。App 里记着的小图、开着的大图、正在放的语音也不带过去 | `what_takes_the_place_of_a_message_has_files_of_its_own`、`a_message_can_be_replaced_at_any_moment`；`app/test/features/conversation/conversation_view_test.dart`、`image_page_test.dart`（“that nobody vouched for goes with its message”）、`voice_test.dart`（“stops when another one takes its place”） |

## 接受的剩余风险

- R1 颜色描述里的数照原样留着。手机拍的照片和截图，每部手机一样；从电脑拷来的图片，校准过的屏幕每块的数都不一样，两张带着同样的数，看得出多半出自同一块屏幕。有一种换算表（`mAB `）自己不说到哪里为止，整段照抄。
- R2 视频和别的文件里附带的信息去不掉，发之前写明。以后可以加上视频的。转发别人发来的、核心库读不了的图片也一样，App 只能看名字写明：名字写着 `.jpg`、里面是 HEIC 的，用户不知道。
- R3 收到的图片由 Flutter 带的解码库解开，它们是 C 和 C++ 写的，没有单独的沙箱。跟着 Flutter 的版本更新。
- R4 服务器看得到谁在什么时候传了、取了多大的一份，这一份属于哪个房间的哪条消息；加密的也一样。文件的大小没有补成一样。
- R5 自由加入的社群里的文件不加密，消息里也没有哈希，是不是原来那个只能相信服务器，和那里的文字一样。
- R6 收到文件的人手里的那一份，撤回时由他的 App 删；改过的 App 可以不删，也可以在那之前另存。
- R7 图片上看得见的东西（路牌、门牌、屏幕上的字）U社不管。
- R8 用户从手机的文件里选的，名字照原样写在消息里，发之前看得到；自由加入的社群里，服务器也看得到。
- R9 原图，还有压缩了也省不到一成、所以没有压缩的，像素一个不动：PNG 里全透明的地方，原来的颜色可能还在，看不见，但取得出来。

# 08 消息类型

需求文档“需求”页“消息类型”一节的逐条列表。来源的版本、列的含义和填写规则见 [README.md](README.md)。

| 编号 | 需求 | 范围 | 负责 | 测试或验收记录 |
| --- | --- | --- | --- | --- |
| R08-01 | 首版在社群频道和私聊中都支持五类消息，这一节是补充方案，已默认采纳。 | 说明 | - |  |
| R08-02 | 文字：支持引用回复和 @成员。 | 首版 | wp8, wp3, wp5 | 引用时带上原文的摘要，点引用跳到原文，提到人的文字标出来 `app/test/features/conversation/conversation_view_test.dart`、`app/test/features/conversation/conversation_pictures_test.dart`；输入 @ 或者长按头像，从成员里选人，@ 到的人跟着文字移动，整个删掉，草稿里和发不出去时不丢 `app/test/features/conversation/mention_test.dart`、`app/test/features/conversation/mentioning_test.dart`、`app/test/features/communities/mention_page_test.dart`（都对着 Mock 核心）；计划：引用和提及经核心库发出由 WP3、WP5 测 |
| R08-03 | 图片：默认发送压缩图，可以选择发送原图。 | 首版 | wp8, wp3 | 选好图片以后的发送页：默认交给核心库的是压缩图，打开“发送原图”以后是原图，发原图之前先核对大小上限 `app/test/features/conversation/attachments_test.dart`（对着 Mock 核心，有截图比对）；计划：压缩由 WP3 测 |
| R08-04 | 表情：内置表情。自定义表情包放到后续版本。 | 首版 | wp8 | 表情面板，选中的表情插到光标处，发出去的是普通文字 `app/test/features/conversation/conversation_view_test.dart`、`app/test/features/conversation/conversation_pictures_test.dart`（对着 Mock 核心） |
| R08-05 | 语音消息：录好后发送的语音条，不是实时通话。 | 首版 | wp8, wp3 | 录好才发送，可以取消，发出去的带着时长和波形，播放时显示进度，一次只放一条 `app/test/features/conversation/voice_test.dart`（对着 Mock 核心，有截图比对）；计划：麦克风和扬声器在真机上人工验收，要看的几项列在 `docs/status/wp8.md`；录音经核心库发出由 WP3、WP5 测 |
| R08-06 | 文件：直连和经中继传送时支持断点续传。经官方服务器传送的文件不超过 100 MB。 | 首版 | wp5, wp2, wp8 | 发送之前写明走哪条路和大小上限，超过的不发 `app/test/features/conversation/attachments_test.dart`（对着 Mock 核心）；计划：文件的测试（验收标准第 12 条，第三阶段）：直连和经中继时分块传送，断开后续传；经官方服务器的文件超过 100 MB 被拒绝，上限的设置由 WP2 和 WP1 测 |
| R08-07 | 阅后即焚放到后续版本，只用于私聊。它只能约束官方 App：对方拍照，或使用修改过的客户端，仍然可以留存内容，App 要向用户说明这一点。 | 后续 | wp5 |  |
| R08-08 | 其他常见的聊天功能安排如下，这是补充方案，已默认采纳。 | 说明 | - |  |
| R08-09 | 功能：撤回和删除消息；安排：首版；说明：可以撤回自己发出的消息，群主和管理员可以删除频道里的消息。只能约束官方 App，对方已经收到的内容可能被留存 | 首版 | wp3, wp5, wp6, wp8 | 私聊里撤回自己的消息：双方的存档里都不再有原文，服务器上的每一份都删掉 `core/usir-dm/tests/engine/recalls.rs::what_went_through_the_server_is_gone_there_and_on_both_phones`，直连的消息在对方不在线时撤回，他上线后显示为已撤回 `core/usir-dm/tests/engine/recalls.rs::a_direct_message_is_taken_back_while_the_peer_is_away`，两台真实服务器上 `core/usir-dm/tests/devserver/apps.rs::what_is_taken_back_is_gone_from_both_servers_and_the_other_phone`，别人撤不了、服务器也冒充不了 `core/usir-dm/tests/engine/recalls.rs::nobody_else_can_take_a_message_back`；对方可能留存的写在威胁模型 `docs/threat-models/wp5-dm.md` 的 R17；C1 的 Mock 上撤回自己的消息和管理员删除频道里的消息 `app/test/mock_core/mock_conversation_test.dart`，界面 `app/test/features/conversation/conversation_view_test.dart`；计划：频道里的撤回和删除在核心库里测，之后存档里不再有原文，没有权限的人删不掉 |
| R08-10 | 功能：免打扰和通知设置；安排：首版；说明：按社群、按私聊设置。通知默认只显示会话的名称，可以改成显示发送人和内容预览 | 首版 | wp9, wp8, wp3 | 预览要用的那条消息，在 App 之外取得回、解得开，App 以后照样收到：`core/usir-matrix/tests/devserver/reader.rs::the_app_receives_everything_after_a_notification`、`the_app_and_notifications_read_at_the_same_time`；读不到、来不及、发的人没有人担保时都不当作读到了：`core/usir-notify/src/notice.rs` 的测试；Android 的 App 结束以后照样问得到核心库：`tests/e2e/wp9/android_notice.sh`；计划：免打扰、按社群和私聊的设置、默认只显示会话名称由 `usir-notify` 的测试核对，G3 在真机上走查 |
| R08-11 | 功能：未读和 @ 提醒；安排：首版；说明：显示未读数，有人 @ 自己时单独提醒。免打扰的会话里被 @ 时仍然提醒，可以关闭。端到端加密的社群里服务器看不到谁被提到，免打扰后被 @ 也不提醒 | 首版 | wp9, wp3, wp8 | 频道里 @ 成员（打“@”选人，长按头像也行），群主和管理员提醒全体成员，端到端加密的社群写明设了免打扰的人不会收到提醒：`app/test/features/conversation/mention_test.dart`、`app/test/features/conversation/mentioning_test.dart`、`app/test/features/communities/mention_page_test.dart`；未读数：`app/test/features/messages/messages_page_test.dart`、`app/test/features/communities/channels_page_test.dart`；会话里跳到 @ 自己的那一条：`app/test/features/conversation/conversation_view_test.dart`；免打扰的社群里被 @ 时仍然提醒，可以关闭，端到端加密的社群没有这一项：`app/test/features/communities/profile_page_test.dart`；计划：被 @ 时的通知由 `usir-notify` 的测试核对，G3 在真机上走查 |
| R08-12 | 功能：转发；安排：首版；说明：把消息转发到其他私聊或社群 | 首版 | wp8, wp3, wp5 | 长按消息、点开图片，或者在群文件里选转发，再选私聊或频道，发之前看得到发给谁、发什么；文字、图片、语音和文件都能转发，不在手机上的先下载；群公告只给群主和管理员，现在发不了的写明原因 `app/test/features/messages/forward_page_test.dart`、`app/test/features/communities/group_files_test.dart`（对着 Mock 核心，有截图比对）；计划：转发出去的内容由 WP3、WP5 测 |
| R08-13 | 功能：手机存储空间管理；安排：首版；说明：查看各个聊天占用的空间，清理图片和文件。聊天记录长期保存在手机上，所以需要这项功能 | 首版 | wp7, wp3 | `app/test/features/me/storage_page_test.dart`（对着 Mock 核心：按聊天列出占用，清理图片和文件之前写明有的找不回来、再问一次，消息不动，清理时有进度、可以停下）；计划：接上真实的核心库以后在模拟器上再走一遍 |
| R08-14 | 功能：界面语言；安排：首版；说明：简体中文和英文 | 首版 | wp7, wp8 | `app/test/shell/languages_test.dart`（跟着手机的语言，两种都没有时用英文）；`tools/ci/app_checks.py` 的 l10n 一项（两种语言齐全）；`app/test/checks/source_rules_test.dart`（代码里没有写死的文字）；每个界面的截图都有中英文（`app/test/support/page_goldens.dart`）；`app/test/features/me/settings_pages_test.dart`（在设置页换语言，整个 App 马上换过去，也可以改回跟随手机） |
| R08-15 | 功能：安卓安装包的更新；安排：首版；说明：从官网安装的安卓版在 App 内检查并安装更新 | 首版 | wp9 |  |
| R08-16 | 功能：本地消息搜索；安排：后续；说明：搜索手机上的聊天记录 | 后续 | wp3 |  |
| R08-17 | 功能：链接预览；安排：后续；说明：生成预览会向网站或服务器暴露用户看过的链接，要先设计保护隐私的做法 | 后续 | wp8 |  |
| R08-18 | 功能：已读回执和输入状态；安排：不做；说明：减少服务器能看到的信息，只显示消息是否送达 | 首版 | wp3, wp5, wp8 | 计划：核心库的测试对发出的请求做断言，没有已读回执和输入状态（Matrix 的 receipt、read_markers 和 typing 三个接口）；`core/clippy.toml` 列出 SDK 里会发它们的方法，一用就报错 |
| R08-19 | 功能：社群以外的多人群聊；安排：不做；说明：用只有一个频道的社群代替 | 说明 | - |  |

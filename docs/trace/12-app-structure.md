# 12 App 界面结构

需求文档“需求”页“App 界面结构”一节的逐条列表。来源的版本、列的含义和填写规则见 [README.md](README.md)。

| 编号 | 需求 | 范围 | 负责 | 测试或验收记录 |
| --- | --- | --- | --- | --- |
| R12-01 | App 的操作方式向微信看齐，底部只有三个页面。这一节是补充方案，已默认采纳，细节在界面设计时确定。 | 首版 | wp7 | `app/test/scenarios/three_tabs.dart`（对着 Mock 核心、本机的真实核心库和两个平台的模拟器各跑一遍）；`app/test/shell/home_tabs_test.dart`（截图） |
| R12-02 | 页面：消息；内容：私聊列表，以及私聊请求和入群审批等通知。每个私聊标出当前的传送方式 | 首版 | wp8, wp7 | `app/test/features/messages/messages_page_test.dart`（私聊列表、通知，每个私聊的传送方式）、`app/test/features/messages/notices_page_test.dart`（五种通知）、`app/test/features/messages/request_page_test.dart`（接受、拒绝和拉黑），都是对着 Mock 核心的截图比对和交互测试；计划：第二阶段对着真实核心库在模拟器上再走一遍 |
| R12-03 | 页面：社群；内容：上方是上架社群的搜索和兴趣分类，下方是已加入的社群。提供建立社群和扫码的入口 | 首版 | wp8, wp7 | 已加入的社群、邀请和申请，上方的搜索和兴趣分类：`app/test/features/communities/communities_page_test.dart`；搜索的结果：`app/test/features/directory/directory_search_page_test.dart`；扫码的入口：`app/test/features/scan/scan_page_test.dart`；建立社群的入口和向导：`app/test/features/communities/create_page_test.dart` |
| R12-04 | 页面：我的；内容：账号与备份、私聊的服务器设置、“绝不使用服务器”和“隐藏 IP”开关、聊天记录的迁移与恢复、登录设备、App 锁、隐私设置和注销账号 | 首版 | wp7 | `app/test/features/me/me_page_test.dart`（“我的”页的截图，每一行打开它的页面，公告看过以后不再标出条数）；`app/test/features/me/settings_pages_test.dart`（“绝不使用服务器”和“隐藏 IP”两个开关，谁可以找你，拉黑名单）；`app/test/features/security/app_lock_switch_test.dart`（App 锁的开关）；`app/test/features/security/account_and_backup_page_test.dart`（账号与备份：登录保护口令、恢复密钥、密钥身份的备份）；`app/test/features/security/devices_page_test.dart`（登录设备：有哪些，移除其中一台）；`app/test/features/security/delete_account_page_test.dart`（注销账号）；`app/test/features/security/log_out_page_test.dart`（退出登录）；`app/test/features/backup/backup_page_test.dart`（迁移与恢复：备份文件的导出和打开，联系人和社群的清单）；`app/test/features/moving/bring_over_page_test.dart`（迁移与恢复：把聊天记录带到这台手机上的几种办法）；`app/test/features/moving/restore_page_test.dart`（从服务器恢复）；计划：面对面迁移的入口，写到这个页面时补 |
| R12-05 | 进入社群后，在页面顶部横向切换频道，不用多层折叠的频道树。新建的社群自带综合聊天、群公告和群文件，群主可以增加频道。 | 首版 | wp8, wp6, wp2 | 顶部横向切换频道，群主增加、改名、移动和删除频道以后顶部马上跟着变：`app/test/features/communities/channels_page_test.dart`（对着 Mock 核心的截图比对和交互测试）；新建的社群有综合聊天、群公告和群文件：`server/synapse-modules/tests/community/test_reconciler.py::test_creating_a_community_sets_up_the_space_and_three_channels`；计划：群主增加频道的页面 |

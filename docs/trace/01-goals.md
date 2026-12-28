# 01 背景与目标

需求文档“需求”页“背景与目标”一节的逐条列表。来源的版本、列的含义和填写规则见 [README.md](README.md)。

| 编号 | 需求 | 范围 | 负责 | 测试或验收记录 |
| --- | --- | --- | --- | --- |
| R01-01 | U社要提供一个让人放心使用的社群入口，目前确认了四个目标。 | 说明 | - |  |
| R01-02 | 自由建群：所有用户都能建立自己的社群，招募志同道合的伙伴。 | 说明 | - |  |
| R01-03 | 低门槛：用常规方式注册就能使用，不要求自己搭建服务器。 | 说明 | - |  |
| R01-04 | 没有后顾之忧：项目本身完全开源。要消除的顾虑有三种：平台查看聊天内容、账号被封后数据被锁、平台停止服务。 | 说明 | - |  |
| R01-05 | 私密：私聊和需要审核或邀请才能加入的社群端到端加密，对隐私要求高的人可以自建服务器，私聊还可以选择不在任何服务器上保存，只在双方同时在线时传送。 | 说明 | - |  |
| R01-06 | 三种顾虑各自的应对和剩余的风险如下。表中首版的三项承诺是补充方案，已默认采纳。 | 说明 | - |  |
| R01-07 | 顾虑：平台查看聊天内容；对应的机制：私聊和需要审核或邀请的社群端到端加密，可以自建服务器，源码公开可查；剩余的风险：自由加入的社群不加密。服务器仍能看到账号、成员名单和收发时间 | 首版 | wp4, wp5, wp6, wp1, wp0 | 加密见 R09-01、R09-09；自建服务器见 R03-06；源码公开见 `LICENSE`；服务器仍能看到什么，写在 `docs/privacy/points.md` |
| R01-08 | 顾虑：账号被封后数据被锁；对应的机制：聊天记录保存在手机上。首版承诺：账号被封或服务器连不上时，仍能打开 App 阅读和导出聊天记录，并能导出联系人和已加入社群的清单。导出的备份文件换一台手机也能作为只读存档打开；剩余的风险：账号本身、联系人关系和社群成员身份随账号失效，要用新账号重新建立 | 首版 | wp4, wp3, wp7 | 登录结束以后照样导得出 `core/usir-core/src/online/tests/backups.rs::a_backup_has_what_the_phone_has`，没有登录的手机读得开 `core/usir-ffi/src/backup/tests.rs::a_backup_is_read_on_a_phone_without_an_account`，图片、语音和文件也在 `core/usir-ffi/src/conversation/archived/tests.rs::the_pictures_come_from_the_file`，App 对着真实的核心库打开、翻看、再导出一份 `app/test/host_core/backup_test.dart`；App 里账号被停用以后照样把联系人和社群写成一份文本 `app/test/features/backup/backup_page_test.dart`，没有登录时照样打开备份文件看 `app/test/features/backup/archive_page_test.dart`，整个 App 对着真实的核心库和真实的服务器，退出以后照样导出，打开来看得到私聊里的消息，也写得出联系人和社群的清单 `app/test/scenarios/back_up.dart`，没有登录也没有网络时清单和原来一样，写的就是联系人自己给出的链接 `core/usir-core/src/online/tests/contacts.rs::the_contacts_and_communities_are_written_down`；计划：核验报告 09：停掉服务器以后照样打开存档、翻阅，导出备份文件和联系人、社群的清单，再到另一台没有登录的手机上作为只读存档打开；已有：存档不靠服务器 `core/usir-store/tests/archive.rs::reopening_shows_everything_again`，导出的内容 `core/usir-testkit/src/archive/conformance.rs::exports_go_on_from_any_row`；服务器说登录结束了或者账号没有了，消息留着能看，没有网络也打得开 `core/usir-core/src/account/tests.rs::a_deleted_account_says_so`、`core/usir-core/src/account/tests.rs::a_new_phone_logs_in_and_stays_logged_in`；连不上服务器时，社群照样看得到 `core/usir-core/src/online/tests/modules.rs::the_communities_of_the_account_are_there`；登录结束以后，开着的页面接着给出手机上留着的 `core/usir-core/src/online/tests/modules.rs::whoever_follows_something_sees_every_login` |
| R01-09 | 顾虑：平台停止服务；对应的机制：项目开源，任何人可以自建服务器继续使用。首版承诺：停止官方服务器之前至少提前 90 天公告，除非法律不许再开下去；剩余的风险：官方服务器上的账号全部失效。消息提醒、目录、短信和第三方登录都依赖项目方的凭据，他人接手时要重新上架 App 才能恢复。账号和社群的迁移在后续版本 | 首版 | wp10 | App 内的公告（运营者在后台发布，经 WP1 的 `contracts/http/client-auth.yaml` 里的 server_info 交给 App）：`server/synapse-modules/tests/governance/test_announcements.py`、`web/admin/test/announcement-pages.test.tsx`、`tests/e2e/wp10/announcements.py`、`tests/e2e/wp10/browser/settings.mjs`；官网的公告页（/announcements，中英文，发布时写进 `web/site/content/` 再构建）、使用规则（/rules，写明停止官方服务器至少提前 90 天公告，好让人导出聊天记录、搬到别的服务器）和自建服务器的部署文档（/self-host，中英文，命令、安装选项和可调数值对照 `server/deploy/install.sh` 和 `usir-admin`）：`web/site/test/content.test.ts`、`tests/e2e/wp10/browser/site.mjs`；计划：部署文档在一台真的服务器上照着走一遍（一键部署来自 WP1），等第四阶段的正式环境，结果记在 `docs/status/wp10.md` 的验收记录里 |
| R01-10 | 待确认：怎样算成功。 | 待确认 | - |  |

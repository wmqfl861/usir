# 05 服务器模式

需求文档“需求”页“服务器模式”一节的逐条列表，来源是第 268 版。列的含义和填写规则见 [README.md](README.md)。

| 编号 | 需求 | 范围 | 负责 | 测试或验收记录 |
| --- | --- | --- | --- | --- |
| R05-01 | 账号建在哪台服务器上由用户自己选择，默认是官方服务器。社群跟随群主的账号：群主的账号在哪台服务器，社群就建在哪台服务器上。 | 首版 | wp7, wp1, wp6 |  |
| R05-02 | 对象：账号和私聊；可选的服务器：官方服务器（默认），自己部署的服务器，或群主发了邀请码的服务器；由谁决定：用户本人；什么时候选：注册账号时 | 首版 | wp7, wp1 |  |
| R05-03 | 对象：社群；可选的服务器：群主账号所在的服务器；由谁决定：群主；什么时候选：群主注册账号时 | 首版 | wp6 |  |
| R05-04 | 私聊在双方同时在线时直连，对方不在线时经过各自账号所在的服务器。每台服务器可以设置消息保存多久，官方服务器上私聊消息的保留期由项目方设置，默认 3 天。群主自建的服务器可以开放给全部或指定的群成员注册账号，这些成员的端到端加密消息，群主同样看不到内容。首版的做法是群主发邀请码，成员注册时把账号建在这台服务器上，这一安排已经确认。已有账号的用户想在群主的服务器上再开一个账号，需要多账号切换，放到后续版本。 | 首版 | wp2, wp1, wp5 | `server/synapse-modules/tests/retention/test_retention.py::test_dm_rooms_keep_their_own_days_once_they_are_classified_as_such`（私聊按运营者设的 `retention.dm_days`，默认 3 天）；`server/synapse-modules/tests/retention/test_retention.py::test_server_info_names_this_servers_dm_retention`；`server/synapse-modules/tests/media/test_media.py::test_chat_and_dm_files_expire_with_their_messages`（私聊的文件 3 天后删除）；计划：WP1 的 dm 子包把房间认作私聊之后（第二阶段），在真实 Synapse 上补一条私聊按 3 天清除的测试；直连和经服务器的送达由 WP5 测，邀请码由 WP1 测（`server/synapse-modules/tests/auth/test_admin.py::test_issuing_listing_and_revoking_invite_codes`） |
| R05-05 | 社群的内容不只存在群主的服务器上。按 Matrix 的设计，每台有成员的服务器都保存一份社群的完整副本。所以自建服务器能保护多少，取决于成员的账号在哪里。这是补充的说明。 | 说明 | - |  |
| R05-06 | 成员的账号在哪里：全部在群主的服务器；社群内容存在哪里：只在群主的服务器；自建服务器的效果：内容和成员名单都不经过官方服务器 | 说明 | - |  |
| R05-07 | 成员的账号在哪里：一部分在官方服务器；社群内容存在哪里：群主的服务器和官方服务器各有一份。加密社群在官方服务器上是密文，另有成员名单；自建服务器的效果：官方服务器读不到加密的内容，但知道有哪些成员、什么时候发过消息。这些成员上传的文件存在官方服务器，占用官方服务器的额度 | 说明 | - |  |
| R05-08 | 成员的账号在哪里：群主的账号在官方服务器；社群内容存在哪里：官方服务器，以及其他成员账号所在的服务器；自建服务器的效果：没有用到自建服务器 | 说明 | - |  |
| R05-09 | 以下几点是补充方案，已默认采纳。 | 说明 | - |  |
| R05-10 | 端到端加密的内容，选择哪台服务器决定的是密文存在谁那里、谁能知道通信双方和时间，而不是谁能看到内容。自由加入的社群不做端到端加密，保存它的服务器在技术上能看到内容。 | 说明 | - |  |
| R05-11 | 社群消息和经服务器传送的私聊消息，会保存在所有参与者的账号所在的服务器上，端到端加密的内容保存的是密文。一方自建服务器、另一方使用官方服务器时，官方服务器上也有一份。 | 说明 | - |  |
| R05-12 | 文件存放在上传者账号所在的服务器上，其他服务器在自己的成员查看时取一份缓存。 | 说明 | - |  |
| R05-13 | 群主的服务器停止运行后，账号在其他服务器的成员仍然可以在社群里收发消息，但社群没有人管理。App 要提示成员群主的服务器已经连不上。 | 首版 | wp6, wp8 |  |
| R05-14 | 消息保留期：到期的消息从这台服务器上清除，手机上的聊天记录不受影响。自建服务器的保留期由部署者设置。保留期只管本服务器上的那一份，对方服务器上的那一份由对方的服务器决定。App 要向用户显示自己所用服务器和所在社群的保留期。 | 首版 | wp2, wp3, wp8, wp7 | `docs/verification/06-retention-and-quota.md`；`tests/e2e/wp2/test_retention.py::test_each_server_purges_by_its_range_and_paging_back_brings_nothing_back`（两台服务器各按自己的范围清除自己的那一份）；`server/synapse-modules/tests/retention/test_retention.py::test_the_channel_keeps_what_the_community_states_within_this_servers_range`；`server/synapse-modules/tests/community/test_http_hooks.py::test_server_info_carries_the_community_limits_and_retention`（`server_info` 给出本服务器的保留期）；计划：手机上的记录不受清除影响由 WP3 的存档测试覆盖，App 显示服务器和社群的保留期由 WP8 测 |
| R05-15 | 自建服务器默认不开放注册，由部署者发放和撤销邀请码。 | 首版 | wp1, wp10, wp7 | `server/synapse-modules/tests/auth/test_keys.py::test_invite_codes`；`server/synapse-modules/tests/auth/test_keys.py::test_revoked_and_expired_invite_codes`；`server/synapse-modules/tests/auth/test_admin.py::test_issuing_listing_and_revoking_invite_codes`；`server/synapse-modules/tests/integration/test_synapse.py::test_admin_api_invite_codes_and_config`；`server/synapse-modules/tests/integration/test_synapse.py::test_admin_command_line`；一键安装默认打开 `auth.invite_code_required` 并发放第一批邀请码，安装后的自检报告这一项（`server/deploy/install.sh`、`server/deploy/selfcheck.py`，本机实测记在 `docs/status/wp1.md`）；计划：公网测试环境上装好后再确认一次 |
| R05-16 | 互通范围：首版默认只与 U社 服务器互通，也就是运行 U社 服务器软件的服务器，包括官方服务器和自建服务器，不与其他 Matrix 服务器互通。其他 Matrix 客户端不遵守 U社 的私聊请求、传送设置和社群规则，公共的 Matrix 网络还会带来垃圾信息。服务器的运营者可以改成与所有 Matrix 服务器互通。这项判断只看对方是否提供 U社 的接口，应答可以伪造，所以它不是安全边界。 | 首版 | wp10, wp1 | `server/synapse-modules/tests/governance/test_servers.py`（默认只和 version 接口答出 U社 模块的服务器打交道，普通 Matrix 服务器答 404 记为不互通，可调数值 governance.interoperate_with_all_servers 打开后放行；探测可以伪造，不是安全边界，见 `docs/adr/0004-server-blocking.md`）；`server/synapse-modules/tests/governance/test_version.py`（本服务器的 version 接口）；计划：开发环境加一台不带 U社 模块的 Synapse，测默认配置下本服务器的用户不能加入它上面的社群、不能与它的用户建立私聊，改成全部互通后可以；一键安装和配置基线默认只与 U社 服务器互通（WP1） |
| R05-17 | 提供一键部署和网页管理界面，降低自建服务器的门槛。一键部署包含服务器、登录服务和中继。管理界面用来设置保留期、存储额度和邀请码。最低配置和能支撑的规模在技术验证后公布。 | 首版 | wp1, wp10 | `server/synapse-modules/tests/auth/test_admin.py`；`server/synapse-modules/tests/auth/test_admin_cli.py`；`server/synapse-modules/tests/integration/test_synapse.py::test_admin_command_line`；一键安装脚本第一版 `server/deploy/install.sh` 装出带登录模块和中继的服务器，装完运行 `server/deploy/selfcheck.py`（本机实测记在 `docs/status/wp1.md`）；计划：在公网测试环境的两台服务器上各装一台；网页管理界面由 WP10 测；最低配置见“自建服务器的资源占用”的验证 |

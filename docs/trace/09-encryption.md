# 09 加密与可见性

需求文档“需求”页“加密与可见性”一节的逐条列表，来源是第 268 版。列的含义和填写规则见 [README.md](README.md)。

| 编号 | 需求 | 范围 | 负责 | 测试或验收记录 |
| --- | --- | --- | --- | --- |
| R09-01 | 加密分两档。私聊和需要审核或邀请才能加入的社群采用端到端加密，只有参与者的设备能解密，无论消息经过服务器还是直连。自由加入的社群只做传输加密：内容在传送途中加密，保存它的服务器在技术上能看到。 | 首版 | wp6, wp5, wp4 | 社群一侧：`server/synapse-modules/tests/community/test_reconciler.py::test_switching_to_approval_encrypts_every_channel_and_keeps_new_members_waiting`、`server/synapse-modules/tests/community/test_reconciler.py::test_switching_to_invite_only_encrypts_every_channel_and_later_ones_too`；`docs/verification/05-encrypted-history-sharing.md`；视图写明加密方式：`core/usir-community/src/view.rs::tests::a_member_sees_channels_unread_and_member_actions`、`core/usir-community/src/view.rs::tests::hints_for_an_unreachable_server_and_retention`；私聊由 WP5 测 |
| R09-02 | 自由加入的社群不做端到端加密，原因有两个。任何人都能加入并看到内容，端到端加密起不到保密作用。加密后，自行加入的新成员还会看不到加入前的消息和文件，这是 Matrix 目前的限制。 | 说明 | - |  |
| R09-03 | 内容：需要审核或邀请才能加入的社群：频道消息、群文件、群公告；加密方式：端到端加密；谁能看到：社群内所有成员，包括群主；谁看不到：非成员和服务器运营者 | 首版 | wp6, wp4 | `docs/verification/05-encrypted-history-sharing.md`：新成员在每个频道读到约定范围内的历史；服务账号的对抗测试用核心库（`usir-matrix` 的密钥接收规则，WP3 的 #177）通过：运营者给服务账号交叉签名过的设备后它一条也读不到，下载到的密钥包是密文；原型 `core/spikes/wp6/history-sharing/src/keyrule.rs`；核心库每次启动和加入后给每个频道设密钥接收规则 `KeyRule::Community`，服务账号的设备告警交给用户：`core/usir-community/src/engine/tests.rs::a_restart_reads_the_archive_and_sets_the_key_rules_again`、`core/usir-community/src/engine/tests.rs::key_rule_alerts_reach_the_user`；两台真实的服务器上，申请批准后加密社群的每个频道都设了这条规则：`core/usir-community/tests/devserver.rs::an_application_from_the_other_server_is_approved`；带历史的邀请只把密钥包发给新成员交叉签名过的设备，另一台服务器上的新成员和后加入的管理员邀请的人都读到加入前的消息：`core/usir-community/tests/devserver.rs::an_application_from_the_other_server_is_approved`、`core/usir-community/tests/devserver.rs::an_admin_who_joined_later_completes_the_invitations_with_the_history`；计划：`usir-core` 能用之后放进端到端测试 |
| R09-04 | 内容：自由加入的社群：频道消息、群文件、群公告；加密方式：传输加密；谁能看到：任何加入的人，服务器运营者在技术上也能看到；谁看不到：没有加入的人 | 首版 | wp6, wp1 | 不加密的频道里加入的人都能读：`docs/verification/05-encrypted-history-sharing.md` 的准备步骤；视图写明只做传输加密：`core/usir-community/src/view.rs::tests::a_member_sees_channels_unread_and_member_actions`；传输加密由 WP1 的部署保证 |
| R09-05 | 内容：社群内两名成员之间的私聊和文件；加密方式：端到端加密；谁能看到：只有这两个人；谁看不到：群主、其他成员、服务器运营者 | 首版 | wp5 | 计划：与 WP3 的对抗测试（见 R07-33）：服务器的运营者和群主都拿不到私聊的房间密钥；已有：直连和中继的帧加密 `core/usir-p2p/src/session/tests.rs::frames_on_the_wire_are_encrypted`；社群成员之间的私聊和别的私聊一样，见 R07-07 |
| R09-06 | 内容：其他私聊和文件；加密方式：端到端加密；谁能看到：只有通信双方；谁看不到：服务器运营者和其他任何人 | 首版 | wp5 | 计划：同 R09-05 的对抗测试；已有：`core/usir-p2p/src/session/tests.rs::frames_on_the_wire_are_encrypted`、`core/usir-p2p/tests/vectors.rs`；经服务器的私聊房间开启加密，见 R07-01 |
| R09-07 | 群主把自建服务器开放给成员使用时，成员的端到端加密消息，群主同样看不到内容。 | 说明 | - |  |
| R09-08 | 以下几点是补充方案，已默认采纳。 | 说明 | - |  |
| R09-09 | 端到端加密的做法：密钥只在成员的设备上，包括官方服务器在内的任何服务器都只能存放和转发密文。 | 首版 | wp4 |  |
| R09-10 | 传输加密的做法：手机与服务器之间、服务器与服务器之间的连接全部加密。内容保存在各成员账号所在的服务器上，这些服务器的运营者在技术上能看到。 | 首版 | wp1 | `tools/dev/smoke.py` 的 ingress 一项（客户端经 TLS 连入）和 federation 一项（服务器之间经入口代理的 TLS）；计划：一键安装申请正式证书，公网测试环境上确认没有明文的端口对外 |
| R09-11 | 加入方式可以更改，加密方式随之变化。自由加入的社群改为审核或邀请后，之后的消息端到端加密，之前的消息保持原样，之后新建的频道同样加密。已经端到端加密的社群不能改为自由加入，因为加密开启后不能关闭（[Matrix 的加密实现指南](https://matrix.org/docs/matrix-concepts/end-to-end-encryption/)），需要时另建一个自由加入的社群。 | 首版 | wp6, wp2, wp8 | `server/synapse-modules/tests/community/test_layer1.py::test_an_encrypted_community_cannot_become_open_again`；`server/synapse-modules/tests/community/test_reconciler.py::test_switching_to_approval_encrypts_every_channel_and_keeps_new_members_waiting`；`server/synapse-modules/tests/community/test_reconciler.py::test_switching_to_invite_only_encrypts_every_channel_and_later_ones_too`；`docs/verification/05-encrypted-history-sharing.md`（改为审核后，之前不加密的消息新成员照样读到）；计划：App 不给加密的社群“改为自由加入”的选项，核心库测试在第二阶段补，界面由 WP8 测 |
| R09-12 | 即使端到端加密，服务器运营者仍能看到一部分信息：账号，社群和频道的名称、简介、头像、成员名单和权限设置，入群申请的答案，是否在线，以及收发时间和 IP 地址。首版不提供已读回执和输入状态，服务器看不到这两项。隐私说明要如实写明。 | 首版 | wp10, wp3 | 隐私说明的要点清单 `docs/privacy/points.md` 第一节第 3 点逐项列入这些信息，连同首版没有已读回执和输入状态；计划：项目方的正文发布前对照清单核对，记录写在 `docs/status/wp10.md` |
| R09-13 | 上架的社群在目录中的名称、简介和兴趣标签所有人可见。 | 说明 | - |  |
| R09-14 | 要让“服务器运营者看不到”成立，还需要验证设备和身份。否则运营者可以给账号添加一台新设备，或在两人首次联系时冒充对方。以下六点是补充方案，已默认采纳。 | 说明 | - |  |
| R09-15 | 新设备经旧设备或恢复密钥验证之后，才能读写加密内容。 | 首版 | wp4 |  |
| R09-16 | App 不向未经本人验证的设备发送密钥，Matrix 规范已经建议这样做（[matrix.org 的说明](https://matrix.org/blog/2025/11/exclude-insecure-devices/)）。 | 首版 | wp4 |  |
| R09-17 | 对方的身份密钥发生变化时，例如对方重置了身份，或手机号被别人接管，App 在聊天里醒目提示，并在用户确认之前暂停向新身份发送消息。 | 首版 | wp4, wp5, wp8 |  |
| R09-18 | 两人可以面对面扫码核对身份，账号二维码带有密钥指纹。 | 首版 | wp4, wp7 |  |
| R09-19 | 用户可以查看登录过的设备，并让其中一台远程下线。 | 首版 | wp4, wp7, wp1 |  |
| R09-20 | 隐私说明要写明三个限制。第一，两人首次联系、还没有当面核对时，身份信息由服务器转交，这时仍然需要信任服务器。审核入群申请时也是如此，审核人无法核对从未见过的申请人。第二，服务器运营者可以把一个看得见的新账号拉进社群，见“社群”一节。第三，只从服务器恢复聊天记录时，新手机不记得任何人原来的身份，这时同样需要信任服务器：没有当面核对过的联系人和社群成员相当于重新首次联系，当面核对过的联系人如果身份被换掉，也只是显示成没有核对过，不会有提示。首版计划把每段私聊的对方和对方的身份密钥加密后也备份到服务器，恢复时据此发现对方被换过，做法在安全评审时确认。这只能缩小第三个限制，去不掉：自己账号所在服务器的运营者可以扣下这份备份，这时 App 提示对方没有经过本机确认；社群成员的身份不在备份里，恢复后要重新记。 | 首版 | wp10, wp4 | 隐私说明的要点清单 `docs/privacy/points.md` 列入这三个限制：第一个在第六节，第二个在第二节第 3 点，第三个在第七节，按做不做对方记录备了两种写法；计划：G1 的安全评审对对方记录有结论后定下用哪一种，项目方的正文发布前对照清单核对，记录写在 `docs/status/wp10.md` |

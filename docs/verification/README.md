# 技术验证报告

需求文档列出的十六项技术验证各归一个工作包，第一阶段完成。每项写一份报告，用 [_template.md](_template.md) 的格式，文件名以验证项的两位编号开头。

| 编号 | 验证项 | 负责方 | 文件名示例 |
| --- | --- | --- | --- |
| 01 | 登录架构 | WP1 | `01-login-architecture.md` |
| 02 | 直连的成功率和建立时间 | WP5 | `02-p2p-success-rate.md` |
| 03 | 从中国大陆连接官方服务器 | WP1 | `03-mainland-connectivity.md` |
| 04 | 社群级操作的一致性 | WP2 | `04-community-consistency.md` |
| 05 | 加密历史共享 | WP6 | `05-encrypted-history-sharing.md` |
| 06 | 保留期、文件到期和额度 | WP2 | `06-retention-and-quota.md` |
| 07 | 转让群主和解散社群 | WP2 | `07-transfer-and-dissolve.md` |
| 08 | 手机本地长期保存聊天记录 | WP3 | `08-local-archive.md` |
| 09 | 换手机时的迁移与恢复 | WP4 | `09-migration-and-recovery.md` |
| 10 | 送达确认和补发 | WP5 | `10-delivery-ack.md` |
| 11 | 中继 | WP5 | `11-relay.md` |
| 12 | 国内安卓手机的消息提醒 | WP9 | `12-android-push-china.md` |
| 13 | 向中国大陆手机号发送短信验证码 | WP1 | `13-sms-mainland.md` |
| 14 | 自建服务器的资源占用 | WP1 | `14-selfhost-resources.md` |
| 15 | 应用商店审核 | WP9 | `15-app-store-review.md` |
| 16 | 点对点版 Matrix 的进展 | WP5 | `16-p2p-matrix.md` |

结论只有两种：通过，或者改用需求文档写明的备选方案。改用备选方案时在报告里写明影响，由审核线程在 G1 汇总给项目方。通过标准以需求文档的验证表为准，三项门槛按开发计划的验证门槛表。

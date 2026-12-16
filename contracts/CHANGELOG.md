# 接口约定的改动记录

每次改动接口约定加一行，最新的在最上面。写明日期、改了哪份约定的什么、影响哪些使用方、对应的 PR。CI 按 `OWNERS.yaml` 给每个使用方建一条 issue。

| 日期 | 约定 | 改动 | 影响的使用方 | PR |
| --- | --- | --- | --- | --- |
| 2026-12-16 | C3 邮箱验证码 | `http/client-auth.yaml`：写明邮箱验证码的规则。开始请求对有没有账号的地址回答完全一样，能不能新建账号（注册开关、邀请码、注册限速）改到核对验证码时才判断，所以 `email/start` 和 `phone/start` 不再返回 `USIR_AUTH_INVITE_CODE_REQUIRED`，`email/verify` 和 `phone/verify` 加上 403 以及 `USIR_AUTH_METHOD_DISABLED`、`USIR_AUTH_INVITE_CODE_REQUIRED`、`USIR_AUTH_INVITE_CODE_INVALID`，没带邀请码被拒时要带着邀请码重新开始；写明发送限额、`resend_after_ms`、地址的规范化和 `session_id` 最长 64 个字符 | wp3、wp4、wp5、wp7、wp10 | #27 |
| 2026-12-16 | C4 社群事件、社群错误码、C3 `server_info` 的社群部分 | `org.usir.community.status`：`pending_invites` 改为每人一条 `{user_id, since_ts, channels}`（最多 100 条，另加总数 `pending_total`），避免 5000 人的社群把事件撑过 64 KiB；`rejected` 加可选的 `state_key`，标明被拒的是对谁的禁言；写明对账器会把被拒的事件改回已生效的内容，空间的当前状态就是生效的设置。`USIR_COMMUNITY_LIMIT_EXCEEDED` 改为 `via: callback`，写入时超过频道数或保留天数范围也用它拒绝，`limit` 的取值写进说明；`USIR_COMMUNITY_UNSUPPORTED_CHANGE` 的说明补上几种情况。`http/client-community.yaml`：加 `x-usir-server-info`，写明本包放进 `server_info` 的 `limits`（`owned_communities`、`channels`）和 `retention`（`community_days_default`、`community_days_min`、`community_days_max`） | wp3、wp6、wp8、wp10 | #20 |
| 2026-12-16 | C3 登录、人机验证、接管 | `http/common.yaml`：`LoginResult` 加必填的 `device_id`，App 用 `m.login.token` 登录时必须带上它，否则被登录检查拒绝；`ChallengeAnswer` 写明答案是 1 到 64 字节。`http/client-auth.yaml`：写定 Argon2id 人机验证的算法、`params` 的字段和一个算好的例子；`server_info.registration` 加 `login_methods`，`challenge` 写明每种方式的参数；补全密钥登录、三个接管接口和注册限速的规则。`errors/auth.yaml`：加 `USIR_AUTH_LOGIN_NOT_ALLOWED`（Matrix 登录没有经过模块放行，经登录检查回调返回，403） | wp2、wp3、wp4、wp5、wp7、wp10 | #10 |
| 2026-12-16 | C3 到 C7 初版 | 新建 `events/`、`http/`、`proto/`、`formats/`、`errors/` 的初版文件，第一批测试向量（账号 ID、签名的通用做法、第三方登录的随机数、回调返回的错误应答），错误码生成到四种语言。按评审改了四处：回调直接返回 `USIR_` 码、重试时间统一叫 `retry_in_ms`；Ed25519 严格核对补上对 R 的检查；Schema 去掉 `$id`、引用全用相对路径、每份 OpenAPI 声明自己的鉴权方式；`POST /media/declare` 改为先预留地址再声明 | 全部 | #2 |
| 2026-12-16 | 全局常量 | 新建 `constants.yaml`：命名空间 `org.usir`、`/_usir` 下三组路径前缀、域名和包名的占位值、开发域名 `usir.test` | 全部 | 仓库骨架 |

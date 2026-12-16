# 接口约定的改动记录

每次改动接口约定加一行，最新的在最上面。写明日期、改了哪份约定的什么、影响哪些使用方、对应的 PR。CI 按 `OWNERS.yaml` 给每个使用方建一条 issue。

| 日期 | 约定 | 改动 | 影响的使用方 | PR |
| --- | --- | --- | --- | --- |
| 2026-12-16 | C2 初版 | 新建 `core/usir-types` 里的 C2 接口：`MatrixGateway`、`CryptoGateway`、`Archive`、`Transport`、`Clock`、`Rng`、`SecretStore`、`Connectivity`、`AppLifecycle` 有定义方开工必需的方法，`ServerApi`、`ConversationBackend`、`Signaling`、`IdentityProvider` 只有接口和文档注释；`usir-testkit` 里的四个基础假实现和 Matrix、存档两套一致性测试。C2 不冻结，改动由定义方合并，条件是全部使用方的测试在同一个 PR 里通过 | WP3、WP4、WP5、WP6；WP9 实现平台接口 | #4 |
| 2026-12-16 | C3 到 C7 初版 | 新建 `events/`、`http/`、`proto/`、`formats/`、`errors/` 的初版文件，第一批测试向量（账号 ID、签名的通用做法、第三方登录的随机数、回调返回的错误应答），错误码生成到四种语言。按评审改了四处：回调直接返回 `USIR_` 码、重试时间统一叫 `retry_in_ms`；Ed25519 严格核对补上对 R 的检查；Schema 去掉 `$id`、引用全用相对路径、每份 OpenAPI 声明自己的鉴权方式；`POST /media/declare` 改为先预留地址再声明 | 全部 | #2 |
| 2026-12-16 | 全局常量 | 新建 `constants.yaml`：命名空间 `org.usir`、`/_usir` 下三组路径前缀、域名和包名的占位值、开发域名 `usir.test` | 全部 | 仓库骨架 |

# 错误码

`/_usir` 下的 HTTP 接口出错时返回与 Matrix 相同的结构：

```json
{"errcode": "USIR_AUTH_CODE_INVALID", "error": "调试信息，不给用户看", "attempts_left": 2}
```

- `errcode`：错误码。U社 自己的错误码以 `USIR_` 开头，登记在本目录下，按领域分文件，每个文件归定义那组接口的工作包。
- `error`：给开发者看的调试信息。界面不显示它，文案由界面按错误码和语言生成。
- 参数：错误码登记的参数作为同一层的字段返回，例如 `attempts_left`。参数的命名见下文。

标准的情况用 Matrix 自己的错误码，不另起 `USIR_` 码：`M_MISSING_TOKEN`、`M_UNKNOWN_TOKEN`、`M_FORBIDDEN`、`M_NOT_JSON`、`M_BAD_JSON`、`M_MISSING_PARAM`、`M_INVALID_PARAM`、`M_NOT_FOUND`、`M_UNRECOGNIZED`、`M_LIMIT_EXCEEDED`（带 `retry_after_ms` 和 `Retry-After` 头）、`M_TOO_LARGE`、`M_USER_DEACTIVATED`、`M_USER_SUSPENDED`（账号被暂停后，Synapse 和模块的受限操作都用它拒绝，见 `http/admin-governance.yaml` 的暂停接口）、`M_UNKNOWN`。

## 经 Synapse 回调返回的错误码

模块通过 Synapse 的回调拒绝的操作（建房、邀请、加入、发送和写入状态事件）也直接返回 U社 的错误码，应答和 `/_usir` 接口是同一个形状，只是 HTTP 状态码一律是 403，这是 Synapse 的做法。这些码在登记表里标着 `via: callback`，`http` 必须写 403。

不用“`errcode` 写 `M_FORBIDDEN` 或 `M_LIMIT_EXCEEDED`，U社 的码放在附加字段里”的写法：matrix-sdk 用 ruma 解析错误应答，标准的错误码被解析成固定的类型，附加字段全部丢掉，核心库读不到 U社 的码；`M_LIMIT_EXCEEDED` 还会让 SDK 按 `retry_after_ms` 睡完整段时间再自动重发，而不是把错误交给界面。

模块的写法如下，应答在 Synapse 1.167.0 上实测过，见测试向量 `testvectors/errors/callback.json`：

| 回调 | 写法 |
| --- | --- |
| `user_may_create_room`、`user_may_invite`、`user_may_join_room`、`check_event_for_spam` | 返回 `(Codes.FORBIDDEN, {"errcode": "USIR_…", 参数…})`。Synapse 把这个字典作为附加字段合并在 `errcode` 之后，U社 的码就替换了 `M_FORBIDDEN` |
| `check_event_allowed`，本服务器用户发出的消息和状态事件都经过它 | 抛出 `SynapseError(403, 调试信息, errcode="USIR_…", additional_fields={参数…})` |

服务器模块的公共部分提供这两种写法（`usir_synapse.common.errors`），各子包不自己拼。拒绝别的服务器发来的事件时没有等着看错误码的客户端，不在本节的范围内。另有两个回调带不出 U社 的码：

- `user_may_send_state_event` 不认上面的二元组，返回它只会得到不带参数的 `M_FORBIDDEN`。所以写入状态事件的拒绝一律放在 `check_event_allowed` 里。
- 上传的回调 `check_media_file_for_spam` 被拒绝时，Synapse 一律回应 400 和 `M_UNKNOWN`，错误码和附加字段都丢掉。所以上传时才能发现的问题要尽量在声明那一步先检查，见 `http/client-community.yaml` 的 `POST /media/declare`。

这两种写法都依赖 Synapse 没有写进文档的行为：二元组的返回值，Synapse 源码注明是 "Highly experimental, not officially part of the spamchecker API, may disappear without warning"，官方的回调文档里也没有；`check_event_allowed` 抛出 `SynapseError`，源码注释说这是有模块依赖、将来要换成正式做法的行为。所以用两个测试钉住 `testvectors/errors/callback.json` 里的应答：

- 服务器一侧：集成测试在固定版本的 Synapse 上按每种写法拒绝一次，断言状态码和除 `error` 以外的字段与向量完全一致。测试在 `server/synapse-modules/tests/integration/`，由 WP0 建立，WP1、WP2 写各自回调的测试时沿用。
- 核心库一侧：用 matrix-sdk 实际依赖的 ruma 类型解析向量里的每个应答，断言读得出错误码和全部参数，由 WP3 负责。

升级 Synapse 或 matrix-sdk 时这两个测试必须通过。不通过时先改这里的约定和测试向量，再改实现。

## 参数的名字

参数名只用小写字母、数字和下划线，并且不能是 ruma 当作标准字段解析的名字：`errcode`、`error`、`retry_after_ms`、`soft_logout`、`admin_contact`、`room_version`、`current_version`、`status`、`body`、`info_uri`、`can_upgrade`、`sender`。错误码不是对应的标准码时，ruma 会把这些字段吞掉，核心库读不到（在 ruma-common 0.21.0 上实测）。`tools/gen_constants.py` 检查这一条。

所以 U社 的错误码要告诉客户端多久以后可以重试时，一律用参数 `retry_in_ms`（毫秒），不论它从 `/_usir` 接口还是从回调返回。`/_usir` 接口同时带 `Retry-After` 头；回调的应答不保证有这个头，核心库以 `retry_in_ms` 为准。

核心库把全部错误映射成 `UsirError`：错误码、调试信息和可以重试的时间。可以重试的时间对 `USIR_` 码来自 `retry_in_ms`，对 `M_LIMIT_EXCEEDED` 来自 `retry_after_ms` 或 `Retry-After` 头。经回调返回的码状态是 403，错误码也不是 `M_LIMIT_EXCEEDED`，SDK 不会自动重试，由界面决定怎样提示。

## 登记表的格式

每个文件是一个领域：

```yaml
version: 1
domain: auth              # 文件名去掉 .yaml
owner: wp1                # 与 OWNERS.yaml 里这个文件的负责方一致
prefix: USIR_AUTH_        # 本文件的错误码都以它开头
errors:
  - code: USIR_AUTH_CODE_INVALID
    http: 400             # HTTP 状态码
    doc: 一句话说明什么时候返回
    params: [attempts_left]   # 可选，随错误返回的字段，命名见上文
    retry: false          # 可选，客户端稍后重试能否成功，默认 false
    via: callback         # 可选，经 Synapse 回调返回，http 必须是 403，见上文
```

`python3 tools/gen_constants.py` 把全部错误码生成到 Rust、Python、Dart 和 TypeScript，生成的文件不手改。CI 检查错误码不重复、前缀和归属正确、参数名可用、OpenAPI 文件里引用的错误码都已登记。

| 文件 | 领域 | 定义方 |
| --- | --- | --- |
| `common.yaml` | 公共部分：后台会话、用量检查、房间类别 | WP1 |
| `auth.yaml` | 注册和登录、二次验证、接管、注销、更换密钥 | WP1 |
| `relay.yaml` | 中继凭据 | WP1 |
| `dm.yaml` | 私聊的服务器端规则 | WP1 |
| `community.yaml` | 社群 | WP2 |
| `media.yaml` | 文件的声明和额度 | WP2 |
| `governance.yaml` | 举报、封停、屏蔽 | WP10 |
| `directory.yaml` | 目录 | WP10 |
| `dev.yaml` | 开发登录，只在开发环境 | WP1 |

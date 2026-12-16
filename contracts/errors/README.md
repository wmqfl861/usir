# 错误码

`/_usir` 下的 HTTP 接口出错时返回与 Matrix 相同的结构：

```json
{"errcode": "USIR_AUTH_CODE_INVALID", "error": "调试信息，不给用户看", "attempts_left": 2}
```

- `errcode`：错误码。U社 自己的错误码以 `USIR_` 开头，登记在本目录下，按领域分文件，每个文件归定义那组接口的工作包。
- `error`：给开发者看的调试信息。界面不显示它，文案由界面按错误码和语言生成。
- 参数：错误码登记的参数作为同一层的字段返回，例如 `retry_after_ms`。

标准的情况用 Matrix 自己的错误码，不另起 `USIR_` 码：`M_MISSING_TOKEN`、`M_UNKNOWN_TOKEN`、`M_FORBIDDEN`、`M_NOT_JSON`、`M_BAD_JSON`、`M_MISSING_PARAM`、`M_INVALID_PARAM`、`M_NOT_FOUND`、`M_UNRECOGNIZED`、`M_LIMIT_EXCEEDED`（带 `retry_after_ms`）、`M_TOO_LARGE`、`M_USER_DEACTIVATED`、`M_UNKNOWN`。

模块通过 Synapse 的回调拒绝的操作（建房、邀请、加入、发送和写入状态事件）只能返回 Synapse 认识的错误码，HTTP 状态码一律是 403，这是 Synapse 的做法。这时 `errcode` 是 `M_FORBIDDEN`，登记为可以重试（`retry: true`）的限次类错误用 `M_LIMIT_EXCEEDED`；U社 的错误码放在附加字段 `org.usir.errcode` 里，登记的参数（例如 `retry_after_ms`）照常是同一层的字段。核心库映射错误时先看 `org.usir.errcode`。这些码在登记表里标着 `via: callback`，`http` 必须写 403。

核心库把全部错误映射成 `UsirError`：错误码、调试信息和可以重试的时间（来自 `retry_after_ms`）。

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
    params: [attempts_left]   # 可选，随错误返回的字段
    retry: false          # 可选，客户端稍后重试能否成功，默认 false
    via: callback         # 可选，经 Synapse 回调返回，放在 org.usir.errcode 里；http 必须是 403
```

`python3 tools/gen_constants.py` 把全部错误码生成到 Rust、Python、Dart 和 TypeScript，生成的文件不手改。CI 检查错误码不重复、前缀和归属正确、OpenAPI 文件里引用的错误码都已登记。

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

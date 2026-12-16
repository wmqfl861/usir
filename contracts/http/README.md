# C3 和 C6 的 HTTP 接口

OpenAPI 3.1，每个定义方一组一个文件。服务器模块在 `/_usir/` 下提供三组接口，目录服务是单独部署的公共服务。

| 文件 | 内容 | 定义方 |
| --- | --- | --- |
| `common.yaml` | 共用的部分：错误结构、鉴权方式、共用的数据结构 | WP1 |
| `client-auth.yaml` | `/_usir/client/v1`：服务器信息、注册和登录、二次验证、接管、注销、登录保护口令、更换密钥、中继凭据 | WP1 |
| `admin-auth.yaml` | `/_usir/admin/v1`：后台会话、邀请码、可调数值 | WP1 |
| `dev.yaml` | 开发登录，只在开发域名的服务器上 | WP1 |
| `client-community.yaml` | `/_usir/client/v1`：建立社群、社群预览、文件的声明和额度、服务器可达性 | WP2 |
| `public-community.yaml` | `/_usir/public/v1`：社群预览用的资料 | WP2 |
| `client-governance.yaml` | `/_usir/client/v1`：举报、目录的转发 | WP10 |
| `public-governance.yaml` | `/_usir/public/v1`：互通探测、上架资料、服务器之间转交举报 | WP10 |
| `admin-governance.yaml` | `/_usir/admin/v1`：举报处理、封停、关闭社群、文件、屏蔽名单、目录的身份断言 | WP10 |
| `directory.yaml` | 目录服务的接口（C6） | WP10 |

## 约定

- 路径写全，包括前缀。文件名的前缀决定路径前缀：`client-` 对应 `/_usir/client/v1/`，`public-` 对应 `/_usir/public/v1/`，`admin-` 对应 `/_usir/admin/v1/`，CI 检查。
- 请求和响应的 JSON 对象都带 `v`。时间是毫秒级的 UTC 时间戳，二进制字段是不带填充的 base64url。
- 每个接口写出可能返回的 `USIR_` 错误码：操作上的 `x-usir-errors`。错误码都要在 `contracts/errors/` 里登记，CI 检查。
- `operationId` 在所有文件里唯一，代码生成用它命名。
- `info.x-usir-owner` 是定义方，与 `OWNERS.yaml` 一致；`info.x-usir-status` 是 `draft` 或 `frozen`。
- 跨文件的引用用相对路径，例如 `common.yaml#/components/schemas/LoginResult`、`../formats/key-login.schema.json`。
- 每份文件在自己的 `components.securitySchemes` 里声明用到的鉴权方式，引用 `common.yaml` 里的定义，例如 `matrixAccessToken: {$ref: 'common.yaml#/components/securitySchemes/matrixAccessToken'}`。OpenAPI 只认同一份文档里声明的鉴权方式，不声明的话生成的客户端和模拟服务器不知道这些接口要带令牌。

这一版是初版：接口清单、鉴权、主要字段和错误码按开发计划写出，标着“defined by WPn”的字段由定义方在第一阶段补齐。按 OpenAPI 生成的模拟服务器（C3 和 C6 的假实现）由实现真实版本的工作包维护。

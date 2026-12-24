# 接口约定

工作包之间只通过这里的接口约定协作。每个文件只有一个定义方，按定义方拆开存放，归属和使用方登记在根目录的 [OWNERS.yaml](../OWNERS.yaml)。改动的流程见 [CONTRIBUTING.md](../CONTRIBUTING.md) 的“接口约定”一节：试用期内由定义方合并，PR 打上 `contracts` 标签，并在 [CHANGELOG.md](CHANGELOG.md) 里自己工作包的那张表最上面加一行；合并后 CI 给每个使用方建一条 issue。

| 位置 | 内容 | 定义方 |
| --- | --- | --- |
| `constants.yaml` | 全局常量：命名空间、HTTP 路径前缀、域名、包名的占位值，开发域名 | 集成值守（WP0） |
| [`events/`](events/) | C4：自定义 Matrix 事件的 JSON Schema，按定义方分子目录 | WP2、WP5、WP6、WP4、WP9 各管自己的事件 |
| [`http/`](http/) | C3 和 C6：`/_usir` 接口和目录接口的 OpenAPI，每个定义方一组一个文件 | WP1、WP2、WP10 |
| [`proto/`](proto/) | C5：直连协议的 Protobuf | WP5 |
| [`formats/`](formats/) | C7：账号 ID、签名、身份声明、链接和二维码、密钥文件、备份文件、加密记录的封装等数据格式 | WP4，安卓版本清单归 WP9 |
| [`errors/`](errors/) | 统一的错误码，`USIR_` 开头，按领域分文件 | 定义那组接口的工作包 |
| [`testvectors/`](testvectors/) | 跨语言的测试向量，Rust、Python 和网页端的测试读同一批样例 | WP4，直连协议的样例归 WP5，举报证据的样例归 WP10 |

C1（界面与核心库）和 C2（核心库内部接口）在 `core/usir-ffi`、`core/usir-types` 和 `core/usir-testkit` 里，不在本目录。

这一版是 0A 按开发计划“接口约定”页写出的初版（状态 `draft`），经审核线程评审一次后合并。字段级的细节由各定义方在第一阶段补齐。冻结分两步：账号 ID、密钥推导、签名的通用做法、身份声明和更换链、链接和二维码、事件的类型名和命名空间、直连协议的握手在 G1 冻结；其余在 G2 之后冻结。

## 检查

```sh
python3 tools/ci/contracts.py validate   # 全部静态检查，CI 的 contracts 流水线也跑它
```

它检查：JSON Schema 本身合法、不写 `$id`、`$ref` 都是能解析的相对路径、例子能通过校验（加密记录另查明文的例子）；OpenAPI 合法、路径前缀与文件名一致、`operationId` 不重复、用到的鉴权方式在本文件声明、引用的错误码都已登记；错误码不重复、前缀和归属正确；Protobuf 能编译、包名与目录一致；`events/`、`http/`、`errors/` 下的每个文件都在 `OWNERS.yaml` 里有自己的一条；测试向量与生成结果一致；文件里写的定义方与 `OWNERS.yaml` 一致。

PR 改动了约定文件（各目录的 README 和 CHANGELOG 本身除外）而 `CHANGELOG.md` 没有新增一行时，CI 失败。

## 生成的代码

全局常量和错误码是唯一的来源，生成的文件不手改：

```sh
python3 tools/gen_constants.py            # 改完 constants.yaml 或 errors/ 后重新生成
python3 tools/gen_constants.py --check    # CI 用它检查生成结果与来源一致
python3 tools/gen_constants.py --release  # 还有占位值就失败，发布用的流水线先跑它
```

| 语言 | 常量 | 错误码 |
| --- | --- | --- |
| Rust | `core/usir-types/src/constants.rs` | `core/usir-types/src/error_codes.rs` |
| Python | `server/synapse-modules/usir_synapse/common/constants.py` | `server/synapse-modules/usir_synapse/common/error_codes.py` |
| Dart | `app/lib/generated/usir_constants.g.dart` | `app/lib/generated/usir_error_codes.g.dart` |
| TypeScript | `web/shared/constants.ts` | `web/shared/error_codes.ts` |
| Xcode | `app/ios/Flutter/Constants.xcconfig`，只有官网的域名和包名 | |
| Swift | `app/rust_builder/ios/Core/Constants.swift`，只有包名 | |

Rust 的两个文件由 0B 在 `usir-types` 的 `lib.rs` 里声明为模块（`pub mod constants; pub mod error_codes;`）。常量文件归 WP0；错误码的生成文件谁都可以重新生成（`shared`），改了错误码的工作包把它们一并提交。

标了 `placeholder: true` 的常量是占位值：事件命名空间和包名在 G1 之前定，正式域名、官方服务器名和推送网关的两项在 G2 之前定。定下来就换成正式的值，去掉这个标记。

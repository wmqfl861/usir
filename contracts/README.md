# 接口约定

工作包之间只通过这里的接口约定协作。每个文件只有一个定义方，按定义方拆开存放，归属登记在根目录的 [OWNERS.yaml](../OWNERS.yaml)。改动的流程见 [CONTRIBUTING.md](../CONTRIBUTING.md) 的“接口约定”一节：试用期内由定义方合并，PR 打上 `contracts` 标签，并在 [CHANGELOG.md](CHANGELOG.md) 里加一行。

| 位置 | 内容 | 定义方 |
| --- | --- | --- |
| `constants.yaml` | 全局常量：命名空间、HTTP 路径前缀、域名、包名的占位值，开发域名。生成到 Rust、Python、Dart 和 TypeScript | 集成值守（WP0） |
| `events/` | C4：自定义 Matrix 事件的 JSON Schema，按定义方分子目录 | WP2、WP5、WP6、WP4、WP1 各管自己的事件 |
| `http/` | C3 和 C6：`/_usir` 接口和目录接口的 OpenAPI，每个定义方一个文件 | WP1、WP2、WP10，推送的约定归 WP9 |
| `proto/` | C5：直连协议的 Protobuf | WP5 |
| `formats/` | C7：账号 ID、身份声明、链接和二维码、密钥文件、备份文件等数据格式 | WP4，安卓版本清单归 WP9 |
| `errors/` | 统一的错误码，`USIR_` 开头，按领域分文件 | 定义那组接口的工作包 |
| `testvectors/` | 跨语言的测试向量，Rust、Python 和网页端的测试读同一批样例 | WP4，直连协议的样例归 WP5 |

C1（界面与核心库）和 C2（核心库内部接口）在 `core/usir-ffi`、`core/usir-types` 和 `core/usir-testkit` 里，不在本目录。

骨架阶段这里只有 `constants.yaml` 和 `CHANGELOG.md`。C3 到 C7 的初版由 0A 按开发计划的“接口约定”页写出，经审核线程评审一次后合并。

## 全局常量

`constants.yaml` 是唯一的来源，生成的文件不手改：

```sh
python3 tools/gen_constants.py          # 改完 constants.yaml 后重新生成
python3 tools/gen_constants.py --check  # CI 用它检查生成结果与来源一致
```

| 语言 | 生成的文件 | 用法 |
| --- | --- | --- |
| Rust | `core/usir-types/src/constants.rs` | `usir_types::constants::NAMESPACE`（0B 把它声明为 `usir-types` 的模块） |
| Python | `server/synapse-modules/usir_synapse/common/constants.py` | `from usir_synapse.common import constants` |
| Dart | `app/lib/generated/usir_constants.g.dart` | `UsirConstants.namespace` |
| TypeScript | `web/shared/constants.ts` | `import { NAMESPACE } from "../shared/constants"` |

除开发域名以外都是占位值：事件命名空间和包名在 G1 之前定，正式域名和官方服务器名在 G2 之前定。

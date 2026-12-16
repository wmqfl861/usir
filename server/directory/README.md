<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# 社群目录服务

接口约定里的 C6，由项目方运营，归 WP10。接口见 [contracts/http/directory.yaml](../../contracts/http/directory.yaml)。

目录是一个独立的小服务，用 Rust 写，数据放在 PostgreSQL。它只和服务器打交道：调用 `/v1` 的是各台服务器上的模块，App 的搜索经自己服务器的模块转发，目录看不到用户的账号和地址。

## 工作方式

1. 群主上架、修改上架资料或下架时，社群所在服务器的模块调用 `POST /v1/submit`，正文里只有服务器名和空间编号。
2. 目录按 Matrix 的服务器发现规则找到这台服务器，拉取 `GET /_usir/public/v1/listing/{space_id}`，拿到社群名片和空间的建房事件。一个社群第一次拉取成功之前，先问 `GET /_usir/public/v1/version`，对方要显示运行着 U社 的模块并且有 `listing` 这项功能，否则拒收。显示了的回答记一天，其他回答记一小时，连不上的不记，跟着拉取的重试走。这个回答可以伪造，所以它只是兼容性的判断，真正的核对是下一步。
3. 核对建房事件：房间版本 12，类型是空间，按第 12 版的规则算出的哈希等于空间编号，建房者和附加的建房者都属于这台服务器。再核对名片：是这个社群的、格式合法、不是仅限邀请。核对不过的拒收，提交方收到 403 `USIR_DIRECTORY_REJECTED` 和原因。建房事件只用来核对，不保存。
4. 名称、简介和标签命中过滤关键词的，进入人工审核队列，不进索引。提交方得到的回答和正常收录一样，不透露关键词。
5. 收录后每天复查一次。返回 404 立即下架。连不上时改为每小时试一次，从第一次失败算起连续 7 天连不上就下架，之后每天再试，30 天内恢复的重新收录。

提交时目录当场拉取一次，最多等 `submit_wait_ms`，所以拒收的原因能直接回给提交方；超时的在后台拉完，提交方收到 202。

每个社群在库里的状态：

| 状态 | 含义 |
| --- | --- |
| `pending` | 已提交，还没拉取成功。服务器连不上时再试几次，仍然不行就忘掉 |
| `listed` | 在索引里 |
| `review` | 命中关键词，等运营者审核。运营者通过的是当时的内容，内容再变要重新审核 |
| `delisted` | 服务器说没有上架（404），或者拿出了核对不过的资料 |
| `unreachable` | 连续 7 天连不上而下架，仍在复查 |
| `removed` | 运营者下架，恢复之前拒收它的提交 |
| `rejected_server` | 所在服务器在拒收名单上 |

### 拒收的原因

403 `USIR_DIRECTORY_REJECTED` 的 `reason` 参数：

| `reason` | 含义 |
| --- | --- |
| `server_rejected` | 服务器在拒收名单上 |
| `removed` | 这个社群被运营者下架了 |
| `not_usir_server` | `GET /_usir/public/v1/version` 没有显示 U社 的模块和 `listing` 这项功能 |
| `creator_not_on_server` | 建房者或附加的建房者不属于提交的服务器 |
| `create_event_hash_mismatch` | 建房事件的哈希不等于空间编号 |
| `not_create_event`、`create_event_has_room_id`、`unsupported_room_version`、`not_a_space`、`create_event_not_canonical` | 拿到的不是房间版本 12 的空间的建房事件 |
| `card_for_other_community` | 名片上的服务器名或空间编号和提交的不一致 |
| `invite_only` | 仅限邀请的社群不能上架 |
| `card_invalid`、`listing_invalid`、`listing_invalid_json` | 名片或应答的格式不对 |

## 拉取的安全限制

拉取的地址来自任何人都能提交的服务器名，所以目录不能被用来探测内网：

- 只连公网地址。DNS 解析的结果、SRV 指向的地址和 IP 字面量都先过滤，回环、内网、链路本地、组播、文档用、运营商 NAT、NAT64 里的内网地址等一律不连。
- 拉取上架资料不跟随重定向。查 `.well-known` 时最多跟随 5 次，每一跳同样只连公网地址。
- 不走代理，只用 HTTP/1.1，连接和整个请求都有超时，应答超过 `max_response_bytes` 就中止。
- 只有开发和测试能打开 `allow_private_addresses`，`static_hosts` 也只能和它一起用。

## 隐私

- 库里只有公开的名片、核对结果和运营者的决定，没有账号、没有地址。
- 限速用调用方的地址，但地址只作为每次启动随机生成的密钥的 HMAC 输入，结果只在内存里，重启就没有了。地址不写日志。
- 默认的日志过滤只保留本服务的 info，第三方库只记警告，因为它们的调试日志会写出连接的地址。
- 测试 `tests/privacy.rs` 跑完一轮上架、拒收、下架和断线之后，检查数据库和日志里没有账号 ID 和地址。

## 搜索

搜索用 `POST /v1/search`，搜索词放在请求体里，不进网址，因为代理和服务器都会把网址写进日志。

PostgreSQL 自带的功能就够用，不装扩展：每张名片拆成一组词元，存进带 GIN 索引的 `text[]`，查询要求包含全部查询词元。

- 文本先做 NFKC 规范化并转小写，全角字母和数字因此等同半角。
- 中日韩文字按单字和相邻两字建词元，查询按相邻两字匹配，“俱乐部”能找到“上海桌游俱乐部”。
- 其他文字按词建前 2 到 20 个字符的前缀，“scien”能找到“science”。
- 分类、标签和语言是带前缀的过滤词元，例如 `#c:games`、`#t:桌游`、`#l:zh`。
- 名称里包含查询词的排在前面，其余按成员数排序，成员数相同的较新的在前。

关键词过滤也先做同样的规范化，并且在去掉空格和标点之后再比一次，“赌 博”也会命中“赌博”。

## 配置

配置是一个 TOML 文件，各项和默认值见 [config/example.toml](config/example.toml)。开发用的有两份：在开发环境旁边直接运行时用 [config/dev.toml](config/dev.toml)，作为开发环境里的容器运行时用 [config/dev-compose.toml](config/dev-compose.toml)。

| 环境变量 | 作用 |
| --- | --- |
| `USIR_DIRECTORY_CONFIG` | 配置文件的路径，也可以用 `--config` 指定，默认 `/etc/usir-directory/config.toml` |
| `USIR_DIRECTORY_DATABASE_URL` | 覆盖配置里的数据库地址，带密码的地址放这里，不写进文件 |
| `USIR_DIRECTORY_LOG` | 日志过滤，写法同 `RUST_LOG` |

数据表的迁移在启动时自动执行，脚本在 [migrations/](migrations/)，发布过的脚本不再修改，只追加新的。

`usir-directory --health` 用同一份配置，向正在运行的服务的监听地址（`0.0.0.0` 换成本机回环）请求 `GET /health`，200 时退出码为 0，否则为 1。服务连得上数据库时才回 200。容器的健康检查用它，因为镜像里没有 shell 和 curl。

## 容器镜像

[Dockerfile](Dockerfile) 在仓库根目录构建，因为服务把 `core/usir-types` 里生成的错误码和常量编译进自己：

```sh
docker build -f server/directory/Dockerfile -t usir-directory .
docker run --read-only -v ./config.toml:/etc/usir-directory/config.toml:ro usir-directory
```

- 构建用和 [rust-toolchain.toml](rust-toolchain.toml) 同一版本的官方 Rust 镜像，版本对不上时构建直接失败。运行用 distroless 的 `cc-debian13:nonroot`，只有 glibc、libgcc 和 CA 证书，没有 shell 和包管理器，以 uid 65532 运行，不写磁盘，所以可以用只读的根文件系统。
- 两个基础镜像都按摘要固定。升级时查到新标签的摘要，把标签和摘要一起改掉，Rust 镜像随 `rust-toolchain.toml` 一起升级。
- [Dockerfile.dockerignore](Dockerfile.dockerignore) 只放进构建读的文件，`target/` 和仓库的其他部分都不进构建上下文。
- 监听 `8090` 端口（配置里写 `0.0.0.0:8090`），日志写到标准输出，不带颜色。

开发环境里的目录用 [config/dev-compose.toml](config/dev-compose.toml)：数据库是容器 `directory-db`，直接从 `hs1:8008` 和 `hs2:8008` 拉取上架资料，不经过入口代理。

## 开发和测试

```sh
docker run -d --name usir-dir-pg -p 127.0.0.1:55432:5432 \
  -e POSTGRES_USER=directory -e POSTGRES_HOST_AUTH_METHOD=trust postgres:18-alpine
export USIR_DIRECTORY_TEST_DATABASE_URL=postgres://directory@127.0.0.1:55432/directory
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo deny --locked check
```

工具链固定在 [rust-toolchain.toml](rust-toolchain.toml)，与核心库同一个版本。[deny.toml](deny.toml) 规定依赖的许可、漏洞公告和来源：只用宽松许可，不用 OpenSSL 和 ring，TLS 统一走 rustls 加 aws-lc-rs。流水线是 `.github/workflows/directory.yml`，归集成值守。

集成测试每个用例新建一个数据库，用完删除，所以测试用的账号要有建库的权限。没有设置 `USIR_DIRECTORY_TEST_DATABASE_URL` 时集成测试直接失败，不会跳过。

- `tests/directory_loop.rs`：上架的闭环、别的服务器冒名提交、没有 U社 模块的服务器被拒收、404 和 7 天连不上（用手动时钟压缩时间）、关键词审核、运营者的下架和拒收名单、请求校验、翻页和限速。
- `tests/fetch_safety.rs`：内网地址一次都不连，慢的、过大的和重定向的应答被中止。
- `tests/privacy.rs`：库和日志里没有账号和地址。
- `tests/create_event_fixtures.rs`：建房事件的哈希算法和 Synapse 算出的房间编号一致。`tests/fixtures/create_events.json` 由同目录下的脚本用 Synapse 生成。

在开发环境旁边运行：`cargo run -- --config config/dev.toml`。

## 还没有做的

- 管理接口 `/admin/v1` 和治理后台的身份断言，在第三阶段做。
- 举报的接收 `POST /v1/reports`，在第二阶段随举报的转交一起做。

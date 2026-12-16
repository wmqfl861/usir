# Synapse 模块

| 包 | 内容 | 负责方 |
| --- | --- | --- |
| `usir_synapse` | 正式的模块包，入口是 `usir_synapse.UsirModule`。子包 `common`、`auth`、`relay`、`dm` 归 WP1，`community`、`retention`、`media` 归 WP2，`governance`、`directory` 归 WP10。子包之间只通过 `common` 协作 | 见 `OWNERS.yaml` |
| `usir_synapse_dev` | 只用于开发和测试的登录接口 `POST /_usir/client/v1/auth/dev/login`，直接签发登录令牌。不进发布的镜像，服务器名不在 `usir.test` 之下时拒绝加载 | WP1 |

`pyproject.toml` 定义的发布包 `usir-synapse` 只包含 `usir_synapse`（连同各子包的升级脚本）。开发环境通过 `PYTHONPATH` 直接加载源码，两个包都能用。

```sh
pip install -r requirements-dev.txt   # Synapse 1.167.0、pytest、ruff
ruff check . && ruff format --check .
python -m pytest                      # 全部测试，含真实 Synapse 上的集成测试
python -m pytest -m "not integration" # 只跑单元测试
```

## 模块配置

```yaml
modules:
  - module: usir_synapse.UsirModule
    config:
      service_localpart: usir-service            # 服务账号，默认 usir-service
      admin_api_base_url: http://127.0.0.1:8008  # 本机监听的地址，不经入口代理
      subpackages: [auth, relay, dm, community, retention, media, governance, directory]
      tunables: {}                               # 可调数值的部署默认值，键是 <子包>.<名称>
      admin_origins: []                          # 治理后台另外的来源，例如 https://admin.example
      auth: {}                                   # 每个子包一节自己的配置
```

加载时建立公共部分，依次调用启用的子包的 `setup`。之后的启动在后台进行：主进程上执行升级脚本、建立服务账号，所有进程读取可调数值，再调用各子包的 `start`。启动完成之前，`/_usir` 的请求先等待；启动失败时这些请求一律返回 503 `USIR_SERVICE_UNAVAILABLE`，错误写进日志。`UsirModule` 只能配置一次。

## 公共部分（`usir_synapse/common/`）

由 0A 写出初版，之后归 WP1 维护。对照的是接口约定页 C3 末尾的表。

| 文件 | 内容 |
| --- | --- |
| `router.py` | `/_usir` 的统一入口。三组接口各注册一个资源，子包用 `ctx.router.add(Group, 方法, 路径模板, 处理函数, access=…, owner=…)` 登记路由。`Access.NONE` 不鉴权，`Access.USER` 校验 Matrix 访问令牌，`Access.ADMIN` 校验治理后台的会话 cookie（核验器由 WP1 用 `install_admin_sessions` 装上）。后台的写操作必须是 JSON，并且不能来自其他站点。请求体由 `Call.json()` 严格解析，超过 64 KiB 返回 413，格式错误时不把内容写进日志 |
| `errors.py` | `UsirError(错误码, **参数)`：HTTP 状态和允许的参数取自 `contracts/errors/` 的登记，带 `retry_in_ms` 时同时给出 `Retry-After`。`/_usir` 的处理函数和 `check_event_allowed` 里抛出它；`user_may_create_room`、`user_may_invite`、`user_may_join_room`、`check_event_for_spam` 里返回 `callback_rejection(错误码, **参数)`，状态码固定是 403。两种写法客户端收到的都是 `USIR_` 码本身，细节和不能用的回调见 `contracts/errors/README.md` |
| `ratelimit.py`、`state.py` | 按来源地址限速：只在内存里计数，不写日志，不入库，IPv6 按 /64 前缀计，地址经每次启动都不同的密钥散列后才作为键。内存状态集中在可替换的 `StateStore` 接口后面 |
| `tunables.py` | 可调数值：子包在 `setup` 里 `define`，部署可在配置里改默认值，管理接口改动后立即生效并存进 `usir_common_tunables` |
| `usage.py` | 用量检查：各入口放行前调用 `ctx.usage.check(账号, "<子包>.<动作>", …)`。默认不做限制，WP10 装上自己的实现 |
| `rooms.py` | 房间的类别：私聊、社群的空间和三类频道，或者都不是。`dm` 和 `community` 各登记自己的判断，两者结论不一时都不算 |
| `hooks.py` | 子包之间的钩子：注销账号前的检查、关闭社群（这两个出错会传给调用方）、社群解散、上架资料变化、账号被封停（这三个只通知，出错只记日志） |
| `service.py` | 服务账号（服务器管理员，不受 Synapse 的限速）和本机 Synapse 管理接口的客户端：清除历史、删除和隔离文件、让设备下线、暂停和停用账号、删除房间、查询其他服务器是否可达。访问令牌存在 `usir_common_service_account`，失效时在同一台设备上换新的 |
| `migrations.py` | 数据表的升级脚本和迁移器，规则见下一节 |
| `tasks.py` | 定时任务只在负责后台任务的那个进程上运行，同一任务不会重叠；延时任务同名的后来者替换先前的 |
| `context.py` | `ModuleContext`：以上各部分合在一个对象里，交给每个子包 |
| `testing.py` | 单元测试用的假 `ModuleApi`（SQLite 内存库、手动推进的时钟）、假请求和假的管理接口，各子包的测试都用它。运行时不会用到 |

`constants.py` 和 `error_codes.py` 由 `tools/gen_constants.py` 从 `contracts/` 生成，不手改。

## 子包

每个子包是 `usir_synapse/<子包>/__init__.py`，提供：

```python
OWNER = "wp2"


def setup(ctx: ModuleContext, config: Mapping[str, Any]) -> None:
    """同步执行：定义可调数值、登记路由、注册 Synapse 回调和钩子"""


async def start(ctx: ModuleContext) -> None:  # 可选
    """升级脚本执行完、可调数值读好之后：启动定时任务等"""
```

子包之间不互相导入，只通过 `ctx` 里的钩子、房间类别和用量检查协作。测试放在 `tests/<子包名>/` 下，归对应子包的负责方。

WP1 的注册和登录检查要放行服务账号：它由模块经模块接口注册，不带来源地址，也不带第三方身份。

## 数据表和升级脚本

- 每个子包的脚本放在 `usir_synapse/<子包>/migrations/`，文件名是 `NNN_说明.sql`，从 001 起连续编号。合并之后的脚本不再修改，改动写成新脚本。
- 脚本里出现的表和索引都以 `usir_<子包>_` 开头。模块不读写 Synapse 自己的表，需要时经 Synapse 的管理接口完成。
- 只允许 `CREATE TABLE`、`CREATE [UNIQUE] INDEX`、`ALTER TABLE`、`DROP TABLE`、`DROP INDEX`、`INSERT`、`UPDATE`、`DELETE`。SQL 要同时能在 PostgreSQL（部署）和 SQLite（单元测试）上运行，参数用 `?`。
- 语句以行末的 `;` 分隔，`;` 不出现在别处；`--` 开始注释。
- 启动时在主进程上把所有待执行的脚本放在一个事务里执行，各子包的版本记在 `usir_common_schema_versions`。数据库比代码新时停止启动，不支持降级。

`tests/common/test_migrations.py` 检查仓库里的每一个脚本。

## 日志

模块的日志不含消息内容、密钥、令牌、IP 地址、手机号和邮箱。Synapse 自己会记下每个请求的方法、路径和错误信息，所以这些数据只能放在请求体里，不能放进路径、查询参数或错误信息。Synapse 的访问日志（`synapse.access`）带客户端地址，正式部署的日志配置要把它关掉或去掉地址，这属于 WP1 的生产配置基线。

## 测试

- 单元测试（`tests/common/`、`tests/dev/` 等）用 `usir_synapse.common.testing` 里的假实现，全部同步完成，不需要网络和数据库。
- 集成测试（`tests/integration/`）在子进程里启动真实的 Synapse 1.167.0（SQLite），加载 `UsirModule`、开发登录模块和只供测试的 `probe_module`，经 HTTP 检查访问令牌、后台会话和来源检查、按地址限速、服务账号调用管理接口、格式错误的请求体不进日志，以及回调拒绝请求时的应答与 `contracts/testvectors/errors/callback.json` 完全一致（这依赖 Synapse 没有写进文档的行为，升级 Synapse 时这个测试必须通过）。
- PostgreSQL 上的启动由开发环境的冒烟测试（`tools/dev/env.sh smoke`）覆盖。

# 本地开发环境

用根目录的 `tools/dev/env.sh` 操作，不用直接调用 compose。

```sh
tools/dev/env.sh up      # 启动并等到健康
tools/dev/env.sh smoke   # 冒烟测试
tools/dev/env.sh logs hs1
tools/dev/env.sh down    # 停止，保留数据
tools/dev/env.sh reset   # 停止并删除数据
```

| 服务 | 说明 |
| --- | --- |
| `hs1` | Synapse 1.167.0，服务器名 `hs1.usir.test`，客户端 API 发布在 `http://127.0.0.1:8008`。模块直接从 `server/synapse-modules/` 的源码加载 |
| `hs1-db` | PostgreSQL 18，只在 compose 的内部网络上，免密码连接 |

`synapse/common.yaml` 是各台开发服务器共用的配置，`synapse/hs1.yaml` 是这一台自己的配置，后加载的覆盖前面的顶层键。签名密钥在第一次启动时由 Synapse 生成，存在数据卷里，不进仓库。

开发环境的限速比生产的基线宽得多，因为测试会从同一个地址连续登录和发消息。生产的配置基线归 WP1。

0A 把这里扩成两台互相联邦的服务器（`hs1.usir.test`、`hs2.usir.test`），各带 PostgreSQL、coturn 和入口代理，外加邮件、短信、第三方登录和推送的替身。

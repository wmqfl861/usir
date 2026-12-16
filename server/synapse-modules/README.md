# Synapse 模块

| 包 | 内容 | 负责方 |
| --- | --- | --- |
| `usir_synapse` | 正式的模块包。子包 `common`、`auth`、`relay`、`dm` 归 WP1，`community`、`retention`、`media` 归 WP2，`governance`、`directory` 归 WP10。子包之间只通过 `common` 协作 | 见 `OWNERS.yaml` |
| `usir_synapse_dev` | 只用于开发和测试的登录接口 `POST /_usir/client/v1/auth/dev/login`，直接签发登录令牌。不进发布的镜像，服务器名不在 `usir.test` 之下时拒绝加载 | WP1 |

`pyproject.toml` 定义的发布包 `usir-synapse` 只包含 `usir_synapse`。开发环境通过 `PYTHONPATH` 直接加载源码，两个包都能用。

```sh
pip install -r requirements-dev.txt   # Synapse 1.167.0、pytest、ruff
ruff check . && ruff format --check .
python -m pytest
```

测试放在 `tests/<子包名>/` 下，归对应子包的负责方。模块不读写 Synapse 自己的数据表，需要时经 Synapse 的管理接口完成。

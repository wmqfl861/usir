# 端到端测试

端到端测试用命令行客户端 `usir-cli` 驱动真实的核心库，连接本地开发环境里的服务器，走完整的流程。每个工作包一个子目录 `wp<编号>/`，归各自的工作包；`g2/` 是闸口 G2 的贯通测试，框架归 WP3，各工作包的步骤各写一个文件。

本地运行前先 `tools/dev/env.sh up`。主干上的全量端到端测试每晚由 `e2e-nightly` 流水线运行，失败时自动建 issue，由集成值守分诊。

每晚的流水线先起开发环境、跑冒烟测试，再在同一个环境里依次跑各工作包的套件，每个套件一步，只要环境起来了就跑，冒烟测试失败也不影响。先跑宽松限速下的套件，然后换成配置基线的限速（`USIR_DEV_LIMITS=baseline tools/dev/env.sh up`，重启两台服务器，模块在内存里的计数随之清零），再跑测量基线的套件。另有一个任务在自己的运行器上和它们并行，跑 WP1 的 5000 人社群模拟（下表最后两行），用自己的一套开发环境，一开始就是配置基线的限速。要把新的套件接进去，告诉集成值守怎么运行它、需要什么环境和哪种限速、大约多久，以及它会用掉哪些限额（例如每个地址的验证码数）。现在接入的有：

| 套件 | 运行方式 | 说明 |
| --- | --- | --- |
| `wp1/login_architecture.py` | 模块的 Python 环境（`pip install -r server/synapse-modules/requirements-dev.txt`），`PYTHONPATH=server/synapse-modules python tests/e2e/wp1/login_architecture.py --database` | 登录架构，约两分钟。从本机地址发 5 封验证码，hs1 对一个地址先允许 10 封、之后每小时 10 封，所以同一个环境一小时内只跑一遍，或者先 `docker compose -p usir-dev restart hs1` |
| `wp1/sms_delivery.py` | 宽松限速，只用标准库。流水线每次随机生成三个大陆手机号码，写成 `标签,号码` 的号码表（`t01-移动-测试,+86138…`），然后 `python3 tests/e2e/wp1/sms_delivery.py send --server http://127.0.0.1:8008 --numbers <号码表> --rounds 2 --gap 61 --out run.jsonl --pow-helper http://127.0.0.1:8090/_fake/pow`，再 `report --sent run.jsonl --strict --numbers <号码表> --fake http://127.0.0.1:8090 --json <结果>` | 验证 13 的到达率脚本在开发环境里走一遍：hs1 的模块把验证码短信发到替身，约 70 秒。`--strict` 下有请求被服务器拒绝、有验证码没在 60 秒内到达、有到达对不上请求都算失败；流水线再用 jq 核对 6 条全部发出。用掉本机地址每小时 10 条短信里的 6 条（和邮件分开计），冒烟测试另用 1 条。输出里只有标签，没有号码 |
| `wp2/`（pytest） | 宽松限速，在 `tests/e2e/wp2/` 里 `USIR_E2E_REQUIRE_ENV=1 python -m pytest -q -p no:cacheprovider -rs .`，模块的 Python 环境里有 pytest | 社群服务跨两台服务器的测试：联邦、批量操作做到一半时用 SIGKILL 杀掉 hs1、压缩时间的保留期，约 4 分钟。会重启 hs1 和 hs2、改可调数值，结束时复原，所以不和别的套件同时跑。设了 `USIR_E2E_REQUIRE_ENV=1`，环境没起来就报错，不是全部跳过 |
| `wp10/reports.py` | 宽松限速，只用标准库，`python3 tests/e2e/wp10/reports.py` | 举报经 hs1 提交，对照 hs1 自己的事件副本核对，运营者在后台看到和处理，25 项，约 20 秒。开始时重启 hs1 和 hs2；要 `env.sh up` 生成的证据密钥。不打印登录链接和会话密钥 |
| `wp10/handover.py` | 宽松限速，只用标准库，`python3 tests/e2e/wp10/handover.py`，排在 `reports.py` 之后 | 举报从 hs1 转交给扮演官方服务器的 hs2 和社群目录：hs2 对照自己的副本重新核对证据，用转交过来的会话密钥解开加密消息，不留举报人的账号和会话密钥；上架的社群的举报也进目录的举报队列；选择不转交时 hs2 收不到，冒用 hs1 名义的通知被丢弃。26 项，约 40 秒。开始时重启 hs1 和 hs2；两台各用自己的证据密钥；目录要用 `env.sh up` 从当前代码构建的镜像。在目录里上架一个社群，结束时下架。不打印登录链接和会话密钥 |
| `wp1/batch_approvals.py` | 配置基线的限速（`USIR_DEV_LIMITS=baseline tools/dev/env.sh up`），只用标准库，`python3 tests/e2e/wp1/batch_approvals.py` | 配置基线的验收标准：审核人连续批准 10 人进 30 个频道，一半新成员在 hs2，约两分钟。每次新建 15 个账号和 31 个房间，只用开发登录，不用验证码。宽松限速下退出 2 |
| `wp10/browser/console.mjs` | 排在批量批准之后，配置基线的限速，和真正的服务器一样。Node 的版本在 `tests/e2e/wp10/browser/.nvmrc`；在这个目录里 `npm run licenses`、`npm ci`、`npx playwright install --with-deps chromium`，然后 `npm test` | 管理后台在 Chromium 里的检查，24 项，约 6 秒，装浏览器另要约一分钟。自己用 `tools/dev/env.sh admin hs1 link` 签一次性链接，不打印链接和 Cookie，不重启服务器。用过的链接再兑换一次，算一次被拒的兑换，不用验证码 |
| `wp1/resources.py` | 另一个任务，配置基线的限速（`USIR_DEV_LIMITS=baseline tools/dev/env.sh up`），只用标准库，`docker update` 要能用。`python3 tests/e2e/wp1/resources.py --target hs1 --members 5000 --remote 50 --out <结果>` | 验证 14（[报告](../../docs/verification/14-selfhost-resources.md)）：hs1 的 Synapse 和 PostgreSQL 限在 0 号核、Synapse 限 2 GB，用 WP2 的 `scale.py` 在 hs1 上建 5000 人的社群（50 人在 hs2），期间记内存、CPU 和存储，跑完把核和内存还原。运行器的 4 个核上约 80 分钟。`scale.py` 有一步失败、有容器内存不足或者 hs1 的 Synapse 超过 2 GB 的 75% 时失败。结果的 JSON 行作为运行的附件留 30 天，只有测试账号，没有地址和令牌 |
| `wp1/federation_burst.py` | 接在 `resources.py` 之后，同一个社群：`--stamp` 和 `--room` 取自它最后写的摘要（`space_stamp`、`general`） | hs1 上 2000 名成员重新登录、hs2 上 10 名成员经 hs1 重新加入频道，约 2 分钟。有一次加入失败、hs1 答过 hs2 429，或者 hs2 对 hs1 退避时失败。结果同样作为附件 |

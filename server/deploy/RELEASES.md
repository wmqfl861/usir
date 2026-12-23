# 服务器的版本

每台 U社 服务器每天从这个仓库读一次最新版本的编号，和自己的比（怎样做、为什么这样做，见 [ADR 0019](../../docs/adr/0019-newer-versions.md)）。有新版本时 `bin/selfcheck` 会说；有安全更新时日志里每天有一条警告，用 `--operator-email` 留了邮箱的还会收到一封邮件。

## 怎样升级

在服务器上再运行一次安装脚本，不用带选项。安装时用 `--home` 换过目录的，这次也要带上：

```sh
curl -fsSLO https://raw.githubusercontent.com/wmqfl861/usir/main/server/deploy/install.sh
sudo bash install.sh
```

脚本先做一次备份，数据和设置不变，服务中断不到一分钟。细节见[部署说明的“升级”](README.md#升级)。标着“安全更新”的请当天升级：漏洞怎么回事，从修复公开的那一刻起谁都看得到。

## 第 1 版（2026-12-23，安全更新）

第一个有编号的版本。在它之前装的服务器不会自己查新版本，请都升级到这一版。

- Synapse 升到 1.167.1，修好 5 个严重的漏洞：别的服务器能绕过房间的授权规则，伪造本服务器用户的事件和邀请。
- 服务器从这一版起每天查有没有新版本，不想查的加 `--update-check no`。
- Synapse 不再把不加密的消息里的字另外存进搜索索引。App 用不到这个索引，而撤回的消息会一直留在里面。

## 什么时候加一版

给改服务器的人看的。一处改动要让别的服务器的运营者也装上时，在同一个 PR 里加一版：

- 固定的组件（Synapse、PostgreSQL、Caddy、coturn、Valkey、Sygnal）换了版本；
- 服务器自己的漏洞修好了，不论是哪个工作包的；
- 会丢数据、或者让功能用不了的错误修好了。

平常的新功能和小修改不单独加，和下一版写在一起。

加一版要改两处，测试 `tests/deploy/test_updates.py` 核对它们一致：

1. `server/synapse-modules/usir_synapse/release.json`：`release` 加一，`date` 写当天，`components` 写固定的版本；修好漏洞的，`security` 写成和 `release` 一样。服务器只读前三个，`components` 是给人看的，也用来核对镜像。
2. 这一页：在最上面加一节，标题照现有的写，修好漏洞的加“，安全更新”。写清楚修了什么、不升级会怎样，不写怎样攻击。

合并到 `main` 就算发布：安装脚本默认装的就是 `main`，别的服务器在一天之内看到。编号只增不减，加错了就再加一版。

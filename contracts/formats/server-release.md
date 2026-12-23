# 服务器版本清单

定义方是 WP1。服务器的每一版有一份清单，由项目方签名。安装和升级时照它下载代码，装好的服务器每天读它，看有没有新版本。为什么这样做见 [ADR 0022](../../docs/adr/0022-signed-server-releases.md)。结构见 [server-release.schema.json](server-release.schema.json)，签名按 [signing.md](signing.md)，`ctx` 是 `usir:server-release:v1`。

| 字段 | 内容 |
| --- | --- |
| `archive_sha256`、`archive_size` | 代码包的 SHA-256（小写十六进制）和字节数 |
| `commit` | 代码包是从哪个提交打的 |
| `release`、`security`、`date` | 编号、最近一次修好漏洞的那一版的编号、日期，和代码包里的 `usir_synapse/release.json` 一样 |
| `install_sha256` | 代码包里 `server/deploy/install.sh` 的 SHA-256，给想手工核对安装脚本的运营者用 |
| `next_keys` | 可选。换过发布密钥时带上，见下 |
| `sig` | 用项目方现在的两把发布密钥中的任何一把签名 |

`release` 比装着的小的，不装，也不当作新版本。

## 文件的写法

规范 JSON 写成一行，末尾一个换行，不超过 64 KiB，最后一个字段是 `sig`。不是这样的一律拒绝。没有签的清单是同一行去掉 `sig`，也就是签名的输入，不带换行；它的 SHA-256 叫核对码，看过的和要签的是不是同一份，比核对码就知道。

安装脚本在最小的系统上运行，没有读 JSON 的工具。它把末尾的 `,"sig":"…"}` 切掉、补上 `}`，剩下的就是签名的输入，字段按名字在里面找。所以以后加字段时：

- 名字按码位排在 `sig` 前面；
- 名字在整份文件里只出现一次，`next_keys` 的各项里也不能有。

核对的一方不认识的字段一律不管。

## 地址

- 清单是主干上的 `server/deploy/signed-release.json`，从 `https://raw.githubusercontent.com/wmqfl861/usir/main/server/deploy/signed-release.json` 读。这个地址写在每一台服务器里，以后不变。
- 代码包是 `https://github.com/wmqfl861/usir/releases/download/server-v<release>/usir-server-<release>.tar.gz`。这一版的 `install.sh` 单独放一份在旁边。
- 代码包先放好，清单后进主干。

## 代码包

用 gzip 压缩的 tar，由 `tools/release/` 的脚本从那个提交打出来。里面只有一个目录 `usir-server-<release>/`，结构和仓库一样，只装安装脚本用得到的目录和许可证。

从同一个提交重新打一遍，解开压缩以后每个字节都一样。压缩以后的样子随 gzip 的版本变，所以核对时比解开以后的。

## 发布密钥

项目方有两把，平时用一把，另一把备用，分开存放。公钥是 `contracts/constants.yaml` 的 `server_release_keys`（两个不带填充的 base64url，密钥有了再加），安装脚本和服务器的模块各带一份。

换密钥时两把一起换。`next_keys` 的一项是新的两把，由旧的任何一把签名：

```json
{"ctx":"usir:server-release-keys:v1","keys":["<公钥>","<公钥>"],"sig":"<签名>"}
```

换过以后，清单马上改用新的密钥签，并且从此一直带着 `next_keys`，按先后放每一次更换。

一把公钥只能出现在一组里，换掉的不再用。要是只换其中一把，换掉的那把还能回来：拿着它的人把后来的更换从 `next_keys` 里去掉，留着的那把签过的旧的一组就又算数了。

## 怎样核对

1. 文件是上面那样的一行，`ctx` 对。
2. 从自己带着的两把公钥开始，把 `next_keys` 从头到尾看一遍。一项的签名用现在信任的任何一把核对得过，就换成这一项的两把；核对不过就跳过，那是更早的更换。
3. 看完以后，用这时信任的任何一把核对清单的 `sig`，通过了才用里面的字段。
4. 下载的代码包，字节数和 SHA-256 都对上才解开。

安装脚本用系统里的 OpenSSL 核对签名，它不查小阶点（[signing.md](signing.md) 核对的第 4 步）。这里不要紧：公钥是项目方自己的，R 是小阶点的签名只有拿着私钥的人造得出来。CI 和服务器的模块都按 signing.md 严格核对，所以主干上不会有两边结论不一样的清单。

## 测试向量

[`server-release/manifest.json`](../testvectors/server-release/manifest.json)：`sign` 是签名的结果，逐字节对得上；`read` 是信任某两把公钥的人读一份文件的结果，包括一次和两次更换、跳过的更换、换掉的密钥、内容被改过和写法不对的文件。安装脚本、模块和签名的网页都用它测试。

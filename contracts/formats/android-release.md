# 安卓版本清单

定义方是 WP9。官网上的一份 JSON，官网版的 App 据此检查更新。结构见 [android-release.schema.json](android-release.schema.json)，签名按 [signing.md](signing.md)，`ctx` 是 `usir:android-release:v1`。

| 字段 | 内容 |
| --- | --- |
| `version_code`、`version_name` | 版本号和版本名 |
| `url` | 安装包的下载地址 |
| `sha256`、`size` | 安装包的 SHA-256（十六进制）和字节数 |
| `min_version_code` | 最低可用版本，低于它的 App 必须更新；不大于 `version_code` |
| `notes` | 更新说明，纯文字，一行一条，键是语言标签。`zh-Hans` 和 `en` 必须有，别的语言可选；App 没有用户的语言时用 `en` |
| `ts` | 发布时间 |
| `next_keys` | 可选。更换过发布密钥时带上，见下 |
| `sig` | 用项目方现在的发布密钥签名 |

`version_code` 不大于已经安装的版本时，App 当作没有更新：旧的清单不能让人降级。

## 地址

- 清单：`https://<官网>/android/release.json`，官网的域名是 `contracts/constants.yaml` 的 `website_domain`。地址写在每个版本的 App 里，以后不变。
- 安装包：`https://<官网>/android/usir-<version_name>.apk`，名字里只用字母、数字、点和连字符。放在别的 https 地址也行，App 照 `url` 下载。
- 取清单和下载都是普通的 GET，不带账号、设备编号和正在用的版本：官网只看得到有一个 IP 地址在什么时候来取过。

## 发布密钥

公钥是 `contracts/constants.yaml` 的 `android_release_key`（不带填充的 base64url，密钥有了再加），App 和官网的构建都读它。

更换密钥以后，清单马上改用新密钥签，并且从此一直带着 `next_keys`：按先后放每一次更换，每一项写着新的公钥，由它的前一把密钥签名，`ctx` 是 `usir:release-key-rotation:v1`，最多 16 项。App 这样找到签清单的公钥：

1. 从现在信任的公钥开始，把 `next_keys` 从头到尾看一遍。一项的签名用现在信任的公钥核对得过，就换成这一项的公钥；核对不过就跳过，那是更早的更换。
2. 看完以后，用这时信任的公钥核对清单的 `sig`。通过了才记住换到的公钥，不通过就当没有这份清单。

这样很久没有检查更新的 App 也跟得上，不管中间换过几次。

App 记住的公钥只在内置的公钥没有变的时候有效：装了新的安装包、内置的公钥变了，就忘掉记住的，改用内置的。万一发布密钥泄露，有人把 App 换到了他的公钥上，用户从官网手动装一次新的安装包就恢复了。

测试向量由 WP9 补：一次和两次更换，跳过的项，换过以后仍用旧密钥签的清单被拒绝。

## 官网怎样发布

官网构建时读签好的清单和它指着的安装包（`web/site/tools/release.ts`）：按上面的步骤核对签名，再核对安装包的字节数和 SHA-256，看 `min_version_code` 没有超过 `version_code`，两种语言的更新说明都有。有一样不对就不构建，所以 App 会拒收的清单上不了官网。

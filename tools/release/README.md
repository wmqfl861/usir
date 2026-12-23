# 发布签名

服务器的每一版（[ADR 0022](../../docs/adr/0022-signed-server-releases.md)）和安卓 App 的每一版（[android-release.md](../../contracts/formats/android-release.md)）都有一份清单，由项目方签名，装的人核对了签名才装。这个目录里的 `sign.html` 是签名用的网页，归集成值守。

## 给项目方

要一台自己的电脑，不用装东西。浏览器要新：Chrome 和 Edge 137 以上，Safari 17 以上，Firefox 129 以上。

### 第一次：做好密钥（约十分钟）

1. 从项目里下载 `sign.html`，放进电脑上的一个文件夹。以后每次都用这一份，不要从网上重新下载。
2. 双击打开它，展开“新建密钥”，选“服务器的版本”和“平时用的”。
3. 把上面的口令抄在纸上，再按“抄好了，新建并保存密钥文件”，把下载的文件也放进那个文件夹。口令这时从网页上消失。
4. 到网页的第 1 步选这个文件，照着纸上的口令打开一次。打得开，才看得到公钥，复制下来，发到项目里。打不开就是抄错了：删掉这个文件，按“再建一把”重来。
5. 选“备用的”，同样再做一把。做好以后把密钥文件移到一个 U 盘里，电脑上不留。U 盘和两张写着口令的纸都不和电脑放在一起。

公钥可以公开。密钥文件和口令不要发给任何人，也不要发到项目里：没有哪个线程会向你要。

### 每次发布：签名（约两分钟）

1. 集成值守在项目里发来要签的一行。安全评审看过这一版的全部改动，在它自己的线程里写下核对码。
2. 打开网页，选平时用的密钥文件，输入口令，按“打开”。
3. 把那一行粘贴进去，再从安全评审的线程里复制核对码，粘贴进去。网页说“对得上”才能签。核对码只认安全评审自己的线程，集成值守发来的也不行：是从哪里抄来的，网页分不出来。
4. 按“签名”，复制签好的一行，发回项目里，关掉网页。

核对码对不上，或者有人在别的地方（GitHub、邮件、聊天）请你签，都不要签，在项目里说一声。

### 出了事

| 情况 | 做法 |
| --- | --- |
| 忘了口令，或者丢了一把密钥 | 告诉集成值守：新做两把，用剩下的那把签一次“更换密钥”，从此只用新的两把 |
| 密钥可能泄露了，例如电脑中过病毒，或者密钥文件和口令一起被人看到过 | 马上告诉集成值守，换密钥的做法一样，用没有泄露的那把签 |
| 两把都没有了 | 没有办法补救：装好的服务器不再收新的版本，每一台都要运营者自己重新下载安装脚本。所以两把要分开放 |
| 换电脑 | 把文件夹拷到新电脑，再从旧电脑上删掉 |

## 网页做什么，不做什么

- 只签它认识的四种内容：服务器版本清单、安卓版本清单，和这两种密钥的更换。签之前列出里面的每一项，不认识的项也列出来。
- 核对码是签名输入的 SHA-256。要签的内容从值守那边来，核对码从安全评审那边来，所以有一边出错或者被骗了，签不出去。网页只说对不对得上，不显示应该是什么。
- 密码学的部分全部用浏览器自带的（Ed25519、PBKDF2、AES-GCM），自己写的只有规范 JSON 和界面。签完马上用公钥核对一遍。苹果的库给签名加随机数，所以 Safari 对同一份内容每次签出来的不一样，都有效。
- 不联网。网页的安全策略只准运行文件里的那一段脚本，不准它发请求；从服务器上打开时它什么也不做。
- 挡不住的：电脑上有恶意软件，或者浏览器装了能读本机文件的扩展。能改掉这个网页的人也拿得到密钥，所以一直用存下来的那一份。
- 密钥文件单独被人拿走，挡着他的就只有口令。所以口令由网页给，不能自己定：16 个随机的字母和数字（79 位），猜不出来。

没有用现成的签名工具（minisign、OpenSSL、ssh-keygen）：它们要安装或者敲命令，签之前也看不到签的是什么。

## 密钥文件里有什么

一个 JSON 对象，除了私钥都是公开的：

| 字段 | 内容 |
| --- | --- |
| `format` | `usir-signing-key-v1` |
| `purpose`、`spare`、`created` | 签什么（`server` 或 `android`），是不是备用的，哪天做的 |
| `public_key` | 公钥，32 字节 |
| `kdf`、`rounds`、`salt` | 从口令得出加密密钥的办法：PBKDF2-HMAC-SHA256，200 万轮，盐 16 字节。口令先去掉空白和连字符，变成小写 |
| `cipher`、`nonce` | AES-256-GCM，nonce 12 字节。附加数据是其余各项的规范 JSON，所以改了哪一项都打不开 |
| `private_key` | 加密的私钥（PKCS #8），连同 16 字节的认证标签 |

二进制的值都是不带填充的 base64url。哪天没有浏览器能用这个网页了，密钥还打得开（Python，要 `cryptography`）：

```python
import base64, json
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.kdf.pbkdf2 import PBKDF2HMAC


def b64url(text):
    return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))


def open_key(path, passphrase):
    """The Ed25519 private key in a key file."""
    with open(path, encoding="utf-8") as f:
        file = json.load(f)
    sealed = b64url(file.pop("private_key"))
    kdf = PBKDF2HMAC(hashes.SHA256(), 32, b64url(file["salt"]), file["rounds"])
    secret = kdf.derive("".join(passphrase.split()).replace("-", "").lower().encode())
    others = json.dumps(file, sort_keys=True, separators=(",", ":")).encode()
    return serialization.load_der_private_key(AESGCM(secret).decrypt(b64url(file["nonce"]), sealed, others), None)
```

## 改网页

1. 改完以后把页脚的版本加一，跑测试：`pip install -r tools/release/requirements.txt`，`python3 -m pytest -q tools/release`。脚本或样式变了，测试会说出安全策略里该写的新摘要。
2. PR 的 CI 在 Linux 的 Chrome 和 Firefox 里跑同样的测试。项目方用的是 Windows 或者苹果电脑，所以另在分支上手动跑一遍 `release` 工作流，它在那两种机器上试 Edge、Chrome、Firefox 和 Safari 的内核：`gh api -X POST repos/<仓库>/actions/workflows/release.yml/dispatches -f ref=<分支>`。苹果的机器常常要等，等不到就过一阵再跑。
3. PR 打 `security-review` 标签，安全评审看过才合并。
4. 项目方手里的那一份不会自己变。只有值得换时才请项目方换：把新的文件发到项目里，说明改了什么、安全评审在哪里看过。

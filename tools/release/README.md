# 发布签名

服务器的每一版（[ADR 0022](../../docs/adr/0022-signed-server-releases.md)）和安卓 App 的每一版（[android-release.md](../../contracts/formats/android-release.md)）都有一份清单，由项目方签名，装的人核对了签名才装。这个目录归集成值守：

| 文件 | 用途 |
| --- | --- |
| `sign.html` | 签名用的网页，在项目方的电脑上打开 |
| `server_package.py` | 从一个提交打出服务器的代码包，谁来打都一模一样 |
| `server_package.txt` | 代码包里有哪些文件。安装脚本要用新的文件，就加在这里 |
| `server_release.py` | 发布代码包、签名之前的比对、收下签好的清单，和 CI 对它的检查 |
| `trial_release.py` | 给测试用：临时生成两把密钥，从 HEAD 做一份签好的发布，拿来试安装和升级。真的服务器都不认它 |
| `check_upgrade.sh` | 给 CI 用：在一台从试的发布装好的服务器上，核对 `usir-admin upgrade` 升级到同一对密钥签的下一版，不收改过的、别人签的和更旧的 |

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

## 服务器的一版怎样发布

从 `contracts/constants.yaml` 有了公钥（`server_release_keys`）起这样做，之前服务器装的是 `main`。

1. **加一版。** 哪个 PR 要加、改哪两处，见 [RELEASES.md](../../server/deploy/RELEASES.md) 的“什么时候加一版”。合并以后，工作流 `server-release` 把那个提交的代码包和 `install.sh` 放进 GitHub 的 Release `server-v<编号>`，建一条 issue“服务器第 N 版等签名”。这时服务器还装不到它。修漏洞的 PR 合并之前，先和项目方约好签名的时间，当天走完下面几步；过了一天还没有签，issue 里每天提醒一次。
2. **集成值守核对**：`git fetch origin main && python3 tools/release/server_release.py check <编号>`。它自己从那个提交再打一遍包，和 Release 里的逐字节比，然后给出核对码和要签的一行。正式的值还没有定的（`contracts/constants.yaml` 里标着 `placeholder: true`，例如官方服务器的名字），它也列出来：服务器用得到的，定下来以后再发这一版。没有问题，就把要签的一行发给项目方。
3. **安全评审核对**，在自己的线程里，不抄集成值守的结果：
   - 跑同一条命令。它还给出一条 `git diff`，列出从上一次签过的提交到这一次，代码包、这些脚本和公钥改了什么；代码包里新加了目录的，另给一条，要整个看。全部看完。签名只说明是项目方签的，混进来的恶意改动只有这一步拦得住。
   - 没有问题，就写下它给出的核对码（check code），告诉项目方可以签了。
4. **项目方签名**，照上面“每次发布：签名”。
5. **集成值守放进主干**：把签好的一行存成文件，`python3 tools/release/server_release.py accept <文件>` 核对以后写进 `server/deploy/signed-release.json`，开 PR。CI 再核对一遍，合并就是发布。关掉那条 issue。

`check`、`accept` 和 CI 不通过的，都不要绕过去：先弄清楚为什么。签之前又加了一版的，直接签新的那一版。

### 第一次

先给 `main` 开分支保护（[进度页](../../docs/status/wp0.md)的“正在等什么”）：工作流 `server-release` 放代码包要有写仓库的权限，没有保护，它被人改掉以后还能改 `main`。公钥合并以后，每加一版都要项目方签一次，服务器才装得到，所以等到临近正式发布、不再天天加版本的时候再做。

项目方照上面“第一次：做好密钥”做好两把，把两个公钥发到项目里。集成值守开一个 PR，WP1 审：公钥写进 `contracts/constants.yaml` 的 `server_release_keys`（跑一遍 `tools/gen.sh`，模块里的那份是生成的）和 `server/deploy/install.sh` 的 `RELEASE_KEYS=(<公钥> <公钥>)`，有测试核对几处一样。同一个 PR 里加一版：在公钥之前加的版本，包里的 `install.sh` 不认得公钥，工作流不会打包。

### 换密钥

丢了一把，或者可能泄露了一把时。两把一起换，用没有出事的那把旧的签：

1. 项目方在网页里新建两把，把两个公钥发到项目里。
2. 集成值守：`python3 tools/release/server_release.py new-keys <公钥> <公钥>`，把给出的一行发给项目方。安全评审跑同一条命令，写下核对码。
3. 项目方打开旧的那把，签这一行。集成值守把签好的一行存成文件。
4. 最新的一版重新签：两边都跑 `check <编号> --changed-keys <文件>`，项目方打开**新的**一把签它给出的一行，再照第 5 步放进主干。以后每一份清单都带着这次更换，脚本会自己带上。
5. 新的公钥照“第一次”写进那两处，和下一版一起。

CI 核对以前签过的每一版服务器都认得出新的清单，漏了哪一步都合并不了。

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

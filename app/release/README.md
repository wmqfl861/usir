# 发布 App

App 的一版怎样从 `main` 变成签过名的安装包。为什么这样做，写在 [ADR 0035](../../docs/adr/0035-releases-of-the-app.md)。现在只有安卓，iOS 等有了苹果的开发者账号再加。

| 文件 | 用途 |
| --- | --- |
| `release.json` | 版本清单里由人写的几项（[格式](../../contracts/formats/android-release.md)）：更新说明，Google Play 上也用它；`min_version_code`，版本号比它小的 App 请用户先更新，只在旧版真的不能再用时才加大；`next_keys`，换过签清单的密钥以后才有 |
| `app_release.py` | 能不能发，版本清单怎样写，签名之前的比对 |
| [`sign_release.sh`](../android/sign_release.sh) | 给安装包签名。流水线里有密钥的那个任务只跑它 |
| [`app-release.yml`](../../.github/workflows/app-release.yml) | 流水线，手动触发：编译，签名，放上 GitHub 的发布页 |
| [`measuring-app.yml`](../../.github/workflows/measuring-app.yml) | 给测试者的测量 App 的流水线，手动触发，见[下面](#给测试者的测量-app) |

## 第一次：项目方要做的

上线之前做一次，约半小时。要一台自己的电脑。密钥文件和口令不要发给任何人，也不要发到项目里。

1. **做两把密钥。** 要用 JDK 里的 `keytool`：从 [Temurin](https://adoptium.net/temurin/releases/) 下载安装，再在终端里各运行一次，每次照提示定一个口令。口令用密码管理器生成，两把用不同的。

   ```sh
   keytool -genkeypair -storetype PKCS12 -keystore usir-app.p12 -alias usir -keyalg RSA -keysize 4096 -sigalg SHA256withRSA -validity 36500 -dname CN=usir
   keytool -genkeypair -storetype PKCS12 -keystore usir-upload.p12 -alias usir -keyalg RSA -keysize 4096 -sigalg SHA256withRSA -validity 36500 -dname CN=usir
   ```

   `usir-app.p12` 签安装包，丢了补不回来：装好的 App 不能再更新，只能卸载重装。文件存两份，放在两个地方，口令存进密码管理器。`usir-upload.p12` 只用来上传到 Google Play，丢了可以请谷歌换。
2. **放进 GitHub。** 在仓库的 Settings → Environments 新建一个环境，名字是 `app-release`：
   - Required reviewers：填自己。不要勾 Prevent self-review。
   - 去掉 Allow administrators to bypass configured protection rules 前面的勾。
   - Deployment branches and tags：选 Selected branches and tags，加上 `main`。
   - Environment secrets 加四个：`ANDROID_APP_KEY`、`ANDROID_APP_KEY_PASSWORD`、`ANDROID_UPLOAD_KEY`、`ANDROID_UPLOAD_KEY_PASSWORD`。两个 `…_KEY` 填密钥文件的 base64，用下面的命令放进剪贴板：

     ```sh
     base64 -i usir-app.p12 | pbcopy                                                    # 苹果电脑
     [Convert]::ToBase64String([IO.File]::ReadAllBytes("$PWD\usir-app.p12")) | clip     # Windows 的 PowerShell
     ```
3. **做签版本清单的密钥。** 用[签名的网页](../../tools/release/README.md#第一次做好密钥约十分钟)，选“安卓 App 的版本”。App 只认一把，所以没有备用的：密钥文件存两份，放在两个地方。它不放进 GitHub。
4. **把公开的几样发到项目里：** 上一步的公钥，和 `keytool -list -v -keystore usir-app.p12 -alias usir` 打印的 `SHA1` 和 `SHA256` 两行。
5. **在 Google Play 里换成自己的密钥。** 第一次上传 `.aab` 以后、公开测试或者正式发布之前，在 Play Console 的 Play 应用签名页选择更改密钥，照那一页的步骤交上 `usir-app.p12` 里的这一把（[谷歌的说明](https://support.google.com/googleplay/android-developer/answer/9842756)）。过了这个时候就不能再改，用户在官网版和商店版之间也就换不过来。

集成值守收到以后，在 `contracts/constants.yaml` 里填 `android_release_key`（公钥）和 `android_cert_sha256`（`SHA256` 那一行）。`SHA1` 登记谷歌登录用的安卓客户端时要用。

## 每一版

1. **WP9 开 PR**：`app/pubspec.yaml` 的 `version` 加大，`+` 后面的数也要加大；`release.json` 写上这一版的说明，中英文都要，各不超过 500 个字。合并。
2. **集成值守触发流水线**，在 `main` 上，等这个提交的检查和手机编译（mobile-build）都通过了以后：

   ```sh
   gh api -X POST repos/wmqfl861/usir/actions/workflows/app-release.yml/dispatches -f ref=main -F 'inputs[trial]=false'
   ```
3. **安全评审看过上一版以来的改动**，从上一版看到这次运行的那个提交，看完在自己的线程里写下是哪个提交：

   ```sh
   git log -p app-v<上一版>..<提交> -- .github/workflows/app-release.yml app core contracts tools
   ```
4. **项目方批准签名。** GitHub 发邮件，也可以在这次运行的页面上按 Review deployments。批准之前核对：这次运行的页面上写的提交，就是安全评审写下的那一个。签好以后，安装包和还没有签名的 `release.json` 放在发布页 `app-v<版本>` 上，标着 Pre-release。
5. **集成值守和安全评审各自核对**：`git fetch --tags origin main && python3 app/release/app_release.py check <版本>`。集成值守把它给出的一行发给项目方，安全评审在自己的线程里写下核对码。
6. **项目方签清单**，照[每次发布：签名](../../tools/release/README.md#每次发布签名约两分钟)，打开签安卓版本的密钥。
7. **放上官网**：把签好的一行存成 `release.json`，和发布页上的 `usir-<版本>.apk` 一起放到官方服务器上，运行 `sudo /opt/usir/bin/publish-site --android-release release.json --android-package usir-<版本>.apk`。官网先核对清单的签名、安装包的大小和 SHA-256，不对就不放。装着官网版的手机一天之内看到更新。
8. **上传到 Google Play**：项目方在 Play Console 里上传发布页上的 `usir-<版本>.aab`，说明照 `release.json` 填。
9. 去掉发布页上的 Pre-release：`gh release edit app-v<版本> --prerelease=false --latest=false`。

`version` 或者 `check` 不通过的，都不要绕过去，先弄清楚为什么。

## 给测试者的测量 App

测量 App 在手机上是另一个 App，叫“U社测量”，和正式的互不影响。它有自己的流水线和自己的密钥：测试用的密钥泄露了，也签不出正式的 App。每一版都用同一把，测试者才能直接装新的；签名不一样时安卓不让装，要先卸载旧的，手机上没有交出来的结果也跟着没了。现在只有安卓，iPhone 的等有了苹果的开发者账号，经 TestFlight 发。

第一次由项目方做，约十分钟：

1. 照[上面第 1 步](#第一次项目方要做的)的命令再做一把，文件名用 `usir-test.p12`，口令另外定。
2. 在仓库的 Settings → Environments 新建一个环境，名字是 `app-testing`，前三项和 `app-release` 选得一样。Environment secrets 加两个：`ANDROID_TEST_KEY`，填密钥文件的 base64；`ANDROID_TEST_KEY_PASSWORD`。

每发一次：

1. 集成值守触发流水线，在 `main` 上：

   ```sh
   gh api -X POST repos/wmqfl861/usir/actions/workflows/measuring-app.yml/dispatches -f ref=main -F 'inputs[trial]=false'
   ```
2. 项目方在这次运行的页面上按 Review deployments 批准，几分钟后从页面最下面的 Artifacts 下载 `measuring-app`，是一个 zip，里面是安装包。把 zip 原样发给测试者，让他们在手机的文件管理里解开再装：安装包直接用微信发，会被微信改名成 `.apk.1`，点不开（[别人也碰到的](https://v2ex.com/t/635850)）。测试服务器的地址和邀请码另外告诉他们：安装包和仓库一样谁都下载得到，所以里面没有写。
3. 测试者第一次装的时候，手机会问要不要允许从这里安装，允许就行。各项测量怎样做，写在验证报告 [02](../../docs/verification/02-p2p-success-rate.md)、[03](../../docs/verification/03-mainland-connectivity.md#测试者怎么做)、[12](../../docs/verification/12-android-push-china.md#测试者怎么做)。交回来的文件第一行写着是哪个提交编的（`build`）。

带谷歌服务的手机从 2027 年 1 月起分批只让装登记过的 App（[谷歌的安排](https://developer.android.com/blog/posts/android-developer-verification-2027)），测量 App 也算。测试者有这样的手机时，项目方先在谷歌开一个“有限分发”的账号（[说明](https://developer.android.com/developer-verification/guides/limited-distribution)，免费，不要证件，最多 50 台手机），登记包名 `org.usir.app.measure` 和 `usir-test.p12` 的证书，再请测试者在手机上同意一次。没有登记的，测试者要自己在设置里走一遍特别的流程才装得上。国内买的、没有谷歌服务的手机不受影响。

## 试一遍

在任何分支上都行，密钥当场做，什么都不发布：

```sh
gh api -X POST repos/wmqfl861/usir/actions/workflows/app-release.yml/dispatches -f ref=<分支> -F 'inputs[trial]=true'
gh api -X POST repos/wmqfl861/usir/actions/workflows/measuring-app.yml/dispatches -f ref=<分支> -F 'inputs[trial]=true'
```

## 出了事

| 情况 | 做法 |
| --- | --- |
| 安装包的签名密钥丢了 | 从另一份取回来。两份都没有了，官网版就不能再更新；商店版还能，因为 Google Play 也有一份 |
| 安装包的签名密钥可能泄露了 | 马上告诉集成值守。拿到它的人能做出冒充 U社 的安装包，但是官网版只更新到清单里的那一个，商店版只从 Play 更新，所以要紧的是提醒用户不要从别处安装 |
| 上传的密钥丢了或者泄露了 | 重做一把，在 Play Console 里请谷歌换掉，再换掉 GitHub 里的两项 |
| 签版本清单的密钥可能泄露了 | 换一把，见下 |
| 签版本清单的密钥丢了 | 从另一份取回来。两份都没有了，装着官网版的手机不再认新的清单，用户要从官网手动装一次 |
| GitHub 的账号可能被别人用过 | 先在 GitHub 上删掉环境里的四项，再查 `app-release` 的运行记录里有没有自己没有批准过的。没有签名的清单，官网版不会更新 |

换签版本清单的密钥：

1. 项目方在签名的网页里新做一把，把公钥发到项目里。
2. 集成值守和安全评审在同一天各跑一遍 `python3 app/release/app_release.py new-key <公钥>`，一个发出要签的一行，一个写下核对码。
3. 项目方打开旧的那把，签这一行。
4. 签好的一行加到 `release.json` 的 `next_keys`（一个列表）末尾，`contracts/constants.yaml` 的 `android_release_key` 换成新的公钥，尽快发一版，从此用新的那把签。`next_keys` 里的每一项都一直留着：很久没有更新的手机要靠它们找到新的公钥，少了一项，流水线会停下。

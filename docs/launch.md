# 正式上线的步骤

官方服务器、官网、社群目录、推送网关和 App，从准备到开放注册的先后。从上往下做，每一步写着谁做、做什么、怎样算做完。命令和选项是什么意思，在各自的说明里，这里只给链接。项目方以外的都是开发这个项目的工作包，分工见 [CONTRIBUTING.md](../CONTRIBUTING.md)。自建服务器的人不用看这一份，看[部署说明](../server/deploy/README.md)。

安装、备份、升级、放上 App 和搬到另一台机器这几步，2026-12-24 用编造的域名和密钥，在全新的虚拟机器上走过一遍，都通。要用真的域名、手机和开发者账号的，还没有试过。

## 先定下来的事

下面这些写进账号、App 和发出去的链接里，有的以后改不了，所以最先定。由项目方定。

| 定什么 | 写在哪里 | 以后能不能改 |
| --- | --- | --- |
| 运营主体是谁，服务器放在哪个国家或地区（R19-03） | 开发者账号、短信、登录和推送都以它的名义申请（R15-12）。服务器在中国大陆以外（R16-01） | 能，但是各处都要转让或者重新申请 |
| 服务器名 | 每个账号的 ID、每个社群的链接：常量 `official_server_name`，安装时的 `--domain` | 不能 |
| 推送网关的域名，不能和服务器名相同 | 每个 App：常量 `push_gateway_url`，安装时的 `--push-domain` | 不能，改了以后旧的 App 收不到推送 |
| 官网的域名 | 每个发出去的链接和二维码，App 也从这里查新版本：常量 `website_domain`，安装时的 `--site-domain` | 名字不能，机器可以换 |
| 社群目录的域名 | 每台自建服务器的设置，安装时的 `--directory-domain` | 能，但是每台自建服务器都要跟着改 |
| App 的标识 | 两个应用商店、推送、官网的关联文件：常量 `app_id`，现在是 `org.usir.app` | 上架以后不能 |
| 自定义事件的前缀 | 社群的每一条设置：常量 `namespace`，现在是 `org.usir`，已经写在三百多个文件里 | 有了真实的用户以后不能 |

- **建议的名字。** 服务器名用主域名，下面写成 `example.org`：它出现在每个账号的 ID 里，越短越好。其余各用一个子域名：`www.example.org`、`directory.example.org`、`push.example.org`。官网单独用一个名字，以后能搬到另一台机器，也不和网页后台同源（[ADR 0025](adr/0025-official-website.md)）。在浏览器里打开 `example.org`，会转到官网。
- **最后两行建议不改。** 它们只是写法像域名，不要求真的有这个域名。
- **域名不能丢。** 谁拿到它，谁就能冒充这台服务器和官网，账号也搬不走。开自动续期和转移锁。
- **以谁的名义，会公开。** App Store 上显示卖方的名字：以个人申请的是真实姓名，以组织申请的是组织的全名（[苹果的说明](https://developer.apple.com/help/account/membership/program-enrollment/)）。Google Play 上，个人账号显示姓名和国家，组织账号显示全名、邓白氏编码、地址、邮箱和电话（[谷歌的说明](https://support.google.com/googleplay/android-developer/answer/13628312)）。

上线之前还要有：法律意见（R17-10、R19-04）；各项上限和暂定值，看过后台的“可调数值”“保留期”和“存储额度”三页以后确认（R19-06）；查过 U社 这个名字和 App 的图标有没有和别人的商标相近。

## 要早点开始的准备

这些要等别人审核，短的几天，长的一个月。互相不挡着，可以同时开始。都由项目方办。

1. **邓白氏编码（D-U-N-S）。** 以组织的名义开下面几个开发者账号都要它，免费。苹果写的是[最多 5 个工作日](https://developer.apple.com/help/account/membership/D-U-N-S/)，谷歌写的是[最多 30 天](https://support.google.com/googleplay/android-developer/answer/13628312)。
2. **苹果开发者账号**，每年 99 美元。以组织申请的，要有一个打得开的网站，域名属于这个组织，内容不能太少（同上“苹果的说明”）。开好以后在里面建：
   - App ID `org.usir.app`，打开推送、用 Apple 登录、关联的域名和 App 组；通知扩展 `org.usir.app.NotificationService`；App 组 `group.org.usir.app`；
   - 推送的密钥（`.p8` 文件，只能下载一次），记下 Key ID 和 Team ID；
   - 网页登录用的 Services ID，登记官网的域名和三个返回地址：`https://www.example.org/oidc`、`https://www.example.org/delete-account`、`https://www.example.org/en/delete-account`；
   - 向苹果申请通知过滤的权限，WP9 要用（[wp9.md](status/wp9.md) 的“正在等什么”）。
3. **Google Play 开发者账号**，一次 25 美元。2023 年 11 月 13 日以后建的个人账号，要先请至少 12 个人连续测试 14 天，才能申请正式发布（[谷歌的说明](https://support.google.com/googleplay/android-developer/answer/14151465)）。
4. **安卓的开发者验证。** 2027 年 1 月起在全球分批执行：带谷歌服务的安卓手机上，不管从商店还是从官网装 App，包名和签名密钥都要由验证过身份的开发者登记（[谷歌的说明](https://developer.android.com/developer-verification/guides)）；没有登记的默认装不上，用户要先在设置里走一遍特别的流程（[给用户的说明](https://support.google.com/android/answer/17065026)）。在 Play Console 里登记。官网的安装包和商店里的用同一把签名密钥最省事：第一次发布之前把自己的密钥交给 Play（[应用签名的说明](https://support.google.com/googleplay/android-developer/answer/9842756)）。
5. **用谷歌账号登录。** 在 Google Cloud 里建两个 OAuth 客户端。网页的，登记上面那三个返回地址，官网和两个平台的 App 都用它。安卓的，填 `org.usir.app` 和商店版签名证书的 SHA-1：没有它，安卓的商店版打不开谷歌的登录窗口，改走网页；它的 ID 不用写进哪里，换了签名密钥要跟着改（[0034](adr/0034-logging-in-with-the-phones-dialogs.md)）。同意页要显示 App 的名字，还要做一次品牌验证，等官网和隐私说明上线以后才能申请，见第 7 步。
6. **短信服务商。** 能向中国大陆发验证码的，要报备签名和模板，要营业执照（[报告 13](verification/13-sms-mainland.md) 的“服务商的报备要求”）。另备三家运营商的测试卡，量到达率。
7. **发信的服务**，给邮箱注册的人发验证码；缺安全更新、有新的举报时，也由它给你们写信。在域名的 DNS 里加上它要的 SPF 和 DKIM，不然验证码会进垃圾箱。
8. **三篇正文，和收信的邮箱。** 使用规则、隐私说明、封号的理由和申诉，中英文都有写好的草稿（`web/site/content/` 里 `zh/` 和 `en/` 的 `rules.md`、`privacy.md` 和 `appeals.md`），照 App 和服务器现在的样子写，隐私说明必须写到的[要点](privacy/points.md)都在里面。没有定的地方写着“待定”，还有这样的地方，那一页就只能是草稿。没有隐私说明，两个商店都不收，谷歌的品牌验证也过不了。请项目方看过，再定下面几样：
   - 运营主体的全名和地址，官方服务器在哪个国家或地区；
   - 邮箱：隐私的联系人、使用规则的联系人、申诉，可以是同一个。来信处理完以后多久删掉；
   - 最低年龄。建议 16 岁：处理资料靠用户同意的，欧盟各国要家长同意的年龄最高就是 16（[条例第 8 条](https://www.legislation.gov.uk/eur/2016/679/article/8/adopted)）。两个商店的年龄分级要填得一致；
   - 露骨的色情内容让不让发。草稿写的是都不允许：谷歌只让默认挡住它、并且先核对年龄的 App 有这类内容（[谷歌的规定](https://support.google.com/googleplay/android-developer/answer/9876937)），U社 这两样都没有；
   - 官方服务器的备份最多留多久，建议 30 天；用不用第三方的人机验证，建议不用；
   - 发邮件和发短信的服务叫什么。和它们签的协议里要写明，保护得不比隐私说明写的差（[苹果的规定](https://developer.apple.com/app-store/review/guidelines/#5.1.1)的 5.1.1(i)）；
   - 改使用规则和隐私说明，停止官方服务器，各提前多少天说明。建议 30 天和 90 天；
   - 官方服务器上的社群被关闭以后先冻结几天。默认 7 天，比申诉的 14 天短。草稿写的是在解散以前答复；来不及的，把 `governance.closure_days` 调到 14 以上；
   - 要律师写的：处理资料的法律依据；用户来要资料的，多少天内答复，怎样核实是本人；可以向哪个机构投诉；政府机关来要资料怎样办；欧盟的用户被封号时，写给他的理由要有哪几样（《数字服务法》第 17 条，后台暂停账号时能选是哪一条规则，再写一段话给他）；著作权的投诉要写明什么；责任的限制；适用哪里的法律，争议怎样解决。
9. **儿童安全标准。** 归在“社交”的 App 和匿名聊天的 App，谷歌要求在网上公布怎样防止对儿童的性剥削，还要指定一个联系人（[谷歌的规定](https://support.google.com/googleplay/android-developer/answer/14747720)）。官网上有写好的草稿（`web/site/content/` 的 `zh/child-safety.md` 和 `en/child-safety.md`），怎样举报、收到以后能做什么都照 App 和后台现在的样子写了，请项目方看过，再定下面几样，最好和法律意见一起问：
   - 不允许的几条要不要改；
   - 多快处理；
   - 核实以后向哪个机构报告。谷歌要求有这样的流程，报给美国的 NCMEC 或者当地的机构（[同一条规定的全文](https://support.google.com/googleplay/android-developer/answer/9878809)），看运营主体在哪里；
   - 联系人是谁，用哪个邮箱。谷歌有事也找他，他要说得清怎样处理这类内容。
10. **在法国上架要的加密申报。** U社 用的加密算法不是手机系统自带的，苹果要看法国的申报文件（[苹果的说明](https://developer.apple.com/help/app-store-connect/reference/app-information/export-compliance-documentation-for-encryption/)）。先不在法国上架，就不用办。

## 步骤

### 第 1 步：名字写进仓库

项目方定名字，集成值守改。

- 在 `contracts/constants.yaml` 里填上 `official_server_name`、`website_domain` 和 `push_gateway_url`，确认 `app_id` 和 `namespace`，去掉这五项的 `placeholder`，运行 `tools/gen.sh`。
- 有几处测试和样例写着占位的域名，同一个 PR 里改：App 的几条测试，每晚在安卓模拟器上跑的 `tests/e2e/wp9/android_system.sh`，还有 `contracts/events/push/pusher-data.schema.json` 的样例。改完常量，CI 会指出来。官网和服务器的测试不用改。
- 定下来的 `app_id` 不是 `org.usir.app` 时，`tests/e2e/wp9/` 里还有四个脚本写着它：`emulator.sh`、`android_backup.sh`、`ios_system.sh`、`ios_notice.sh`。PR 的检查不跑它们，合并前手动跑一次 mobile-build。

做完的样子：`python3 tools/gen_constants.py --release` 列出来的只剩第 6 步才有的几项。

### 第 2 步：第一个签名的版本

项目方、集成值守和安全评审。从这一步起，每加一版服务器，都要项目方签一次才装得到，所以等到临近上线才做。

1. 项目方给 `main` 开分支保护（[wp0.md](status/wp0.md) 的“正在等什么”），做两把签名的密钥（[发布签名](../tools/release/README.md)的“第一次：做好密钥”）。
2. 集成值守确认该进这一版的都合并了，各个镜像都是最新的，再照同一份说明的“第一次”和“服务器的一版怎样发布”走完。核对时 `server_release.py check` 会列出还没有定的常量，应当只有第 6 步要填的几项，例如 `push_vapid_public_key`，第 4 步装好网关才有。

做完的样子：签好的清单合并进了 `server/deploy/signed-release.json`。

### 第 3 步：机器和域名

项目方。

- 机器：Debian 12、13 或者 Ubuntu 22.04、24.04，x86_64，固定的公网 IPv4 地址，至少 2 核、4 GB 内存（社群目录在上面编译）。磁盘照[最低配置](../server/deploy/README.md#最低配置)的表估，选以后加得大的。
- 服务商的防火墙放行：TCP 80、443、3478，UDP 3478 和 49152 到 49999。
- 四个名字的 A 记录都指向它。机器真的能用 IPv6 时才加 AAAA 记录；能用就加上，因为许多手机共用一个 IPv4 地址，会一起撞上按地址算的限额，IPv6 不会。

做完的样子：在别处查四个名字，都是这台机器的地址。

### 第 4 步：安装

项目方照着运行，WP1 帮忙看。已经有了的都在一条命令里给；还没有的以后用 `sudo usir-admin upgrade` 加，选项一样（[部署说明](../server/deploy/README.md#官方服务器)的“官方服务器”）。口令和密钥先存成文件，不写在命令行上。

```sh
curl -fsSLO https://github.com/wmqfl861/usir/releases/download/server-v<编号>/install.sh
echo "<install_sha256>  install.sh" | sha256sum -c
sudo bash install.sh --domain example.org --site-domain www.example.org \
  --directory-domain directory.example.org --push-domain push.example.org \
  --smtp-host smtp.example.net --smtp-user codes@example.org --smtp-password-file smtp-password \
  --mail-from "U社 <codes@example.org>" --operator-email operator@example.org \
  --sms-url https://sms.example.net/send --sms-token-file sms-token --sms-signature "报备过的签名" \
  --google-client-ids "<网页的 ID>" --site-google-client-id "<网页的 ID>" \
  --apple-client-ids "org.usir.app,<Services ID>" --site-apple-client-id "<Services ID>" \
  --push-apns-key-file AuthKey.p8 --push-apns-key-id "<Key ID>" --push-apns-team-id "<Team ID>"
```

`<编号>` 和 `<install_sha256>` 在第 2 步签好的清单里，第二行说 `OK` 才接着运行第三行。2 核 4 GB 的机器上约 5 分钟，大半在编译社群目录。

做完的样子：自检说“全部通过”，打印了后台的登录链接。这时还有一句“App 里写的 VAPID 公钥不是这一个”，第 6 步做完就没有了。

### 第 5 步：装好以后马上做的事

项目方。

1. 用打印的链接登录后台，15 分钟内有效，只能用一次。一起管理的每个人各签发一个：`usir-admin link --name wang`。名字只能用小写字母、数字和 `_`、`.`、`-`，会写进治理日志，每次登录和退出也记在里面。管理的人都有固定的公网地址的，运行 `sudo usir-admin upgrade --admin-from <地址>`，后台只让这些地址打开（[部署说明](../server/deploy/README.md#网页后台)的“网页后台”）。
2. 把 `/opt/usir/secrets/backup_key` 存进密码管理器，然后每天自动备份一次，并复制到另一台机器上（[备份](../server/deploy/README.md#备份)）。
3. 趁还没有用户，搬一次家：做一次备份，停下这一台，四个域名改指到另一台新机器，在那里从备份恢复（[从备份恢复](../server/deploy/README.md#从备份恢复)）。原来那台不要再启动。没有恢复过的备份，不算有备份。
4. 在后台的目录部分看一遍分类，填上要先审核的关键词。
5. 确认各项上限（R19-06）。

做完的样子：现在用的是搬过去的那一台，`sudo /opt/usir/bin/selfcheck` 全部通过。

### 第 6 步：App 的密钥写进仓库，服务器再升一版

WP9、WP1、WP10 和集成值守改，项目方签名、升级。**在任何人装上 App 之前做完：** 手机在安装 App 的时候去官网核对关联文件，那时还没有的，链接和网页登录都打不开 App；安卓 14 和更旧的要等下一次更新 App 才再核对（[谷歌的说明](https://developer.android.com/training/app-links/verify-applinks)）。

- 先做安卓的三把密钥，照[发布 App](../app/release/README.md#第一次项目方要做的)：签安装包的和上传到 Google Play 用的，放进 GitHub 的受保护环境，只有发布的流水线用得到；签版本清单的留在项目方自己的电脑上。都另存一份（见最后的表）。
- 常量：`push_vapid_public_key`（安装脚本打印的），`android_release_key`（给安卓的版本清单签名的公钥），`android_cert_sha256`（安装包的证书指纹，商店和官网的签名不同就两个都写），`apple_team_id`，还有 App 登录时报给两家的 `google_web_client_id`（网页的 OAuth 客户端的 ID，谷歌的登录窗口和网页都用它）和 `apple_services_id`（Services ID，苹果的网页用它）。
- 安装脚本的 `--directory-url` 以官方目录为默认值（WP1），官网的自建说明里“还没有的功能”改掉推送网关和社群目录两条（WP10）。
- `python3 tools/gen_constants.py --release` 通过，再加一版服务器，照第 2 步签名，在官方服务器上运行 `sudo usir-admin upgrade`。

做完的样子：`https://www.example.org/.well-known/assetlinks.json` 和 `https://www.example.org/.well-known/apple-app-site-association` 打得开，升级结束时不再有“App 里写的……”的提示。

### 第 7 步：官网的文字

项目方定下“要早点开始的准备”第 8、9 两条里的几样，WP10 写进去，放上官网。

- 四页里的“待定”都填上，去掉 `draft`，合并进仓库。还有一处待定的，去掉了 `draft` 就构建不了。不用等服务器的下一版：把仓库取到官方服务器上（`git clone https://github.com/wmqfl861/usir`），运行 `sudo /opt/usir/bin/publish-site --text usir/web/site/content`（[官网](../server/deploy/README.md#官网)）。
- 然后在 Google Cloud 里申请品牌验证，要先在 Search Console 里证明域名是自己的（[谷歌的说明](https://developers.google.com/identity/protocols/oauth2/production-readiness/brand-verification)）。没有通过之前，用谷歌账号登录的人看到的是网址，不是 App 的名字。

做完的样子：官网的使用规则、隐私说明、申诉和儿童安全标准四页上都没有“草稿”。

### 第 8 步：在真的手机上走一遍

WP9 和项目方，苹果和安卓的手机各至少一台，再加一台没有谷歌服务的安卓手机。App 用第 6 步以后的第一版，照[发布 App](../app/release/README.md#每一版)出，做到放上官网之前为止。

- 五种方式各注册一个账号，退出再登录。Google 和 Apple 各登录两次，一次在手机自己的窗口里，一次走网页：安卓的商店版用 Google 是窗口，官网版是网页；iPhone 上用 Apple 是窗口，安卓上是网页。登录得上，就说明两家给的令牌里 `nonce` 和受众都对，服务器两样都核对；
- 提醒收得到，锁屏时也收得到；
- 从别的 App 里点开用户和社群的链接，扫二维码，都打开 U社；
- 建社群、上架、在另一台手机上搜索到、加入、发消息；
- 把账号和消息搬到另一台手机；
- 在私聊里举报一条消息，到后台里处理。一小时以内，`--operator-email` 的邮箱收到一封信，写着有几条举报在等；没有收到的先看垃圾邮件（每天最多一封，当天收到过的要等到第二天）；
- 在官网上注销一个账号；
- 安卓：从官网装旧的一版，在 App 里更新到新的一版；从商店版换到官网版，再换回来，聊天记录都在。为了试这一项，先后把两版临时放上官网（[发布 App](../app/release/README.md#每一版)的第 7 步），试完用 `sudo /opt/usir/bin/publish-site --android-release "" --android-package ""` 去掉，第 10 步再正式放。这时注册还要邀请码，别人下载了也注册不了。

### 第 9 步：提交两个商店

WP9 准备材料，项目方提交。两个商店的规定、最可能被退回的几处和还缺的材料，写在[报告 15](verification/15-app-store-review.md)。开发计划的第三阶段先用早期版本各提交一次，审核的意见在那时就改好，这里是正式的一次。要填的网址：隐私说明 `https://www.example.org/en/privacy`（能按语言各填一个的，中文填 `/privacy`），注销账号 `https://www.example.org/delete-account`，儿童安全标准 `https://www.example.org/en/child-safety`（谷歌，联系人也在那里填）。

### 第 10 步：开放注册

项目方。一条一条来，出了问题好退回去。

1. 刚开放时许多人从同一个地址来，先照第一天估计来多少人调高这几项，过几天再调回来：

   | 可调数值 | 默认 | 管什么 |
   | --- | --- | --- |
   | `auth.registrations_per_hour` | 5 | 一个地址每小时能注册几个账号 |
   | `auth.code_sends_per_address_per_hour` | 10 | 一个地址每小时能要几次验证码 |
   | `auth.sms_country_per_hour` | 60 | 每个国家或地区每小时发几条短信 |
   | `auth.sms_daily_budget` | 200 | 全部短信每天最多几条，管着短信的花费 |

   这两项和机器的大小有关，看着调低：`media.account_bytes`，一个账号能放多少文件，默认 5 GiB；`relay.daily_mib`，一个账号每天能经中继传多少，默认 2048 MiB。
2. 关掉邀请码：`usir-admin config set auth.invite_code_required=false`。
3. 商店审核通过一个，官网上放一个，用 `sudo /opt/usir/bin/publish-site`：`--app-store-id <编号>`，`--google-play yes`。安卓的安装包连同签过名的清单用 `--android-release release.json --android-package <安装包>`。
4. 从外面看一遍：用一台没有登录过的手机，从官网下载，注册，加入一个社群。
5. 在官网发公告。

## 上线以后

- **安全更新当天装。** 有安全更新时，服务器给 `--operator-email` 的邮箱发信，网页后台也有提示。收到就运行 `sudo usir-admin upgrade`。这一版要先由项目方签名，集成值守会事先约好时间。
- **服务器停了，它自己不会说。** 另找一个从外面定时访问的监测服务，看两个地址：`https://example.org/_matrix/client/versions` 和 `https://www.example.org/`，打不开就通知你。
- **每天看一眼后台的“概况”页：** 有没有待处理的举报（这台服务器的和目录里的分开写），目录里有没有等审核的社群，登录着后台的是不是都是你们（有不是的，运行 `usir-admin logout-operators`，再到“治理日志”和“目录的操作记录”两页看那个名字做过什么）；“治理日志”里选“后台的登录”，看有没有你们都不在的时候登录进来的。来了新的要处理的，服务器也给 `--operator-email` 的邮箱写信，但是每天最多一封，只写有几条，还可能进了垃圾邮件，不能只靠它。申诉的邮箱也要看，14 天内答复（R10-09）；为社群被关闭来申诉的，在解散以前答复，默认只有 7 天。封号分两步：先暂停，过了申诉期（`governance.appeal_period_days`，默认 30 天）才能停用，停用以后收不回来，所以先看完申诉。暂停的时候一律选好理由，再写明因为什么内容、写信到哪里申诉：App 给账号的主人看的就是这些，官网的“封号的理由和申诉”一页也答应了会写。
- **备份隔一阵查一次：** `bin/backup --verify` 不用另一台机器。
- **这几个账号都开两步验证：** GitHub、服务器商、域名注册商、苹果和谷歌的开发者账号。拿到其中一个，就能冒充官方服务器或者 App。

下面这些密钥丢了补不回来，要另外存好：

| 密钥 | 谁保管 | 丢了会怎样 |
| --- | --- | --- |
| 签服务器版本的两把 | 项目方，两把分开放（[发布签名](../tools/release/README.md)） | 两把都丢了，装好的服务器就不再收新的版本 |
| 备份的密钥 | 项目方，存进密码管理器，不和备份放在一起 | 所有的备份都打不开 |
| 安卓安装包的签名密钥 | 项目方，另放一份在 GitHub 的受保护环境里 | 装好的 App 不能再更新，只能卸载重装 |
| 签安卓版本清单的发布密钥 | 项目方，存两份，不放进 GitHub（[发布签名](../tools/release/README.md)） | 从官网装的 App 不再认新的版本，用户要从官网手动装一次 |

推送网关的密钥和服务器自己的密钥都在备份里，不用另外存。

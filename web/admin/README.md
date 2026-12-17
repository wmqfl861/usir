<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# 治理后台的网页

每台 U社 服务器的运营者用它处理举报、封停账号、关闭社群、隔离文件、屏蔽服务器和发布公告，归 WP10。做法和理由见 [docs/adr/0007](../../docs/adr/0007-admin-console.md)。

网页是静态的单页应用，由服务器上的模块在 `<public_baseurl>admin/` 提供（`usir_synapse/governance/console.py`），和后台接口 `/_usir/admin/v1` 同源。接口见 [admin-auth.yaml](../../contracts/http/admin-auth.yaml)（会话、邀请码、可调数值，WP1）和 [admin-governance.yaml](../../contracts/http/admin-governance.yaml)（治理，WP10）。

现在有登录、退出、会话到期、各页的框架，概况、举报、账号、社群、文件、屏蔽的服务器、公告、邀请码、保留期、存储额度和可调数值十一页，以及目录的六页（只在官方服务器的后台出现）。

## 登录

后台没有密码。部署方在服务器上运行 `usir-admin link --name <名字>`，打开它打印的 `<public_baseurl>admin/#link=<令牌>`：

1. 网页先用 `history.replaceState` 把 `#link=` 从地址栏和历史记录里去掉，不论令牌格式对不对；格式不对的不发请求，直接提示链接无效。
2. 令牌交给 `POST /_usir/admin/v1/session`，服务器设置会话的 Cookie（HttpOnly，网页读不到），再用 `GET /session` 显示操作人和到期时间。
3. 会话 8 小时，不延长。到期时网页自己回到登录提示，接口答 401 时也一样。“退出登录”调 `DELETE /session`。

链接 15 分钟内有效，只能用一次。网页不往 `localStorage` 或别处保存任何东西，不打印接口的应答。

## 举报

举报页列出本服务器用户的举报和别的服务器转来的举报，可以按状态（待处理、已处理）和来源筛选，每页 50 条。接口见 [admin-governance.yaml](../../contracts/http/admin-governance.yaml) 的 reports 一组。

- 详情里有核对结果、转交给了谁，以及举报人的说明。举报人只有本服务器用户的举报才有；转来的举报只有对方服务器上的编号，没有举报人。
- 证据的内容要点“查看证据内容”并确认以后才取。模块把这次查看记进治理日志，记下时间和操作人。内容只放在页面里，收起详情就丢掉。
- 说明和消息都按文本显示：正文是引用，完整内容是 JSON 文本，不渲染 HTML，也不加载图片和文件。
- 处理结果有三种：没有发现问题、已经处理（在备注里写明做了什么）、举报不实或滥用举报，可以加备注。处理结果只记在这台服务器上，不通知举报人，也不告诉别的服务器；处理完的可以重新打开。

做法和理由见 0007 的第 7 条。

## 账号、社群、文件和屏蔽的服务器

这四页对应 [admin-governance.yaml](../../contracts/http/admin-governance.yaml) 的 accounts、communities、blocked_communities、media 和 blocked_servers 几组。只能处理本服务器的账号和社群，别的服务器上的在这里屏蔽，并举报给那台服务器。每个操作都可以写备注，最多 1000 字，只有运营者看得到；备注留空时不发送。

- **账号**：按账号 ID 查一个账号，或者列出暂停中的、已停用的账号。正常的可以暂停；暂停中的可以恢复、改备注，申诉期过后才能停用。页面显示申诉期到什么时候，期内的停用按钮不能点。
- **社群**：填空间 ID，关闭建在本服务器上的社群，或者屏蔽建在别的服务器上的社群；模块答哪一种不行，页面就说该用另一种。下面是屏蔽的社群的名单，可以改备注、解除屏蔽。官方服务器的后台在这里还可以把被屏蔽的社群也在目录里下架，这是另一次对目录的调用（`PATCH /admin/v1/listings/…`）。
- **文件**：按 `mxc://` 地址隔离、解除隔离或者删除一个文件；本服务器的和别的服务器的文件在这里的副本都能隔离，只有本服务器的能删除。也可以按空间 ID 列出本服务器的用户为这个社群上传的文件（这个接口由 WP2 的媒体部分提供），每个文件有同样的操作。
- **屏蔽的服务器**：屏蔽一台服务器（不带端口），或者 `*.` 加一个域名（它下面的所有服务器，不含它自己）；网页先转成小写、去掉首尾的空格，格式不对的不发请求。名单按条目排序，可以改备注、解除屏蔽。拦不住的情形见 [0004](../../docs/adr/0004-server-blocking.md)。

不能撤销的操作要多确认一步：停用账号和关闭社群要把账号 ID 或空间 ID 再输入一遍，按钮才能点；删除文件先显示后果，再点“确认删除”。解除屏蔽也先说明已经退出的人不会自动回来。做法见 0007 的第 8 条。

## 概况、邀请码、保留期、存储额度和可调数值

这几页用 [admin-auth.yaml](../../contracts/http/admin-auth.yaml) 的 `/config` 和 `/invite_codes`（WP1），自建服务器的部署方在这里设置保留期、存储额度和邀请码。做法见 0007 的第 9 条。

- **概况**：登录后的第一页。写出待处理的举报、暂停中的账号、屏蔽的服务器和屏蔽的社群各有几条（第一页的条数，有下一页时写“以上”），开着哪几种注册方式、注册要不要邀请码，每一项都能点进对应的页。读不到的那一项写“读不到”。
- **可调数值**：模块定义的全部可调数值，按子包分组、按键排序，每项写出现在的值、默认值和能设的范围。
- **保留期**和**存储额度**：只列各自的几项（私聊、别的房间、社群频道的默认和群主能设的范围、没登记用途的文件、处理完的举报；每个账号、每个社群、每个成员的文件总量，单个文件的上限，中继的单个文件上限），说明是中文的。
- **邀请码**：最上面是“注册要不要邀请码”；可以签发邀请码，限次数和有效期，或者都不限；下面是全部邀请码，撤销的、过期的和用完的也在，可以撤销。

几页的数值都可以改：改动先留在页面上，填得不对的那一项马上提示，改好以后才能保存；“保存”一次把改了的几项交给模块，模块全收或全拒，立即生效，不用重启。以字节计的数值按 B 到 TB 输入，每项都能“改回默认”或者“不改了”，“撤销改动”丢掉全部改动。

## 公告

用 [admin-governance.yaml](../../contracts/http/admin-governance.yaml) 的 `/announcements`。发布的公告立即出现在 WP1 的 `server_info` 里，这台服务器的每个 App 都会显示；服务器没法给用户发邮件或短信，停止服务、停机维护这样的事都在这里提前公告。公告是公开的，不登录也读得到。做法见 0007 的第 10 条。

- 发布：标题可以不写（最多 200 字），内容必填（最多 10000 字），语言可选“不限语言”、中文或 English。字数按字符算，emoji 也算一个。
- 修改：换掉标题、内容和语言（清空的标题就没有了），App 会把它当新公告再显示一次，它也排到最前面。
- 撤下：先说明再点一次，App 就不再显示它。
- 最多 10 条，加起来最多 64 KB（按 App 下载的大小算），列表上方写着现在的条数和大小；超过时页面会提示先撤下或缩短别的公告。

## 目录的几页

项目方在官方服务器的后台管理社群目录，接口是 [directory.yaml](../../contracts/http/directory.yaml) 的管理部分，做法见 0007 的第 6 条：

1. 登录以后，网页向本服务器要一份目录的身份断言（`POST /_usir/admin/v1/directory_assertion`）。答 404 说明这台服务器的后台不管目录，导航里就没有“目录”；只有配了断言密钥的服务器答得出。
2. 答复里的 `directory_url` 是浏览器访问目录的地址。网页直接调目录的 `/admin/v1/…`，断言放在 `Authorization: Bearer` 里，不带 Cookie 和 Referer，不缓存，不跟随跳转。模块把这个地址的来源放进后台的内容安全策略（`connect-src`）；目录配置 `[admin]` 一节的 `origins` 里要有后台的地址，否则浏览器拦下请求，页面说连不上目录。
3. 断言只放在内存里，有效 5 分钟，到期前一分钟换一份，目录答 401 时也换一份再试一次；退出登录时扔掉。

六页是：目录里的社群（按状态筛选，下架、恢复、改备注）、待审核（批准或下架）、目录的举报（处理完、重新打开、备注，或者直接下架被举报的社群；证据按纯文本显示）、拒收的服务器、关键词和分类（键和中英文名称）。拒收名单、关键词和分类每次整份替换，备注最多 1000 字。

## 开发

需要 `.nvmrc` 写的 Node 版本（26.15.0）。

```sh
cd web/admin
npm ci                # 按 package-lock.json 安装
npm run check         # tsc 类型检查（网页和 tools/ 各一遍）和 Biome
npm test              # Vitest，happy-dom 里跑页面
npm run build         # 构建到 dist/
npm run licenses      # 依赖的许可都要在宽松名单里
npm run format        # Biome 改格式
```

依赖都写死版本。运行时只有 Preact，其余是构建工具。新加依赖要是宽松许可（Apache-2.0、MIT、BSD 这类，外加按文件生效的 MPL-2.0），`npm run licenses` 读 lockfile 里所有平台的包，不在名单里的就失败；名单在 `tools/licenses.ts`，只放现在用到的几种，需要时再加。

`src/` 里：

| 文件 | 内容 |
| --- | --- |
| `api.ts` | 调后台接口：只带同源的 Cookie，写操作带 `Content-Type: application/json`，非 2xx 的应答变成 `ApiError`（状态、错误码和参数） |
| `session.ts` | 从地址里取出登录令牌、换取会话、读会话、退出 |
| `app.tsx` | 页面框架：登录状态、导航、各页 |
| `directory.ts` | 调目录的管理接口：要断言、到期前换新、答 401 时换一次再试，非 2xx 的应答变成 `DirectoryError` |
| `directory-pages.tsx` | 目录的六页 |
| `reports.ts`、`report-pages.tsx` | 举报页：接口的类型和页面 |
| `governance.ts` | 账号、屏蔽的社群和服务器、文件的类型，以及发请求前对账号 ID、空间 ID、屏蔽条目和 `mxc://` 地址的检查 |
| `account-pages.tsx` | 账号页 |
| `community-pages.tsx` | 社群页 |
| `media-pages.tsx` | 文件页 |
| `server-pages.tsx` | 屏蔽的服务器页 |
| `config.ts` | 可调数值和邀请码的类型，邀请码的状态，键名后缀表示的单位，检查填的值，大小和字节数的换算 |
| `config-pages.tsx` | 可调数值、保留期和存储额度三页，以及邀请码页里的那一项 |
| `invite-pages.tsx` | 邀请码页 |
| `overview-page.tsx` | 概况页 |
| `announcements.ts`、`announcement-pages.tsx` | 公告页：公告的类型、排序、按码位的字数、`server_info` 里的大小、要发的内容，以及页面 |
| `ui.tsx` | 几页共用的部分：失败的提示、备注的表单、要再输入一遍才能点的确认、证据的列表 |
| `routes.ts` | `/admin/` 下的路径和页面 |
| `strings.ts` | 页面上的全部文字和提示，先写中文 |

测试在 `test/`，`fake.ts` 是按方法和路径应答、记下每次调用的假服务器，`dom.ts` 是几页的测试共用的点击、输入和等待。

## 本机预览

开发环境里由 WP0 的 `admin-ui` 服务构建网页，挂给 hs1 和 hs2，打开 `tools/dev/env.sh admin hs1 link --name 你` 打印的链接即可。目录只信 hs2 签的断言，看目录的几页要用 hs2 的链接（`env.sh admin hs2 link`）。

不经开发环境时，在模块的配置里写上构建结果的目录：

```yaml
modules:
  - module: usir_synapse.UsirModule
    config:
      governance:
        admin_ui_dir: /path/to/web/admin/dist
```

模块启动时把文件读进内存，重新构建以后要重启 Synapse。没有 `index.html` 时模块不启动，提示先构建。

## 容器镜像

```sh
docker build -f web/admin/Dockerfile -t usir-admin-ui web
```

构建上下文是 `web/`，`Dockerfile.dockerignore` 只放进构建要读的文件。构建镜像的 Node 版本必须和 `.nvmrc` 一致；结果在 busybox 镜像的 `/dist`，开发环境和一键安装从这里拷走。两个基础镜像都按摘要固定，要升级时同时改标签和摘要；升级 Node 时 `.nvmrc`、`package.json` 的 `engines` 和 Dockerfile 一起改。

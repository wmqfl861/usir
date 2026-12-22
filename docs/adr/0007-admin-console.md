<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# 0007 管理后台的前端和部署：Preact 写的静态网页，由模块在 /admin/ 提供

- 状态：提议
- 日期：2026-12-16
- 提出方：wp10
- 影响的工作包：wp10、wp0、wp1

## 背景

需求 R03-15 要求每台服务器都有治理后台：处理举报，封停账号、关闭社群、屏蔽服务器，由这台服务器的运营者使用。第二阶段要交付后台的骨架和登录（验收标准第 11 条：后台用一次性链接换取会话）。后台调用的接口已经写在约定里：会话、邀请码和可调数值在 `contracts/http/admin-auth.yaml`（WP1），治理在 `contracts/http/admin-governance.yaml`（WP10），都在 `/_usir/admin/v1` 下。

约定已经定下的几点决定了网页的形状：

- 登录没有密码。部署方在服务器上运行 `usir-admin link --name <谁>`，拿到 `<public_baseurl>admin/#link=<令牌>`。令牌在 `#` 后面，服务器和代理的日志都看不到；网页要先把它从地址栏和历史记录里去掉，再换取会话。
- 会话是 Cookie `usir_admin_session`（HttpOnly、Secure、SameSite=Strict、Path=/_usir/admin/），8 小时，不延长。写操作要求 `Origin` 是服务器的 `public_baseurl` 或模块配置的 `admin_origins`，跨站的请求一律 403。所以网页最好和接口同源。
- 浏览器里不放 Matrix 令牌，后台的操作都由模块用服务账号代办。

另外几条约束：

- 自建服务器也要有后台，WP1 的一键安装要能带上它，部署方不一定用我们的入口代理。
- 不接入第三方服务：不用 CDN，不加统计和崩溃上报。
- 第三方代码只用宽松许可（`CONTRIBUTING.md`），每个依赖都要固定版本。
- 网页处理的是登录链接和后台会话，要有严格的内容安全策略，不能有内联脚本。

## 决定

1. 网页是 `web/admin` 里的单页应用，构建出来只有静态文件：
   - TypeScript 加 Preact（MIT），用 Vite 构建，Vitest 和 happy-dom 测试，Biome 做格式和检查。版本全部写死，`package-lock.json` 带完整性哈希，Node 的版本写在 `.nvmrc`（26.15.0，现在的长期支持版）。
   - 运行时只有 Preact 一个依赖，其余都是构建工具。
   - 构建结果是 `index.html` 加 `assets/` 下带内容哈希的脚本和样式，没有内联的脚本和样式，也没有 source map。
   - 页面按路径路由（History API），各页的文字集中在 `src/strings.ts`，先写中文。
2. 由 `governance` 子包在 `/admin/` 提供网页（`usir_synapse/governance/console.py`），只在配置了 `governance: {admin_ui_dir: <目录>}` 时提供，不配就是 404：
   - 启动时把目录里的文件读进内存，只认构建会产生的文件类型，跳过隐藏文件和符号链接，单个文件不超过 5 MiB、合计不超过 20 MiB。没有 `index.html` 就启动失败，提示先构建。
   - `/admin/` 和 `/admin/` 下其他不是文件的路径都答 `index.html`；`assets/` 下找不到的文件答 404；`/admin` 用 308 转到 `/admin/`。
   - 每个应答都带安全头：`Content-Security-Policy`（`default-src 'none'`，脚本、样式、字体、连接、清单只许本站，图片另许 `data:`，官方服务器的连接另许目录的来源（第 6 条），`base-uri`、`form-action` 是 `'none'`，`frame-ancestors 'none'`）、`X-Content-Type-Options: nosniff`、`X-Frame-Options: DENY`、`Referrer-Policy: no-referrer`、`Cross-Origin-Opener-Policy` 和 `Cross-Origin-Resource-Policy` 都是 `same-origin`，还有关掉摄像头、麦克风、定位和支付的 `Permissions-Policy`。
   - `index.html` 不缓存（`no-store`），`assets/` 下的文件缓存一年（`immutable`），其余 `no-cache`。
3. 登录的顺序：网页读到 `#link=` 后先用 `history.replaceState` 去掉它，不论格式对不对；格式不对的不发请求，直接提示链接无效。格式对的交给 `POST /session`，然后读 `GET /session` 显示操作人和到期时间。Cookie 是 HttpOnly，网页拿不到任何凭据，也不往 `localStorage` 写东西。会话到期时网页自己切回登录提示，任何接口答 401 时也一样。
4. 构建和部署：
   - `web/admin/Dockerfile` 在 `web/` 下构建（要用 `web/shared/` 里生成的常量），构建镜像和 `.nvmrc` 的 Node 版本不一致时失败，结果放在 busybox 镜像的 `/dist`，两个基础镜像都按摘要固定。构建只访问 npm 的源；在内存上限 512 MB 的容器里能构建完。
   - 开发环境（WP0）：一次性的 `admin-ui` 服务把 `/dist` 拷进一个命名卷，hs1 和 hs2 只读挂在 `/usir/admin-ui`，`admin_ui_dir` 指向它。
   - 安装出的服务器（WP1）：`install.sh` 先构建这个镜像，作为命名的构建上下文交给 Synapse 镜像，`COPY --from=admin-ui /dist /usr/local/share/usir/admin-ui`，`server.yaml` 的 `governance` 加 `admin_ui_dir`。以后发布流水线出预构建的镜像。
   - 入口代理不用改：`/admin/` 走兜底的转发到 Synapse。
5. CI（WP0 的 `web.yml`）：`npm ci`、`npm run check`（tsc 和 Biome）、`npm test`、`npm run build`、`npm run licenses`。许可检查（`tools/check-licenses.ts`）读 `package-lock.json`，所有平台的包、构建工具也算，只许 Apache-2.0、BSD-2-Clause、BSD-3-Clause、ISC、MIT 和按文件生效的 MPL-2.0，按 SPDX 表达式判断（OR 一边满足即可，AND 两边都要，带 WITH 例外的不许）。
6. 目录的页面只在官方服务器的后台里有（R03-15：项目方管理官方服务器和目录）：
   - 网页登录后取一次 `POST /directory_assertion`。答 404 的不是官方服务器，不显示目录；答 200 时显示，按答复里的 `directory_url` 在浏览器里直接调目录的 `/admin/v1`，断言放在 `Authorization` 头里，不带 Cookie。
   - 断言只放在内存里，快到期时重新取；目录答 401 时也重新取一次，还是 401 就提示后台和目录的配置对不上。
   - `directory_url` 是模块选项 `directory_console_url`，默认是目录部分的 `url`。两者不同的情形是模块和浏览器经不同的地址到达目录，比如开发环境里模块走内部网络。模块在 `connect-src` 里只多放行它的来源；目录的 `[admin] origins` 写后台所在的来源。
   - 不经模块转发：转发要么让模块替浏览器出示断言，要么在模块里再开一组管理接口，都多出一处要管的权限；目录本来就要核对断言和跨域。
7. 举报页里证据的内容：
   - 详情（`GET /reports/{id}`）只有核对结果。内容要运营者点“查看证据内容”、读过“会记进治理日志”的说明并确认以后才取（`POST .../decrypt`），模块记下时间和操作人。
   - 取到的内容只放在这一条举报的页面状态里，收起详情就丢掉；再看要再取一次，也再记一次。
   - 举报人的说明、消息的正文和完整内容都按文本显示：正文是引用，完整内容是 JSON 文本。不渲染 `formatted_body` 这类 HTML，也不加载消息里的图片和文件。
8. 账号、社群、文件和屏蔽名单几页里不能撤销的操作：
   - 停用账号和关闭社群：页面先写明后果，运营者把账号 ID 或空间 ID 再输入一遍，按钮才能点。两者在页面上都只是一个按钮，最怕点错条目；输入 ID 让运营者看清处理的是哪一个。停用的请求本来就要带 `confirm_user_id`，模块再核对一次；关闭的请求不带它，确认只在页面上。
   - 删除文件：先写明后果，再点“确认删除”，不用再输入。只有本服务器的文件能删，影响比停用和关闭小。
   - 屏蔽一台服务器和解除屏蔽（服务器和社群）都能再改回来，但移出和退出的人不会自动回来，所以也先说明，再点一次。屏蔽服务器的确认是 2026-12-22 加的，那时起它的用户也被移出本服务器的社群（0004 的第 7 条）；名单里已经有的条目再填一次只改备注，不用确认。暂停和恢复、隔离和解除隔离都能撤销，直接做。
   - 关闭还是屏蔽由模块判断：房间版本 12 的空间 ID 不带服务器名，页面不知道社群建在哪台服务器上，所以两个都提供；模块答 `USIR_GOVERNANCE_NOT_LOCAL` 或 `USIR_GOVERNANCE_IS_LOCAL` 时，页面说该用另一种。
   - 官方服务器的后台在屏蔽的社群旁边提供“也在目录里下架”，是另一次对目录的调用，和第 6 条一样由浏览器直接调目录。社群建在哪台服务器上不知道时（提前屏蔽的），不提供这一项。
9. 概况、邀请码、保留期、存储额度和可调数值几页（WP1 的 `admin-auth.yaml` 的 `/config` 和 `/invite_codes`）：
   - 可调数值页列出模块定义的全部可调数值，按子包分组、按键排序。保留期和存储额度两页只列各自的几项，按页面自己的顺序，服务器没有的不列；自建服务器的部署方用这两页和邀请码页设置保留期、存储额度和邀请码（计划：同一个后台里的三个页面）。
   - 改动先留在页面上，按接口给出的类型、`min`、`max` 和 `choices` 逐项检查，有不对的不能保存。保存时一次 `PATCH` 只带真正改了的项；模块全收或全拒，拒了以后页面上的改动保留。这些改动都能再改回来，所以不另外确认；每项都能“改回默认”。
   - 以字节计的数值按 B、KB、MB、GB、TB（1024 进位）输入和显示，发给模块的是字节数；天、分钟、秒、MiB、KiB 和百分比按键名的后缀标出。说明用模块给的那句；保留期和存储额度几项的说明是英文，页面另配中文的。
   - 邀请码页最上面是“注册要不要邀请码”这一项可调数值。签发时可以限次数（1 到 1000000）和有效期（按浏览器的时区，精确到分钟），发请求前先查。新签发的码显示在页面上，同时按码的顺序插进列表；它排在已读的几页之后时，留给后面的页。撤销不能恢复，先说明再点一次。
   - 概况页同时读待处理的举报、暂停中的账号、屏蔽的服务器和屏蔽的社群的第一页，写出条数，有下一页时写“以上”；再读可调数值，写出开着的注册方式和要不要邀请码。哪一项读不到就在那一项写“读不到”，不影响别的。
10. 公告页（`admin-governance.yaml` 的 `/announcements`，R01-09）：
   - 公告是 App 里唯一能通知全体用户的办法（服务器没法发邮件和短信），停止服务也靠它；它经 WP1 的 `server_info` 公开，不登录也读得到，页面最上面写明这两点。
   - 发布和修改用同一张表：标题可以不写，内容必填，两者发出前去掉首尾的空白，空的标题不发；语言可选“不限语言”、中文（`zh`）、English（`en`），经接口设了别的语言标签的公告在修改时保留它。字数按 Unicode 码位算，和模块、JSON Schema 一样，页面上随时显示写了多少字。
   - 修改会把 `ts` 改成现在，App 按 ID 和 `ts` 把它当新公告再显示一次，所以修改的表单上先写明这一点；修改后它排到最前面。撤下以后 App 不再显示，已经显示过的可能还留着，所以先说明再点一次。
   - 列表上方写出条数和大约多少 KB（照 `server_info` 里的样子按紧凑的 JSON、UTF-8 计），以及最多 10 条、加起来 64 KB 的限额；超过时模块答 413，页面说先撤下或缩短别的公告，填写的内容留着。标题和内容只当文本显示，保留换行。
11. 治理日志页（`admin-governance.yaml` 的 `/actions`，R03-15）：
   - 几个运营者共用一个后台时，要看得到别人做过什么：谁、什么时候、对什么、做了什么、备注。模块从第一阶段起就把每次改动写进 `usir_governance_actions`，这一页只是把它读出来，每页 50 条，最新的在前面，可以按类别筛选（动作名点前面的那一段）。
   - 日志一直保留，接口里没有修改和删除；查看日志本身不记。网页只有每台服务器自己的运营者能看，不告诉有关的账号和社群，也不给别的服务器。
   - 动作名是开放的：约定列出现有的全部，网页给每个配上中文，测试对照约定，一个都不缺；以后多出来的先按名字显示。可调数值写出是哪一项和新值，邀请码只有第一组。

## 理由

由模块提供网页，而不是让入口代理（Caddy 的 `file_server`）或另一个容器提供：

- 网页和接口自然同源，Cookie 的路径、SameSite 和接口的跨站检查不用另外配置，`usir-admin link` 打印的地址直接能用。
- 只要运行着模块就有后台，自建服务器的部署方用 nginx 或别的代理也一样；安全头写在一个地方，有单元测试，不用在每种代理的配置里各抄一份。
- 代价是 Synapse 多答几个静态文件。文件很小（现在脚本 18 KB、样式 1 KB），从内存里答，只有运营者访问。

用 Preact，而不是 React、Web Components 或不用框架：后台主要是列表、详情和表单，不用框架要手写大量 DOM 操作；React 体积大得多，对这里没有好处；Preact 的写法和 React 一样，TypeScript 的类型检查完整，运行时只有几 KB，许可是 MIT。

用 Vite、Vitest、happy-dom 和 Biome：Vite 直接产出带哈希的静态文件，Vitest 共用它的配置；happy-dom 比 jsdom 轻；Biome 一个工具做格式和检查，不用 ESLint 加 Prettier 的一串插件。这几个都是 MIT 或 MIT/Apache-2.0。

Node 26 而不是 22：26 在 2026 年 10 月成为长期支持版，支持到 2029 年 4 月；22 在 2027 年 4 月停止支持，用不了多久就得换。

许可检查读 lockfile 而不是 `node_modules`：不用先安装，结果和机器无关，别的平台才装的二进制包也在检查之列。

## 影响

- WP10：`web/admin` 和 `console.py` 归本工作包。举报、账号、社群、文件和屏蔽名单几页已经按 `admin-governance.yaml` 做好（第 7、8 条），概况、邀请码和可调数值几页按 WP1 的 `admin-auth.yaml` 做好（第 9 条），公告页和治理日志页按 `admin-governance.yaml` 做好（第 10、11 条）。浏览器里的检查在 `tests/e2e/wp10/browser/`：登录流程 `console.mjs`、目录的几页 `directory.mjs`、治理的几页 `governance.mjs`、自建服务器的几页和公告页 `settings.mjs`。
- WP0：`web.yml` 读 `.nvmrc`，跑上面五个脚本；开发环境加 `admin-ui` 服务和命名卷，`compose.build-ca.yaml` 扩到它；冒烟测试经入口代理取 `/admin/`，核对 200、`text/html` 和安全头；`web/admin/` 改动时也触发 server 流水线；开发环境的模块经内部网络到达目录，所以两台服务器要配上 `directory_console_url`，写目录在本机的地址。ADR 索引的 0007 一行由 WP0 换成正式的一行。
- WP1：`install.sh` 和 Synapse 镜像带上网页，`server.yaml` 配 `admin_ui_dir`。后台会话的限速说明由 WP1 改成如实的说法：标准入口下 `/_usir/admin/v1/session` 不带客户端地址，所有被拒的尝试共用一个限额；正确的链接从不限速，令牌也猜不出来。
- 风险：安装要构建网页，多了 Node 镜像的下载和一次构建；发布流水线出预构建镜像以后就没有了。模块启动时读文件，换了网页要重启 Synapse，网页和模块一起发布，所以没有影响。内容安全策略不许内联脚本，Vite 的配置已经关掉内联资源和预加载的内联补丁，以后加依赖时要注意。

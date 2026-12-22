# WP4 身份、加密与迁移恢复

- 阶段：第一阶段（到 G1）
- 更新时间：2026-12-22

## 做到哪一步

- 开工：WP0 的 #150 去掉了 `OWNERS.yaml` 里 WP4 的代管行。测试向量的生成器按工作包拆分（#151，WP0 合并，#153 补了循环导入和 core 流水线的触发），WP4 的参考实现和样例清单放在 `tools/testvectors/wp4/`，不依赖它的复核放在 `tools/tests/test_testvectors_wp4.py`。转给 WP4 的 5 个约定变更 issue（#14、#36、#57、#67、#126）已对照关闭：WP4 还没有调用这些接口的代码，之后按现在的约定写。
- C7 的密钥身份（`contracts/formats/identity.md`）写定了 G1 冻结项的细节，附 Rust 实现和测试向量：
  - 助记词：只用 BIP-39 把 16 字节种子编码成 12 个词的那一步，不用它算 512 位种子的那一步。英文和简体中文词表放在 `contracts/formats/bip39/`，取自 BIP-39 的参考实现 python-mnemonic 0.21，和 Rust 的 bip39 2.2.0 逐词核对过，约定里钉住 SHA-256。读入时先 NFKC、按 White_Space 分词、中文可以不留空格，错误只有三种：词数不对、词不在表里、校验位不对。
  - 推导：HKDF-SHA256，盐为空，标签放在 `info`，输出 32 字节。密钥存储的口令是派生字节的 base64url（43 个字符），交给 SDK 当口令；更换密钥时口令随之换成新种子的。
  - 身份声明和更换声明：字段不能多也不能少，`v` 是 1，更换链最多 64 份；写明 12 步核对的顺序和原因码。更换链的比较有五种结果（`new`、`same`、`extended`、`shorter`、`forked`），后两种显示警告；记录按根 ID，所以旧根密钥在别的服务器上重新注册也是 `shorter`。
  - 密钥登录的签名：检查顺序和 WP1 的 `auth/keys.py` 一致，`ts` 正好差 10 分钟仍然接受；二次验证用同一种签名，挑战换成 `reauth_id`。
  - `core/usir-security`：规范 JSON（严格解析，错误的先后和 Python 参考实现一致）、带用途的 Ed25519 签名（严格核对，另外拒绝非规范编码的公钥）、账号 ID、种子和助记词、推导、身份声明、更换声明、链的比较、密钥登录的签名。种子和身份密钥用完清零，`Debug` 不显示。
  - 测试向量 `contracts/testvectors/identity/` 的 5 个文件，由 `tools/testvectors/wp4/` 生成。三份 Schema（声明、更换声明、登录签名）按约定收紧，测试检查样例里有效的对象都通过 Schema、结构不对的都被拒收。
  - 以上在 #165 合并。G1 冻结前的设计级安全评审已经由审核线程开始，意见写在 #165 上。
- C7 的链接和二维码（`contracts/formats/links.md`）写定了 G1 冻结项的细节，附 Rust 实现和测试向量：
  - 用户链接、社群链接：各段的写法和编码，解析的顺序和四个原因码（`not_a_usir_link`、`too_long`、`malformed`、`unsupported_version`）；查询参数不看（聊天软件会加），协议和域名不区分大小写，路径整段匹配。
  - 迁移二维码：只有 App 内的 `usir://m#` 写法，内容是版本、新手机的账号 ID 和设备 ID、32 字节的一次性密钥、1 到 4 个局域网地址（二进制拼接后写成一段 base64url）。旧手机只在迁移流程里、对着服务器报告的正在接管的设备接受它。
  - 第三方登录的回调：官网静态页 `/oidc`，登录服务把结果放在井号后面，页面原样经 `usir://oidc#` 交还 App；App 只认自己这次登录的 `state`。
  - `core/usir-security::links`：读写四种链接，迁移的一次性密钥和身份令牌用完清零、`Debug` 不显示。
  - 测试向量 `contracts/testvectors/links/links.json`：12 条写法、118 条读法；`tools/tests/test_testvectors_wp4.py` 用 `urllib.parse` 和正则表达式另写了一套读法复核。
  - 以上在 #181 合并。WP10 确认了回调页和 `/u`、`/c` 的做法，并用浏览器改写过的地址跑过 `web` 的 46 条样例，结果不变；按它的意见，Google 的授权请求改成照文档带 `scope=openid email`（只带 `openid` 文档没写行不行，WP1 有了凭据后试），并写明 App 登记整段路径的写法（Android 的 `android:path`、iOS 的 `components`）。WP5 对照 `LocalInvite` 确认了迁移二维码。
- 按审核线程对 #181 的评审改了链接和二维码（#422）：
  - 入口：`open_link` 带上入口（当面核对的扫码、迁移页面的扫码、通用扫码、点开的链接、粘贴），每种链接只在规定的入口起作用：只有当面核对的扫码能把对方标为已核对，迁移二维码只收迁移页面里的扫码，回调只收点开的链接；联系别的服务器之前先请用户确认；认不出的链接只打开 `http` 和 `https`。C1 的这个参数请 0B 加。
  - 用户链接：密钥身份多一段当前密钥，当面核对只接受以它结尾的声明的链（#294 复核的重要 1；`verify_in_person` 随 #294 的后续 PR 改）。
  - 迁移二维码：加上新手机为每张二维码新生成的 X25519 公钥（WP5 的面对面握手是 NKpsk0），地址按 C2 的 `local_address_allowed`（不许环回、组播、广播、IPv6 链路本地等），二维码最多显示 2 分钟、只接受一次握手；旧手机只收迁移页面的扫码，现取接管状态，连接前请用户确认，只连同一网段的地址。
  - 第三方登录的回调：写明 `state` 挡什么、不挡什么；Android 上回调依次走 Auth Tab、App 认领的 https 回调、回调页（用写明包名的 intent 链接交还）；提交前显示令牌里的账号，注册出新账号时明说。
  - 服务器名只认小写，账号 ID、签名、两个随机数函数和链接用同一条规则（#250 复核的建议 7）；写链接之前先核对，只写读得回来的；首尾空白由核心库去掉。
  - 样例：链接 13 条写法、153 条读法；`oidc-nonce/reauth.json` 的 `refused` 列出不计算随机数的服务器名；身份声明加了服务器名大写的一例。威胁模型 `docs/threat-models/wp4-links.md`。
- C2 的 `IdentityProvider`（`core/usir-types/src/identity.rs`）有了方法，替身是 `usir_testkit::identity::FakeIdentity`，先交给 WP3、WP5、WP6：
  - 本机的密钥身份：新建（返回推导出的账号 ID 和只显示一次的助记词）、凭助记词恢复（两种语言）、查看、删除，以及密钥登录的签名和二次验证的签名（单独的 `usir:key-reauth:v1`，带上用途，两种签名互不通用）；签名里的服务器名必须是 App 自己定的，不取服务器自报的。交叉签名建好之后发布身份声明，每份的 `ts` 都晚于它替换的那份。
  - 联系人的身份：`check_contact` 给出对方现在的主公钥、是否已核对，密钥身份再给出声明的核对结果、更换链的比较、主公钥和接受过的比较，以及根 ID 是从哪些账号认识的。`IdentityCheck::verdict` 把结果归成四种：没有异议、没有绑定、要用户确认、警告；`IdentityCheck::action` 再结合私聊登记的主公钥给出做法（继续、先问、拒绝）。记忆的规则见下面 #205 评审之后的一条。
  - 加密记录：`set_up_record_key` 只在建立秘密存储的地方生成记录密钥；`seal` 和 `unseal` 在本机还没收到它时报 `USIR_SECURITY_RECORD_KEY_PENDING`，账号没有时报 `USIR_SECURITY_NO_RECORD_KEY`；读不到的记录分三种（`Unreadable`、`NewerFormat`、`OtherRecordKey`），只有第一种可以改写（#294 之后）；已有历史的私聊读不到对方记录时，`IdentityCheck::action` 收 `Registration::Lost`，核对的结论再好也先问用户（审核线程对 #294 的复核）。
  - 事件：联系人的核对结果变了、用户确认了对方的新身份、账号的设备变了。
  - 替身和真实实现行为一致，但不做密码学，也不按 C7 的格式：密钥是随机字节，根 ID 只是形状对，签名和封装用 SipHash，助记词用 BIP-39 的词表但校验位更简单。它另有测试用的控制：更换密钥、确认联系人、设备变化、没有记录密钥，以及服务器能做的替换、删除和重放声明。
  - 接口按审核线程对 #165 的意见（第 3、4、5、7 条）改过，在 #205 合并。
- 按审核线程对 #165 的设计级评审补齐了 C7 的冻结项，附 Python 参考实现、样例和 Rust 实现：
  - 解析和版本：按原文核对时先严格解析，解析不通过和超出规范 JSON 的限制都是第 1 步的 `malformed`；`signing.md` 写明最多 128 层嵌套，键里落单的代理项按原样比较。`v` 是更大的整数时给新的原因码 `unsupported_version`，App 提示更新；声明加签了名、读不懂可以忽略的 `ext`。
  - 签名里的服务器名由 App 自己确定、一律小写，`server_info` 报的只用来核对；第三方登录的随机数同样。二次验证有了单独的签名 `usir:key-reauth:v1`，带用途，和登录签名互不通用；Google 和 Apple 的二次验证随机数用 `usir:oidc-reauth:v1`。
  - 更换密钥：写明一并重置交叉签名、新建备份版本、换记录密钥和口令；更换声明的时间取到天；新增新密钥的持有证明 `usir:key-rotation-proof:v1`，服务器另外拒绝已记录的密钥和满了的链。
  - 声明的 `ts` 给链相同的声明分新旧，旧声明重放是 `replayed`；没有声明的密钥身份是单独的“没有绑定”；记忆记下原账号，同一个根 ID 出现在别的账号上先重新核对原账号；恢复时 App 永远不注册。
  - 助记词读入先去掉看不见的格式字符；助记词的文字和中间结果用完清零，身份私钥不出 `usir-security`；写出的签名对象先自查。
  - 样例：新增 `identity/key-reauth.json`、`identity/rotation-proof.json`、`oidc-nonce/reauth.json`，声明和登录签名加了按原文核对的情形；新增 `key-reauth`、`key-rotation-proof` 两份 Schema。审核线程的差分测试在声明、更换声明、登录签名、助记词、链的比较上各跑 8000 例，Rust 和 Python 0 条差别。
  - 威胁模型 `docs/threat-models/wp4-identity.md` 写了密钥身份这一部分。
  - 以上在 #250。
- 按审核线程对 #205 的评审、对 #250 的复核和 Ak 对“没有绑定”的决定，改了 C2 的接口和替身、`identity.md`、威胁模型和对方记录：
  - 发布声明（新的一节“发布身份声明”）：只由本机自己的动作触发，只在登录的是密钥身份的账号、本机持有账号主密钥的私钥并由它签过时签；`ts` 取当天零点和“上一份加 1”里较大的，上一份只取本机记下的和资料里同一条链、核对通过的那份，服务器推不动；写完读一遍。`check_own_declaration` 自查出五种结果，`not_held`（服务器可能换掉了交叉签名）和 `foreign`（链上有密钥泄露）都警告，绝不为别人的主公钥发布。
  - 记忆（“更换链的记忆”重写）：每个根 ID 记接受的链和来源、没有确认的最长延长、是否有争议；主公钥和 `ts` 按账号记，最多 8 个账号。记忆只在第一次见到、用户确认显示给他的内容、当面核对、读到对方记录时变；`extended` 一律要确认，比见过的延长短是 `shorter`，两条走向不同的延长是 `forked`，只有当面核对能结束。同一个根 ID 出现在别的账号上时先重新核对记忆里的账号。对方记录整份比较，用户确认和当面核对的记忆不让位。
  - 核对的结论（新的一节）：四种结论和做法的总表，C2 的 `IdentityCheck::action` 照它实现。按 Ak 的决定，“没有绑定”（密钥身份没有声明、根 ID 也没有记忆）不能私聊和邀请，当面核对过它现在的主公钥之后才可以；`verify_in_person` 是越过它和越过链的警告的唯一办法。`unsupported_version` 在安全上和无效一样。
  - 更换密钥的做法：新的秘密只写在新口令的密钥下面，所以先建新的密钥存储密钥再提交更换；服务器接受时登出其他设备、取消进行中的接管（请 WP1 加进 C3）；重置交叉签名之后紧接着发布；中断后可以接着做，任何时候都有一套助记词既能登录又能打开密钥存储；几台服务器各提交一次。
  - 其他：密钥存储口令的参数写出数值（`m.pbkdf2`，500000 次，读的时候接受 1 到 1000000 次）；钱包的 12 个词一定通过校验，所以恢复永远不注册，依据是请 WP1 在 C3 加的 `login_only`，加上之前靠恢复的请求不带工作量证明；二次验证只签 App 自己取到的 `reauth_id`；反向核对整体比较协议、主机和端口；`ext` 只放忽略了也安全的内容。
  - C4 的对方记录 `org.usir.dm.peer`（WP5 的文件，和它商定）：加 `declaration_ts`，和 `chain_end` 同时出现；`chain_end.length` 最多 64，写明是接受的链的末端；样例重新加密。
  - 替身的测试 29 个，#205 评审附的 12 个演示都反过来成了回归测试；C2 的总表测试覆盖四种结论和三种做法。
  - 集成值守托办的两项签名向量由 WP4 审核合并：#276（Ed25519 严格核对的三条反例），#277（规范 JSON 的 128 层、129 层和超长整数；参考实现几处错误同时出现时和核心报的一样，差分测试 8 万例全部一致）。
- 加密记录的格式 `usir-sealed-v1`（`contracts/formats/sealed-record.md`）补齐了细节，附 Python 参考实现和样例：
  - 记录密钥只在建立秘密存储的地方写进去，重置时沿用本机存着的那把，本机也没有才生成；别的设备等它到，绝不自己生成；更换身份密钥时换一把新的、重新封装。打得开账号现在的秘密存储时总用其中的那把，打不开才用存档里的。
  - 记录密钥不直接用：用 HKDF-SHA256 按格式名派生加密密钥（`usir-sealed-v1:key`）和 8 字节的密钥编号（`usir-sealed-v1:kid`）。封装多了 `kid`，字段不能多也不能少。
  - 解封 9 步的顺序和原因码，读不到分三种：格式更新的（同账号另一台设备上更新的 App 写的）当作没有记录、绝不改写；别的记录密钥封的，用存档里的那把时同样绝不改写（本机的可能旧了），用秘密存储里现在的那把时是更换或重置之前留下的、谁也读不了，可以改写，免得重置秘密存储之后旧记录一直占着位置；其余的可以改写。
  - 样例 `contracts/testvectors/sealed/sealed.json`：派生 2 条、封装 4 条、解封 51 条，每一步都有反例，还有换了房间、账号、用途和记录密钥的情形。参考实现用 PyNaCl（libsodium），`tools/tests/test_testvectors_wp4.py` 用 OpenSSL 的 ChaCha20-Poly1305 和另写的 HChaCha20 另写了一套读法，结果一致。Schema 加了 `kid`，`org.usir.dm.peer` 的样例按新格式重新加密，明文不变（WP5 的文件）；`tools/tests/test_examples.py` 跟着改成先派生（WP0 的文件）。
  - 替身的解封按同样的顺序：字段多了、不是 `usir-sealed-v` 开头的格式都是 `Unreadable`，密钥编号先于随机数检查；替身记下用过的记录密钥，`set_record_key_available(false)` 表示打不开账号现在的秘密存储。
  - Rust 的实现在 `core/usir-security` 的 `sealed`，见下面加密记录的 Rust 实现一条。
- 按审核线程对 #294 的复核改了身份声明、当面核对和 C2（#422）：
  - 声明加交叉签名主密钥的签名 `master_sig`（复核的重要 1，做法 (b)）：先由主密钥签去掉 `sig` 和 `master_sig` 的部分，再由当前密钥签整份。核对多出第 13 步 `bad_master_sig`，在主公钥的比较之前，所以 `master_key_mismatch` 只出现在两把签名都对的声明上。主密钥的私钥从密钥存储的 `m.cross_signing.master` 读出（WP3 的 `cross_signing_master_secret`），签名之前推出公钥逐字节比较。样例加了 8 条（`master-sig-*`、`bound-to-another-master-key`、`forked-with-the-real-master-key` 等），Schema 和事件里的示例重新签名，`usir-security` 加了 `MasterSigningKey`。
  - 当面核对（做法 (a) 也做了）：用户二维码带当前密钥（链接的 PR），`verify_in_person` 收 `ScannedIdentity`，只接受以扫到的当前密钥结尾的链；“没有绑定”时记下扫到的当前密钥，之后第一次见到的声明拿它比较（复核后来补的建议）。只认当面扫码，Matrix 的用户验证不算（一般 5；项目方 2026-12-19 定：只认当面扫码，比对表情不算）；“没有绑定”的账号发来的私聊邀请也不接受，`confirm_contact` 答 `NOT_CONFIRMABLE`（一般 6）；没有主公钥的账号不能私聊（建议 5）。identity.md 加了“当面核对”一节。
  - 更换密钥：链延长而主公钥没变一律警告，App 重置交叉签名之前不发布（`not_reset`、`CROSS_SIGNING_NOT_RESET`）；恢复时自己的链只从规定的几处取（一般 7、建议 3；现在的做法见下面“更换密钥的做法”一条）。自查多出 `leaked`，`foreign` 改成立刻重置交叉签名、重新发布（建议 1）。C3 0.4.0（WP1 的 #328，已合并）的 `login_only` 和更换密钥的错误码写进去。
  - 记忆：`rechecked` 只在原账号都核对通过、结论不是警告时为真（一般 2）；比对方记录长的第一次见到让位给记录，多出来的算没有确认的延长（一般 3）；重置和发布之间显示“对方正在更新”，一分钟后再核对（建议 7）。
  - 替身：更换密钥连同重置交叉签名一起做（建议 2），声明分带不带主密钥的签名；复核的 `e1` 到 `e6` 都反过来成了回归测试（建议 9）。威胁模型加了 T27 到 T29 和 R12 到 R14。
  - 持有证明补上按原文核对的样例（`rotation-proof.json` 的 `texts` 8 条，包括 `rotation` 里面有重复的键），Rust 加 `verify_rotation_proof_text`；声明的原文样例加上链里的更换声明有重复的键（#250 复核的建议 6）。C3 0.4.0 起更换声明不再单独出现在请求体里，只在持有证明和声明的链里，所以没有另写单独的更换声明的原文样例；`org.usir.identity_chain` 的原文样例随它的 Schema 一起写。
- 按审核线程对上面三组修改（加密记录、链接、#294 复核的修改）的复核（重要 1 条、一般 2 条、建议 10 条），和停工期间接续的审核代理的两轮复核，改了约定、C2 的说明、替身和官网（#422）。停工期间的修改是接续的开发代理做的，原线程和审核线程回来后逐行看过，只有更换密钥的规则重新定了（下一条）。其余的：
  - 一般 1（更换救不回之前被改写的对方记录）：第 5 步写明做更换的手机按本机的登记重新封装，不拿服务器上的记录来覆盖；威胁模型 R3、R16。复核提的两层加固（不是自己写的、和记忆不一致的记录先问用户；更换之后把来自记录的登记标成要重新确认）留给 WP4 和 WP5 再定。
  - 一般 2（迁移第一帧“属于本账号”）：links.md 第 5 步和 `wp4-links.md` 的 T5、R1、R2，核对的做法随迁移协议定（下一步第 5 条）。
  - 建议 1（`not_reset` 时不出示当面核对的二维码）、2（链在认证加密的明文里：key-file.md、backup.md，读到的链逐份核对）、3（更换声明在第 1 步签好存进本机，重试用这一份）、6（`NO_RECORD_KEY` 也交 `Registration::Lost`）、8（`MasterSigningKey` 不再 `Clone`）、9（R17）都改了。建议 5（封装对象按规范 JSON 的限制读）在加密记录的 Rust 实现的 PR 里。建议 4（WP0 的 `usir_ref.py`、账号 ID 的样例）由 WP0 开 PR；建议 7（`master_sig` 严格核对的样例）没有做，见下一步第 7 条。
  - 复核的三个探测测试 `f1` 到 `f3` 收进替身的测试（`the_fork_is_not_accepted_in_person`、`an_unbound_scan_keeps_the_key_scanned`、`a_first_sight_of_the_fork_halfway`）。
  - Ak 2026-12-19 定了“没有绑定”只认当面扫码，比对表情不算（#294 复核的一般 5），代码本来就这样做。`org.usir.dm.peer` 的说明（WP5 的文件）：已有历史的私聊读不到记录时，用户在本机确认对方之前什么都不发（Ak 2026-12-17），主公钥已经核对过（`verified`）的照常继续（Ak 选的是“用户确认或当面核对之前不发消息和密钥”，核对过的符合，WP5 确认）；确认之前不写记录，`source` 是 `membership` 的读回来算读不到。
  - 官网（WP10 的文件）：`web/site/src/links.ts` 的 `parseWebLink` 按这一版的 links.md 读，先去掉首尾的五种空白（从两头各扫一遍），密钥身份的用户链接三段、别的账号两段，服务器名只认小写，解码不去掉段首的字节序标记；`links.json` 里网页的向量从 46 条变成 65 条（读法共 155 条），`web/site/test/`、`tests/e2e/wp10/browser/site.mjs` 和两份 README 跟着改，第三方登录回调的测试加了字节序标记的断言。WP10 的进度页和需求追踪表 R03-16 一行还写着 46 条，请 WP10 跟上。
  - 改了的样例 `chain-limit.json`、`rotation-proof.json` 是 WP1 的服务器测试读的，`server/synapse-modules` 的全部测试照样通过。
- 更换密钥的做法（2026-12-22，和审核线程、WP3 一起定）。原来的第 2 步把密钥存储里现有的秘密都复制到新口令的密钥下面，服务器以后能把旧主密钥、旧备份密钥和旧记录密钥摆回来，它们拿着旧种子的人都有；停工期间写的“按秘密里记着的主公钥担保”只挡住了主公钥，还带来新的麻烦。现在：
  - 总规则（identity.md“更换密钥的做法”）：旧值从头到尾不写到新口令的密钥下面。密文绑定密钥和秘密的名字，从没写过的值服务器摆不出来，设备不用认新旧。新的链和旧的备份密钥放进过渡秘密 `org.usir.key_rotation`，做完就删；第 5 步写成七小步，每一步都能重做；新的备份密钥和记录密钥等重置完成之后才生成；接受到发布之间停下几件事（不发消息、不往旧的备份上传、不生成也不收新的备份密钥和记录密钥、不采信旧的用户签名、不核对设备、不出示二维码）。
  - 发布的第 4 个条件：链不为空时，签新的声明之前从当前种子的口令打得开的密钥下面读出主密钥的私钥，读不到就不发布。秘密 `org.usir.identity_chain` 只剩链，不再记主公钥。签好的声明原文留在本机，还合用就原样再写，服务器藏起什么都逼不动正在用的手机重置。
  - sealed-record.md：本机存着的记录密钥记着它属于哪把当前密钥，更换一被接受就作废。backup.md：更换之前的备份文件里的交叉签名私钥、备份密钥和记录密钥不导入。
  - C2：`OwnDeclaration::Published`、`NotReset`、`publish_declaration`、`set_up_record_key`（更换之后、重置之前答 `CROSS_SIGNING_NOT_RESET`）、`Registration::Lost`、`IdentityCheck::verified` 的说明照改，方法的签名不变。
  - 替身按“哪把密钥下面、哪个名字”存秘密，服务器留着写过的每一份，能摆回、藏起、弄坏，造不出新的。测试控制：`rotate_key` 做第 1 到第 4 步，`store_cross_signing_keys` 是 5.1 的写入，`finish_rotation` 是 5.7，`restore_rotated_key_identity` 凭新助记词恢复；`FakeIdentityNetwork` 的 `secret`、`written_secrets`、`show_secret`、`write_secret`。
  - 按审核线程对 #422 的两轮评审改的：每次重置或者取回交叉签名，C2 都在换私钥之前取消进行中的设备核对、清掉本机对自己其他设备的本机信任，换好之后、新建备份之前清空秘密收件箱（T30：比对过表情的旧手机在重置之后还能要到新的秘密，matrix-sdk 0.20.1 上确认成立）；重做重置时只认本机提交之前记下的那把新主公钥，记录属于这一次更换，一把也不持有的重新重置；往旧的备份上传从提交之前就停；`recover` 的每一种错误怎么办写成一张表（“恢复”），没有更换过密钥的账号重建之前先问用户，请求失败不算读不到；自查先报 `leaked` 和 `foreign`，不管绑定哪把主公钥、本机这时能不能发布，`Foreign` 带 `names_master_key`，发布同时答 `CROSS_SIGNING_NOT_RESET` 时两件都做；R3 写明私聊里登记新规则、丢弃外发会话还要 WP5 和 WP3 做。
  - 替身的测试（`identity::tests`）42 个，没有标成 `ignore` 的。`whatever_the_server_shows_nothing_from_before_a_rotation_is_used` 连着更换两次，每一步之后把写过的每一份任意组合摆回去；`walk` 是审核线程写的随机走法，服务器在每两次回答之间都可以换说法，几台手机互相接手，还留着旧密钥的手机也在里面（`WALKS`、`STEPS`、`WALK_FROM` 可以加长）。故意把规则改坏 15 处，再加随机走法里的 4 处（留着以前的信任、有哪把就写哪把、上一次的记录没有清掉），每一处都有测试不通过。
  - 要 WP3 在 C2 补的：第 2 步的写法、只读过渡秘密的链、不查齐不齐就换默认密钥、只写三把交叉签名私钥、用过渡秘密里的备份密钥取回旧版本、收尾和放弃，停下和恢复发送，停下往旧的备份上传（`reset_key_backup` 现在会先把旧的版本传完，更换时不能这样）；每次换私钥时清掉以前的信任，提交之前交出新的主公钥；连同一条一致性测试：每一步之后把新密钥下面的密文全部解开，没有一份是旧值。
- 加密记录的 Rust 实现 `core/usir-security` 的 `sealed`（代替 #374；停工期间由接续的开发代理补上建议 5，原线程和审核线程回来后逐行看过，没有要改的代码，审核线程拿随机输入和参考实现比过 16 万次，结果相同）：
  - 派生的两个标签、附加数据、封装和解封 9 步按 sealed-record.md，原因码和样例一致。XChaCha20-Poly1305 用 RustCrypto 的 `chacha20poly1305` 0.11.0：工作区的根文件加了这一项，锁文件里本来就有（vodozemac、matrix-sdk-store-encryption 和 usir-p2p 用的 snow 都依赖它），`tools/ci/core_deps.py` 的规则照样满足。
  - `seal` 自己从 `usir_types::Rng` 取随机数，调用方给不出重复的；`RecordKey` 不能 `Clone`，`from_bytes` 按引用收密钥，`Debug` 只显示 `RecordKey(..)`；从秘密读记录密钥不经过没清零的缓冲区，加密密钥派生进会清零的内存。HKDF、HMAC、Poly1305 和 XChaCha20 自己留在栈上、清零不了的几样，在 `cipher` 和 `expand` 的说明里照实写明。
  - 复核的建议 5：封装对象也按规范 JSON 的限制读，读不了的是 `malformed`，不再当作更新的格式。样例的解封加 2 条（共 53 条），新增按原文解封的 `texts` 9 条，Rust 的 `open_text` 读原文。Python 的两套实现、Rust 和替身给出相同的结果，替身只对照在前 3 步就有结论的情形（它的密钥编号和加密是假的）；替身顺带改了第 3 步的顺序：三个字段先确认是字符串，再看密钥编号。
- 更换密钥用的两个秘密写定了细节（identity.md 新的一节“自己的链从哪里读、怎么核对”）：
  - 秘密 `org.usir.identity_chain` 和过渡秘密 `org.usir.key_rotation` 各有一份 Schema；读的时候 7 步的顺序和原因码，和身份声明用同一套；从身份声明里取链走声明的第 1 到第 12 步，主公钥不看。核对通过不等于就是本人的链，所以只从规定的几处取（威胁模型 T29），单子和先后只写在这一节。版本更高的秘密不改写、不删除，请用户更新 App（审核线程的一般 1）：不然旧版本的 App 接手做完更换时会删掉过渡秘密，旧的备份密钥就永远没有了。开始新的更换时只提醒、不拦住（审核线程对 #474 的复核）：种子可能已经泄露，而拿着它的人放得进一份哪个版本都读不懂的过渡秘密。
  - `core/usir-security` 的 `own_chain`：写、读 `org.usir.identity_chain`，核对过渡秘密、密钥文件和备份文件里的链，从身份声明里取链。过渡秘密由 C2 读写（WP3），旧的备份密钥不经过 WP4。
  - 测试向量 `contracts/testvectors/identity/own-chain.json`：`identity_chain` 38 条、`key_rotation` 28 条、`declarations` 9 条，各有一条 64 份的链，过渡秘密的那一条连同 8 项备份，是它最长的样子；`tools/tests/test_testvectors_wp4.py` 另写了一套读法复核。随机改动的输入上几套读法结果也相同：我自己跑过 7.5 万条（两套 Python 全部比过；过渡秘密里 C2 就会拒绝的不到 Rust 这里，Rust 比了 4.3 万条），审核线程另写的程序跑过 10 万条。

## 下一步

1. C1 的 `open_link` 带上入口之后（0B 第二步），写按入口处理的核心库测试（`wp4-links.md` 的 T1、T2、T10、T12）。
2. `IdentityProvider` 的真实实现：种子和更换做到哪一步放进 `SecretStore`，链的记忆、签好的声明和记录密钥放进存档，加密记录用 `usir-security` 的 `sealed`，经 SDK 取到的账号数据按 JSON 原文交给 `open_text`；替身和真实实现跑同一套一致性测试。更换要用 WP3 的方法（上面“更换密钥的做法”最后一条）。要 WP3 在 `MatrixGateway` 里补读写资料字段（`org.usir.identity`），在 `CryptoGateway` 里补验证状态、恢复密钥、密钥存储里的自定义密钥（`org.usir.record_key`）、身份和设备变化的事件。
3. 举报证据的会话导出：WP3 在 #266 给 `CryptoGateway` 加上了 `export_room_keys`（每个会话一份 C3 的 `MegolmEvidence`），WP4 把它接进核心库的举报流程（ADR 0003）。
4. 密钥文件、联系人清单的格式细节和样例（密钥文件里的链按 identity.md“自己的链从哪里读、怎么核对”的第 4 步起核对，Rust 的 `verify_own_chain` 已经有了）。
5. 验证 09（换手机时的迁移与恢复）：两台命令行客户端在开发环境里试备份文件、从服务器恢复（恢复密钥、恢复密码、旧设备）、只读导入和面对面迁移的可行性，写报告。
6. 协议说明、需求追踪表里 WP4 牵头的行（R04-13 的服务器一侧证据是 WP1 的 `server/synapse-modules/tests/auth/test_rotation.py` 和 `server/synapse-modules/tests/integration/test_synapse.py::test_a_key_rotation_logs_the_other_devices_out`），命令行客户端的密钥身份注册和登录（和 WP3 一起）。
7. 后续修改的复核留下的：建议 4 由 WP0 开 PR、WP4 审核（`tools/testvectors/usir_ref.py` 的 `parse_account_id`、`user_id`、`oidc_nonce` 只认小写，正则不再放过末尾的换行；`account-id/*.json` 加服务器名带大写的一例，WP1 的服务器测试也读这些样例；`oidc-nonce/nonce.json` 加 `refused`）；建议 7 的 `master_sig` 严格核对的样例（小阶的主公钥、非规范编码、只有宽松核对才通过的签名），第二套复核用的 OpenSSL 收小阶公钥（主公钥是单位元、签名是 R 为单位元和 S 为 0 时它答通过），要先给它补上和 `verify_strict` 一样的检查；R16 的两层加固和联系人一侧“记下被换掉的主公钥”（R17），和 WP5 一起定做不做。
8. 联系人确认对方更换了密钥之后，丢掉自己在这个私聊里的外发会话（威胁模型 R3）：WP5 采纳了，规则换成另一把主公钥时由 WP3 的 C2 丢掉，随私聊引擎做。

## 已经达到的验收标准

- 第 1 条：Rust（`core/usir-security/tests/vectors.rs`）和 Python（参考实现，以及 `tools/tests/test_testvectors_wp4.py` 另写的复核）对账号 ID、签名、身份声明、更换链、持有证明、登录和二次验证的签名、第三方登录的随机数和链接的同一组样例给出相同的结果。WP1 的服务器对 `identity/key-login.json` 的 15 条样例跑过（#196），作为登录和二次验证的应答都和样例一致。官网的跳转页（WP10 的 `web/site/src/links.ts`）对 `links/links.json` 里 `web` 为真的 65 条给出相同的结果（`web/site/test/links.test.ts`，原样的和浏览器改写过的；真浏览器里的 `tests/e2e/wp10/browser/site.mjs`）。加密记录的样例 `sealed/sealed.json` 由 Python 的两套实现和 Rust（`usir-security` 的 `sealed`）核对，结果一致。
- 第 4 条的格式部分：任何一个字段改动、主公钥不符、主密钥的签名不对、链断开都核对失败并给出原因（样例 `identity/declarations.json` 的 `changed-*`、`master-key-mismatch`、`master-sig-*`、`chain-*`）。App 里的显示还没做。

## 没有解决的问题

- 更换密钥之后换服务器：注册只认根密钥的签名，根密钥换掉之后到新服务器注册需要带上更换链，C3 的 `key/verify` 现在不收链。等 WP1 第三阶段做更换接口时一起定。

## 正在等什么

- 审核线程看这一版的差异。
- WP5：更换之后还没有新的记录密钥时，`unseal` 答 `USIR_SECURITY_NO_RECORD_KEY`，按读不到对方记录处理（交 `Registration::Lost`）；接受到发布之间不发消息；`wp5-dm.md` 确认之后重写记录的那一句加上原来是 `membership` 的（WP5 的 PR）。
- 0B 在 C1 的 `open_link` 加上入口；WP0 的服务器名只认小写的 PR（下一步第 7 条）。
- WP3 更换密钥用的 C2 方法和一致性测试（上面“更换密钥的做法”最后一条），以及下一步第 2 条要它补的方法。

## 需要的真实凭据

无。

# WP4 身份、加密与迁移恢复

- 阶段：第一阶段（到 G1）
- 更新时间：2026-12-19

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
- 按审核线程对 #181 的评审改了链接和二维码（#LINKS_PR）：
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
- 按审核线程对 #294 的复核改了身份声明、当面核对和 C2（#FOLLOWUP_PR）：
  - 声明加交叉签名主密钥的签名 `master_sig`（复核的重要 1，做法 (b)）：先由主密钥签去掉 `sig` 和 `master_sig` 的部分，再由当前密钥签整份。核对多出第 13 步 `bad_master_sig`，在主公钥的比较之前，所以 `master_key_mismatch` 只出现在两把签名都对的声明上。主密钥的私钥从密钥存储的 `m.cross_signing.master` 读出（WP3 的 `cross_signing_master_secret`），签名之前推出公钥逐字节比较。样例加了 8 条（`master-sig-*`、`bound-to-another-master-key`、`forked-with-the-real-master-key` 等），Schema 和事件里的示例重新签名，`usir-security` 加了 `MasterSigningKey`。
  - 当面核对（做法 (a) 也做了）：用户二维码带当前密钥（链接的 PR），`verify_in_person` 收 `ScannedIdentity`，只接受以扫到的当前密钥结尾的链；“没有绑定”时记下扫到的当前密钥，之后第一次见到的声明拿它比较（复核后来补的建议）。只认当面扫码，Matrix 的用户验证不算（一般 5；项目方 2026-12-19 定：只认当面扫码，比对表情不算）；“没有绑定”的账号发来的私聊邀请也不接受，`confirm_contact` 答 `NOT_CONFIRMABLE`（一般 6）；没有主公钥的账号不能私聊（建议 5）。identity.md 加了“当面核对”一节。
  - 更换密钥：链延长而主公钥没变一律警告，App 重置交叉签名之前不发布（`not_reset`、`CROSS_SIGNING_NOT_RESET`）。新的链写进只加密在新口令的密钥下面的秘密 `org.usir.identity_chain`，连同发布时用的主公钥；恢复时自己的链只从本机、密钥文件、备份、这个秘密和由当前密钥签名的声明取（一般 7、建议 3）。自查多出 `leaked`，`foreign` 改成立刻重置交叉签名、重新发布（建议 1）。C3 0.4.0（WP1 的 #328，已合并）的 `login_only` 和更换密钥的错误码写进去。
  - 记忆：`rechecked` 只在原账号都核对通过、结论不是警告时为真（一般 2）；比对方记录长的第一次见到让位给记录，多出来的算没有确认的延长（一般 3）；重置和发布之间显示“对方正在更新”，一分钟后再核对（建议 7）。
  - 替身：更换密钥连同重置交叉签名一起做（建议 2，`copy_key_identity_from`），声明分带不带主密钥的签名。测试 32 个，复核的 `e1` 到 `e6` 都反过来成了回归测试（建议 9）。威胁模型加了 T27 到 T29 和 R12 到 R14。
  - 持有证明补上按原文核对的样例（`rotation-proof.json` 的 `texts` 8 条，包括 `rotation` 里面有重复的键），Rust 加 `verify_rotation_proof_text`；声明的原文样例加上链里的更换声明有重复的键（#250 复核的建议 6）。C3 0.4.0 起更换声明不再单独出现在请求体里，只在持有证明和声明的链里，所以没有另写单独的更换声明的原文样例；`org.usir.identity_chain` 的原文样例随它的 Schema 一起写。
  - 更换密钥第 5 步写上 WP3 定的密钥备份的调用顺序（`restore_room_keys_from_backup`、`reset_key_backup`、`delete_other_key_backups`），中途丢了这台设备的情形记作 R15。
- 按审核线程对上面三组修改（加密记录、链接、#294 复核的修改）的复核改了约定、C2 的说明和替身，官网跟上链接的新写法（#FOLLOWUP_PR，和三组修改、#294 的提交一起；停工期间由接续的开发代理做，原线程回来后请过一遍）。复核是重要 1 条、一般 2 条、建议 10 条：
  - 重要 1（秘密 `org.usir.identity_chain` 没了或者读不到）：identity.md 发布的第 4 个条件改成正面的规则，链不为空时只有秘密记着本机当前的链和这把主公钥、或者主公钥是本机在这条链上自己重置得到的才发布，秘密不存在、解不开、`master_key` 是空的、记着别的主公钥或者别的链一律先重置交叉签名，凭新助记词恢复、自己没有更换过的手机也算；自查表的 `not_reset`、“更换密钥的做法”的最后一条、C2 的说明、T28、T29 跟着改。替身按账号存这个秘密，加了测试开关 `set_identity_chain` 和 `record_cross_signing_reset`；`a_phone_restored_without_the_chain_secret_resets_cross_signing_first` 重放复核的攻击（恢复的手机用 WP3 替身的 `recover` 取回旧主密钥的私钥）。在本机把规则改回原来的“没和更短的链一起发布过”跑过一次：只有这一例不通过，秘密删掉时恢复的手机答 `Outdated`。
  - 一般 1（更换救不回之前被改写的对方记录）：第 5 步写明有本机记忆的手机按本机的登记重新封装；R3 写上旧种子在更换之前也写得出记录，新的剩余风险 R16。复核提的两层加固（不是自己写的、和记忆不一致的记录先问用户；更换之后把来自记录的登记标成要重新确认）留给 WP4 和 WP5 再定。
  - 一般 2（迁移第一帧“属于本账号”）：links.md 第 5 步和 `wp4-links.md` 的 T5、R1、R2，核对的做法随迁移协议定（下一步第 5 条）。
  - 建议 1（`not_reset` 时不出示当面核对的二维码）、2（链在认证加密的明文里：key-file.md、backup.md，秘密里读到的链逐份核对）、3（更换声明在第 1 步签好存进本机，重试用这一份）、6（`NO_RECORD_KEY` 也交 `Registration::Lost`）、8（`MasterSigningKey` 不再 `Clone`）、9（R17）都改了。建议 5（封装对象按规范 JSON 的限制读）在加密记录的 Rust 实现的 PR 里。建议 4（WP0 的 `usir_ref.py`、账号 ID 的样例）、建议 7（`master_sig` 严格核对的样例）没有做，见下一步第 7 条。建议 10：占位编号开 PR 时换掉；wp5-dm.md 的旧做法由 WP5 的 PR 改。
  - 复核的三个探测测试 `f1` 到 `f3` 收进替身的测试（`the_fork_is_not_accepted_in_person`、`an_unbound_scan_keeps_the_key_scanned`、`a_first_sight_of_the_fork_halfway`）。替身的测试（`identity::tests`）35 个。
  - 项目方 2026-12-19 定了“没有绑定”只认当面扫码，比对表情不算（#294 复核的一般 5），代码本来就这样做。`org.usir.dm.peer` 的说明加了一句：已有历史的私聊读不到记录时，用户在本机确认对方之前什么都不发（项目方 2026-12-17，WP5 的文件）。
  - 官网（WP10 的文件）：`web/site/src/links.ts` 的 `parseWebLink` 按这一版的 links.md 读，先去掉首尾的五种空白，密钥身份的用户链接三段、别的账号两段，服务器名只认小写；`links.json` 里网页的向量从 46 条变成 63 条，`web/site/test/`、`tests/e2e/wp10/browser/site.mjs` 和两份 README 跟着改。WP10 的进度页和需求追踪表 R03-16 一行还写着 46 条，请 WP10 跟上。
  - 改了的样例 `chain-limit.json`、`rotation-proof.json` 是 WP1 的服务器测试读的，`server/synapse-modules` 的全部测试照样通过。
- 按停工期间接续的审核代理对上面这一批的复核改了约定、C2 的说明、替身和官网（#FOLLOWUP_PR；2026-12-19，原线程回来后请过一遍）。复核是必须改 1 条、应该改 3 条、小问题 5 条：
  - 第 1 条（必须改）：更换的第 2 步把旧主密钥的私钥、旧的备份密钥和旧的记录密钥都复制到了新口令的密钥下面，服务器能把它们摆回给凭新助记词恢复的手机，发布的第 4 个条件只挡住了主公钥。identity.md 的自查表和“更换密钥的做法”最后一条：自己没有更换过的手机遇到 `not_reset` 时先再读一遍秘密，仍然是 `not_reset` 就把更换做完，第 4 到第 7 步一步不少，备份和记录密钥也换新的，对方记录不原样重新封装（之前的记录读不到，交 `Registration::Lost`），重置做不成时告诉用户；“旧种子从此解不开之后的备份和记录”（identity.md、sealed-record.md、威胁模型 R3、R17、T12、T28）改了说法；links.md 迁移第一帧的核对按第 4 个条件担保得了的身份。还没有挡住的写成威胁模型的 U1（重要）：只摆回备份密钥和记录密钥时手机看不出来，重置通过之前该停下什么没有定，替身演示不了，见“没有解决的问题”。
  - 第 2 条：下一次更换的第 2 步把秘密只写在新口令的密钥下面，旧口令的设备读不到担保，会白白重置交叉签名；服务器删掉秘密也能逼它们重置。第 4 个条件多一种确知：本机以前读到过这个秘密记着这条链和这把主公钥，秘密没了照样算。替身的 `Own.reset` 换成 `Own.vouched`，原来重放测试最后一段（读到过担保的手机在秘密删掉之后答 `NotReset`）正是这个毛病，改了过来；新测试 `a_vouch_read_once_outlasts_the_next_rotation`。剩下的写成 U2（只影响可用性）：这段时间里没读到过担保的设备仍会把更换再做一遍（复查 N3 改正了“重置一次”的说法），旧口令的设备一发布就删掉新口令的密钥下面那份新的链；`known_gap_the_next_rotation_hides_the_vouch_from_a_device_that_never_read_it` 写的是该有的结果，标成 `ignore`。
  - 第 3 条：替身发布规则里两处改坏了也没有测试不通过（比较担保时不看链；发布时不把主公钥写回秘密），补了 `a_vouch_is_for_its_own_chain_only`、`publishing_writes_the_vouch_back`。在本机把这两处和新代码的另外四处各改坏一次，每一处都有测试不通过；不加这两例时前两处没有。
  - 第 4 条和第 8 条（官网，WP10 的文件）：`TextDecoder` 默认丢掉段首的字节序标记，官网读得出 `%EF%BB%BF` 打头的一段，核心库答 `malformed`。解码器设 `ignoreBOM`，links.md 写明解码不去掉任何字符，`links.json` 加两条读法（155 条，网页的 65 条）；去首尾空白改成从两头各扫一遍（8 万个空格原来要 3 秒）。
  - 第 5、6、7 条：R17 分开写“更换之后又重置过的和没有更换过的一样”；第 4 个条件写成“自己建立或者重置”；`org.usir.dm.peer` 的说明写上主公钥已经核对过的照常继续（和 identity.md、`IdentityCheck::action`、WP5 的 wp5-dm.md 一致，项目方的决定留不留这个例外见“正在等什么”）。第 9 条是 PR 说明里的勾选和占位编号。
  - 替身的测试（`identity::tests`）40 个，另有 1 个标成 `ignore` 的已知缺口。
- 按接续的审核代理对上面这一批的复查（必须改 1 条、应该改 4 条、小问题 5 条），以及它对 WP5 那一份文字的复查里落在这个 PR 上的一条（D1），改了约定、C2、替身和官网的测试（#FOLLOWUP_PR；2026-12-19，原线程回来后请过一遍）：
  - N1（必须改）：自查是 `not_reset`、本机没有在做更换的手机，原来在换上新的记录密钥之前照样读对方记录、按它登记、补进记忆，第 5 步还会用新的记录密钥把这些重新封装，摆回来的旧记录密钥写的假登记就洗成了真的。现在：只从服务器恢复之后先自查再读对方记录；这样的手机换上新的记录密钥之前对方记录一概不读，不按它登记，不补记忆，不封装，C2 的 `seal`、`unseal`、`remember_peer_record` 和 `set_up_record_key` 答新的错误码 `USIR_SECURITY_ROTATION_UNFINISHED`，已有历史的私聊交 `Registration::Lost`；自查之前已经读过的，按记录做的登记（WP5）和补进的记忆一并作废；做完时只封装用户在本机确认的登记。正在做更换的那台不受这一条影响，照旧做第 5 步。identity.md 的自查表、第 5 步、最后一条和“对方记录”，sealed-record.md，`OwnDeclaration::NotReset` 和新错误码的说明，威胁模型 T28、U1 跟着改。替身：`Own.rotating`、`Own.records_held`、`RootMemory.from_record`，新的测试控制 `replace_record_key`（第 5 步换上新的记录密钥，要先重置）；复查的探测 P4 反过来成了 `a_phone_that_finishes_a_rotation_takes_nothing_from_peer_records`，规则的十一个变异各让它不通过。
  - N2：U1 写全，摆回来的记录密钥和备份密钥每台读密钥存储的设备都会用上，做了更换的那台也在内；重置通过之前手机自己也在用旧的（`recover` 当时就打开了备份，旧自签名密钥签过的设备给的记录密钥也收）。T12、R3、R17 照改，做法要盖住的写进 U1。
  - N3：秘密没了的代价改成“把更换再做一遍”（第 4 到第 7 步），每台最多一遍；U2 写上凭旧助记词恢复的手机会删掉更换的手机新口令那把密钥下面的副本，更换的手机要回到第 2 步；自查表写明做不做、做哪几步不看密钥存储里的样子。
  - N4：补上 `a_vouch_read_once_is_for_its_own_master_key_only`（比较担保时不看主公钥的变异原来没有测试抓得到）和 `a_later_vouch_replaces_the_one_remembered`；T28 写八个变异。
  - N5：C2 的 `CROSS_SIGNING_NOT_RESET` 和 `check_own_declaration` 的说明指向 `OwnDeclaration::NotReset`，T29 跟着改。D1：`org.usir.dm.peer` 的 Schema（WP5 的文件）三处改成“确认之前不写，`membership` 的读回来算读不到”；`Registration::Key`、`Registration::Lost`、`RecordedIdentity`、`Unsealed` 和 identity.md 的“对方记录”写上 `membership` 的情形。
  - 小问题：N6“本机自己新生成的”（从密钥存储取回的不算），N7 记下的担保只留在本机，N9 官网第三方登录回调的两个断言（WP10 的测试），N10 几处措辞（U2 的时间是第 2 步之后、第 3 步之前）。N8 在加密记录的 Rust 实现的 PR 里。
  - 替身的测试（`identity::tests`）43 个，另有 1 个标成 `ignore` 的已知缺口。
- 加密记录的 Rust 实现 `core/usir-security` 的 `sealed`（#SEALED_RUST_PR，含上面 #FOLLOWUP_PR 的提交；实现取自 WP4 线程打包文件 `wp4-sealed-rust` 的 `e398bcf`，停工期间由接续的开发代理逐行复核、补上复核的建议 5，原线程回来后请过一遍）：
  - 派生的两个标签、附加数据、封装和解封 9 步按 sealed-record.md，原因码和样例一致。XChaCha20-Poly1305 用 RustCrypto 的 `chacha20poly1305` 0.11.0：工作区的根文件加了这一项，锁文件里本来就有（vodozemac、matrix-sdk-store-encryption 和 usir-p2p 用的 snow 都依赖它），`tools/ci/core_deps.py` 的规则照样满足。
  - 逐行复核改的：`seal` 自己从 `usir_types::Rng` 取随机数，调用方给不出重复的；`RecordKey` 不再 `Clone`，新增 `RecordKey::generate`；从秘密读记录密钥不经过没清零的缓冲区，加密密钥派生进会清零的内存、再交给 XChaCha20-Poly1305（HKDF、HMAC 和 Poly1305 自己留下的副本见下面复核的一条）；`Debug` 只显示 `RecordKey(..)`。
  - 复核的建议 5：封装对象也按规范 JSON 的限制读，读不了的是 `malformed`，不再当作更新的格式（原来参考实现对 `v` 等于 2 的 63 次方答 `newer_format`，替身答读不到）。样例的解封加 2 条（51 条变成 53 条），新增按原文解封的 `texts` 7 条，Rust 的 `open_text` 读原文。Python 的两套实现、Rust 和替身对这些样例给出相同的结果，替身只对照在前 3 步就有结论的情形（它的密钥编号和加密是假的）。替身顺带改了第 3 步的顺序：三个字段先确认是字符串，再看密钥编号。
  - 停工期间接续的审核代理的复核对这一条没有必须改的，三个小问题都改了：`texts` 加嵌套正好 128 层（更新的格式，绝不改写）和 129 层（`malformed`，可以改写）的两条，三套读法结果相同（9 条）；`cipher` 和 `expand` 的说明改成只写真的清零了的部分：HKDF 留在栈上的伪随机密钥、HMAC 用它做的填充密钥、最后一块输出（32 字节时就是加密密钥）和 Poly1305 的状态，在哪种构建里都没有清零，HMAC 的状态只在有 crate 打开 `zeroize` 时清零（本 crate 没有打开，应用连带的 vodozemac 打开了）；`RecordKey::from_bytes` 按引用收密钥。接续的复查（N8）又补了两样没清零的：每条记录的 XChaCha20 子密钥和 HChaCha20 的中间状态（由后者推得回加密密钥），`chacha20` 的 `zeroize` 只管密码核心；HMAC 的状态里，链式状态由 `sha2` 自己的 `zeroize` 清零，块缓冲区由 `digest` 的清零，`hmac` 的 `zeroize` 只打开后者。应用里两样都打开了，实际没有变化，只改说明。复核的第 1 条点到的 sealed-record.md 那一段随 #FOLLOWUP_PR 的修改一起改了。

## 下一步

1. C1 的 `open_link` 带上入口之后（0B 第二步），写按入口处理的核心库测试（`wp4-links.md` 的 T1、T2、T10、T12）。
2. `IdentityProvider` 的真实实现：种子放进 `SecretStore`，链的记忆和记录密钥放进存档，加密记录用 `usir-security` 的 `sealed`（`sealed/sealed.json` 已经在 Rust 里跑），经 SDK 取到的账号数据按 JSON 原文交给 `open_text`；替身和真实实现跑同一套一致性测试。WP3 的 PR 4b 合并之后，替身的 `rotate_key` 自己重置交叉签名。要 WP3 在 `MatrixGateway` 里补读写资料字段（`org.usir.identity`），在 `CryptoGateway` 里补验证状态、恢复密钥、密钥存储里的自定义密钥（`org.usir.record_key`）、身份和设备变化的事件。
3. 举报证据的会话导出：WP3 在 #266 给 `CryptoGateway` 加上了 `export_room_keys`（每个会话一份 C3 的 `MegolmEvidence`），WP4 把它接进核心库的举报流程（ADR 0003）。
4. 密钥文件、联系人清单的格式细节和样例；`org.usir.identity_chain` 的 Schema 和样例随密钥文件一起定。
5. 验证 09（换手机时的迁移与恢复）：两台命令行客户端在开发环境里试备份文件、从服务器恢复（恢复密钥、恢复密码、旧设备）、只读导入和面对面迁移的可行性，写报告。
6. 协议说明、需求追踪表里 WP4 牵头的行（R04-13 的服务器一侧证据是 WP1 的 `server/synapse-modules/tests/auth/test_rotation.py` 和 `server/synapse-modules/tests/integration/test_synapse.py::test_a_key_rotation_logs_the_other_devices_out`），命令行客户端的密钥身份注册和登录（和 WP3 一起）。
7. 后续修改的复核留下的：建议 4 和 WP0 一起改（`tools/testvectors/usir_ref.py` 的 `parse_account_id`、`user_id`、`oidc_nonce` 只认小写，正则不再放过末尾的换行；`account-id/*.json` 加服务器名带大写的一例，WP1 的服务器测试也读这些样例；`oidc-nonce/nonce.json` 加 `refused`）；建议 7 的 `master_sig` 严格核对的样例（小阶的主公钥、非规范编码、只有宽松核对才通过的签名），第二套复核用的 OpenSSL 收小阶公钥（主公钥是单位元、签名是 R 为单位元和 S 为 0 时它答通过），要先给它补上和 `verify_strict` 一样的检查；R16 的两层加固和联系人一侧“记下被换掉的主公钥”（R17），和 WP5 一起定做不做。
8. 接续的复核留下的两个问题（威胁模型 U1、U2）：U1 和 WP3、WP5、审核线程一起定做法（`org.usir.identity_chain` 记下这条链上的备份公钥和记录密钥的 `kid`，或者更换之前的秘密只放进一个过渡秘密；恢复时先读这个秘密再让 `recover` 导入，重置之前不发房间密钥和记录密钥、不算 `verified`；做完之前不往本机没建的备份版本上传，不收别的设备给的记录密钥；可以考虑把新的备份版本和新的记录密钥挪到重置之前，它们不要二次验证），替身补上备份密钥和摆得回去的记录密钥，重放测试跟着扩；U2 定秘密的名字（一条链一个）或者请 WP3 加一种留下别的密钥下面副本的写法，`org.usir.identity_chain` 的 Schema 随之定（第 4 条），替身的已知缺口测试改成通过。

## 已经达到的验收标准

- 第 1 条：Rust（`core/usir-security/tests/vectors.rs`）和 Python（参考实现，以及 `tools/tests/test_testvectors_wp4.py` 另写的复核）对账号 ID、签名、身份声明、更换链、持有证明、登录和二次验证的签名、第三方登录的随机数和链接的同一组样例给出相同的结果。WP1 的服务器对 `identity/key-login.json` 的 15 条样例跑过（#196），作为登录和二次验证的应答都和样例一致。官网的跳转页（WP10 的 `web/site/src/links.ts`）对 `links/links.json` 里 `web` 为真的 65 条给出相同的结果（`web/site/test/links.test.ts`，原样的和浏览器改写过的；真浏览器里的 `tests/e2e/wp10/browser/site.mjs`）。加密记录的样例 `sealed/sealed.json` 由 Python 的两套实现和 Rust（`usir-security` 的 `sealed`）核对，结果一致。
- 第 4 条的格式部分：任何一个字段改动、主公钥不符、主密钥的签名不对、链断开都核对失败并给出原因（样例 `identity/declarations.json` 的 `changed-*`、`master-key-mismatch`、`master-sig-*`、`chain-*`）。App 里的显示还没做。

## 没有解决的问题

- 更换密钥之后换服务器：注册只认根密钥的签名，根密钥换掉之后到新服务器注册需要带上更换链，C3 的 `key/verify` 现在不收链。等 WP1 第三阶段做更换接口时一起定。
- 重要（威胁模型 U1，接续的复核第 1 条和复查的 N2）：更换的第 2 步复制到新口令密钥下面的旧备份密钥和旧记录密钥，服务器能单独摆回来，读密钥存储的设备都会用上，凭新助记词恢复的手机和做了更换的那台都一样，自查是 `published`，看不出来，之后的备份和记录拿着旧种子的人读得到、写得出；`not_reset` 的手机在重置通过之前还持有旧主密钥，别的设备的房间密钥、记录密钥和 `verified` 都还没有管住，它自己也已经往旧的备份上传房间密钥。`not_reset` 的手机读对方记录这一处已经由复查的 N1 堵上。负责：WP3、WP4、WP5 和审核线程（下一步第 8 条）。
- 一般（威胁模型 U2，接续的复核第 2 条剩下的部分）：下一次更换的第 2 步之后、第 3 步之前，没读到过担保的设备会白白把更换再做一遍，还会删掉更换的手机新口令那把密钥下面的副本，旧口令的设备发布时会删掉新口令的密钥下面那份新的链。只影响可用性。负责：WP4、WP3（下一步第 8 条）。

## 正在等什么

- 审核线程看按它对三组修改的复核做的修改（#FOLLOWUP_PR，链接的一组是 #LINKS_PR）和接续期间的复核留下的 U1（重要，也请 WP3、WP5 看），以及加密记录的 Rust 实现和建议 5 的修改（#SEALED_RUST_PR）。
- WP5：私聊遇到 `USIR_SECURITY_ROTATION_UNFINISHED` 按读不到对方记录处理（交 `Registration::Lost`），自查是 `not_reset`、本机没有在做更换时丢掉按记录做的登记（复查 N1，替身没有登记，这一半只写在约定里）；`wp5-dm.md` 确认之后重写记录的那一句加上原来是 `membership` 的（复查 D1 的小问题，WP5 的 PR）。
- WP5 和项目方确认：已有历史、读不到对方记录的私聊，主公钥已经核对过（`verified`）时照常继续，这个例外留不留（项目方 2026-12-17 的决定写的是先确认对方再发；identity.md、`IdentityCheck::action` 和 wp5-dm.md 现在都留着它）。
- 0B 在 C1 的 `open_link` 加上入口；WP0 把 `tools/testvectors/usir_ref.py` 和 `contracts/events/defs.schema.json` 的服务器名也改成只认小写，并给账号 ID 的样例加上大写服务器名的反例（复核的建议 4，下一步第 7 条）。
- WP3 的 PR 4c（从备份恢复会话密钥、删掉别的备份版本；4b 已在 #352 合并），以及上面第 2 条要它补的方法。
- WP4 线程回来后过一遍停工期间接续的提交（官网、复核的修改、探测测试）。

## 需要的真实凭据

无。

# 0010 密钥存储自己读写账号数据，用 SDK 的密码学；恢复先比对公钥

- 状态：提议
- 日期：2026-12-17（2026-12-19 补充第 13 到 17 条：PR 4c 的密钥备份）
- 提出方：wp3
- 影响的工作包：wp4

## 背景

WP4 的密钥身份用 Matrix 的密钥存储（`m.secret_storage`）恢复（C7 `identity.md` 的“恢复”和“更换密钥的做法”）：种子推导出的口令打开密钥存储，里面是交叉签名的三把私钥、密钥备份的解密密钥和记录密钥（`org.usir.record_key`，C7 `sealed-record.md`）。WP4 要三种东西都能建立和打开它（种子推导出的口令、用户自己定的口令、恢复密钥），要分开的、每一步都能重做的几步，而且换了密钥以后新的秘密只写在新密钥下面。

matrix-sdk 0.20.0 有高层的 `Recovery`（`client.encryption().recovery()`）和底层的 `SecretStorage`、`SecretStore`，都不合用：

- `SecretStorage::open_secret_store` 自己从服务器取一次密钥描述再推导。描述的参数要先检查（服务器可以给一个 40 亿次迭代的描述拖住恢复），可检查和 SDK 的推导之间服务器可以换掉描述：检查时是对的，推导时是坏的。
- `SecretStore::put_secret` 留着秘密在其他密钥下面的密文，只加上新的一份。换了密钥以后，拿着旧口令、又见过更换前那份密文的人仍然打得开新的秘密。
- `SecretStore` 只能由 SDK 建，新的密钥只能是随机的：调用方已经给用户看过的恢复密钥做不成新的密钥存储密钥。WP4 要先给用户看、核对之后再设置，失败了用同一把重做。
- `Recovery` 自己管默认的密钥和密钥备份，一次做完，不能分步。

另外，SDK 现成的恢复交叉签名私钥的方法要么经 `SecretStore`（上面的问题），要么是导入秘密包（`Encryption::import_secrets_bundle`，扫码登录用的）。后者照单全收，不核对这些私钥是不是账号现在的那一套。

更换密钥的第 5 步还要把房间密钥移进新的密钥备份版本、删掉旧版本（C7 的“更换密钥的做法”），恢复以后也要能从备份取回房间密钥。SDK 只能一个房间一个房间地取回（`Backups::download_room_keys_for_room`，本机没有备份密钥时什么也不做、也不报错；一次取回全部的方法不公开）；删版本只有 `Backups::disable_and_delete`，它一个个删当前版本，直到一个不剩。Matrix 的接口不列出一个账号有哪些备份版本。SDK 的加密存储给每个会话只记一个“已备份”的标记，不记是哪个版本的。

## 决定

1. 账号数据自己读写（`core/usir-matrix/src/recovery.rs`）：每次直接问服务器（`Account::fetch_account_data`，不用同步缓存的），写用 `set_account_data_raw`。每份密钥描述只取一次，检查过才交给 SDK 推导。
2. 密码学全用 SDK 的 `SecretStorageKey`：PBKDF2-HMAC-SHA-512、描述里的校验值、AES-CTR 和 HMAC-SHA-256。PBKDF2 在 Tokio 的阻塞线程上算。调用方给的恢复密钥做成新密钥时，先用不带校验值的描述让 SDK 解出密钥，再按 Matrix 规范算校验值（32 个零字节在空名字下加密），最后让 SDK 用带校验值的描述核对一遍；密钥 ID 按 SDK 的做法随机生成。
3. 读的参数（C7，WP4 的 #294）：算法 `m.pbkdf2`，迭代次数是 1 到 1000000 的整数，`bits` 没有或者是 256，盐不超过 256 字节；描述里要有 `iv` 和 `mac`，没有校验值的描述 SDK 什么口令都接受。不满足的描述算没有密钥存储（`RecoveryState::Disabled`），恢复答 `USIR_MATRIX_RECOVERY_PARAMS_REJECTED`，什么也不推导。设置时用 SDK 的 `SecretStorageKey::new_from_passphrase`：500000 次、32 个字符的随机盐，单元测试核对这一点。
4. 每一步都能重做：一个秘密先在新密钥下面加上一份，和旧的并存；然后把新密钥设为默认；最后每个秘密只留新密钥下面的那份，没有秘密再用的密钥描述写成 `{}`。重做时，新的口令或恢复密钥打得开的密钥（默认的，或者秘密的密文里写着的）当作上次建的新密钥再用。新的秘密（新版本的备份密钥、`set_secret`）只写在默认的密钥下面，而且只留这一份。
5. 恢复和读秘密先试默认的密钥，打不开再试秘密的密文里写着的其他密钥：分步更换做到一半（C7 的第 3 步之后、第 4 步之前）时，新口令打开的是还不是默认的新密钥。
6. 恢复先比对：从密钥存储解出三把私钥后，先向服务器查一次自己的身份，用这三把私钥建一个临时的私有身份（`PrivateCrossSigningIdentity::import_secrets_unchecked`），三把公钥都和服务器上现在的一样才导入秘密包，否则答 `USIR_MATRIX_CROSS_SIGNING_MISMATCH`，本机什么也不改。备份密钥只在和服务器现在的备份版本对得上时一起导入；读不出来只让结果变成 `WithoutKeyBackup`。导入之后用恢复的自签名密钥签本机设备。
7. `OwnCrossSigning::has_private_keys` 按同样的比对：本机有三把私钥，而且它们的公钥是服务器上现在的那一套。
8. 账号数据没法列出全部类型，App 自己的秘密的名字记在账号数据 `org.usir.secret_names`（`{"names": [...]}`），换密钥时一起重新加密。名字是 `org.usir.` 加上最多 64 个小写字母、数字、`.` 和 `_`，值是最多 64 KiB 的 UTF-8 文本（Matrix 的秘密是文本）。
9. 分步更换（C7 的第 2、4、5 步）是三个单独的方法（PR 4b）：`add_recovery_key` 在新密钥下给每个秘密加一份，默认的不变；`set_default_recovery_key` 只在新密钥下有现在的默认密钥下每个秘密的一份、而且解得开时，才把它设为默认，否则答 `USIR_MATRIX_RECOVERY_INCOMPLETE`、什么也不改；`remove_other_recovery_keys` 只认打得开默认密钥的秘密，默认密钥下有、解得开的秘密删掉其他密钥下的密文，没有的原样留着。`change_recovery_secret` 就是这三步连着做。删的时候先把没有秘密再用的密钥描述写成 `{}`，再删密文：中途停下，重做时还能从密文里找到这些密钥；先清空描述不丢东西，因为删的那些秘密在默认密钥下都有解得开的一份。
10. `set_secret_under` 写在 recovery 打开的那把密钥下面，默认的或者第 2 步加的那把：第 2 步之后、第 4 步之前，只给新口令看的秘密（C7 的 `org.usir.identity_chain`）这样写。`set_secret` 仍然只认默认的密钥。`cross_signing_master_secret` 只读主密钥的私钥（WP4 签身份声明用），也先比对公钥，对不上答 `USIR_MATRIX_CROSS_SIGNING_MISMATCH`。
11. 重置交叉签名用 SDK 的 `Encryption::reset_cross_signing`，分两步。`start_cross_signing_reset` 生成新密钥、不带认证上传一次：服务器收下（账号还没有交叉签名）就完成；要 Matrix UIA、而且有只含 `org.usir.reauth` 一步的流程时，把 SDK 的句柄和 UIA 会话留在客户端的内存里；别的认证（别家的服务器、OAuth）答 `Unsupported`。`finish_cross_signing_reset` 带上 C3 二次验证的凭据重传（`auth = {type: org.usir.reauth, session, credential, identifier: {type: m.id.user, user}}`），成功之后 SDK 才把新私钥存进本机、签本机设备并上传签名。服务器拒绝凭据（UIA 的回答带着错误）答 `USIR_MATRIX_REAUTH_REFUSED`，句柄留着，同一个 UIA 会话再做一次二次验证就能再试；没有等着的重置答 `USIR_MATRIX_CROSS_SIGNING_RESET_NOT_STARTED`。新私钥存进密钥存储由调用方接着调 `enable_recovery`：它打得开默认密钥时就存在那把下面，App 自己的秘密不动。
12. `discard_outbound_room_keys` 丢弃本机每个房间的外发 Megolm 会话（SDK 的 `Room::discard_room_key`），之后的消息用新会话（C7 的第 6 步）。
13. 从密钥备份取回房间密钥（`restore_room_keys_from_backup`，PR 4c）按房间用 SDK 的 `Backups::download_room_keys_for_room`：它用本机存着的备份密钥和版本取这个房间在那个版本里的会话，经 SDK 的导入存进加密存储，记作已经备份在那个版本里；本机没有的、或者本机只从更晚的位置知道的会话才导入。房间是 `Client::rooms()` 里的每一个（加入的、被邀请的、敲门的和看到离开的），跳过知道不加密的，一个房间一次请求。这是这台设备上一次同步时知道的房间：登录之前就离开的不在里面，上一次同步之后账号才加入的也不在里面。开始之前核对本机的备份密钥：本机记的版本服务器上还有、公钥对得上，通常就是当前版本（当前版本里没有密钥时也认更早的版本，见第 17 条）；没有备份答 `M_NOT_FOUND`，没有密钥、本机的版本服务器上已经没了，或者本机的是更早的版本而当前版本里有密钥，答新的 `USIR_MATRIX_BACKUP_KEY_MISSING`（Conflict）。接着要求本机完成过同步（有 SDK 存的同步令牌，SDK 把令牌和那次同步的房间在同一次保存里写进存储），否则答新的 `USIR_MATRIX_NOT_SYNCED`（Conflict）：没同步过时 `Client::rooms()` 是空的，答 0 和“本机都有了”分不出来。这几种情况都什么也不取。取回的个数从 SDK 的 `room_keys_for_room_stream` 数：下载之前订阅，SDK 在下载返回之前就把这次导入的会话发到这个通道上。带历史的邀请在建包之前也下载这个房间的备份、发到同一个通道上，所以每个房间的下载拿着客户端的 `history_lock`（带历史的邀请也拿着它），数到的只是这一次的。这样带历史的邀请最多等一个房间的下载（请求超时是 30 秒），取回也要等正在做的一次邀请做完，包括它往回翻页（WP6 留意）。
14. 从密钥备份导入的会话不算“见过被用到”（ADR 0009）：加密存储（`core/usir-matrix/src/stores.rs`）的 `save_inbound_group_sessions` 收到带备份版本的会话时一个也不记。从密钥包导入过的会话再从备份得到更早的位置时，SDK 合并两份：本机那份的发送方数据比备份那份可信时，留着本机那份的数据（包的转发者数据也在内），只换上备份的棘轮；两份一样可信时（包和备份导入的会话都从默认的发送方数据开始），备份那份直接换掉它。前一种情况合并出的会话看上去还是从包里来的，不加这一道就会被记成现在用过，下一次带历史的邀请就交出去。
15. 删掉别的备份版本（`delete_other_key_backups`）靠 Synapse 的编号：每个账号的版本按 1、2、3 编号，新版本是这个账号用过的最大号加 1（删掉的也算），号不重用；按号读删掉的或者没有的版本答 404 `M_NOT_FOUND`。所以先核对本机持有当前版本的密钥（只认当前版本：留下的要是这台设备往里备份的那个；没有备份答 `M_NOT_FOUND`，没有这把密钥答 `USIR_MATRIX_BACKUP_KEY_MISSING`），再等上传（第 16 条），然后从当前版本的号减 1 往下到 1，逐个按号读版本信息（`GET /room_keys/version/{n}`），读得到就删（`DELETE`），删的时候答 404 也算删掉了；中间的空号跳过去（删到一半中断就会留下空号，因为是从大到小删）。开始时的当前版本不删，比它大的号也不碰。当前版本的号不是这种写法（1 到 1000、不带符号和前导零的十进制数）时答 `Unsupported`，什么也不删：别家服务器的版本，或者一次要发上千个请求。这个回答在等完上传之后才给，调用方也就知道上传已经完成了。
16. 删之前等这台设备传完。`reset_key_backup` 用 SDK 的 `Backups::create`，它清掉本机每个会话的“已备份”标记，SDK 在之后每次同步完在后台把它们传进新版本，刚取回的也在内，App 重启后接着传。`delete_other_key_backups` 先等 SDK 的启动任务（刚恢复会话时它也许还没接着上传），再数本机的会话是不是都在当前版本里了（加密存储的 `inbound_group_session_counts`），不全就让 SDK 传一轮（`Backups::wait_for_steady_state`）再数，最多三轮。“已备份”的标记不记版本（SQLite 的存储里只是一个布尔值），所以 `recover` 恢复的备份版本和本机原来备份的版本不同时，先把本机每个会话记成没备份（`reset_backup_state`；SDK 的 `import_secrets_bundle` 只存密钥和版本，不清标记）：否则本机传进旧版本的会话会被当成已经在新版本里，旧版本一删，只在它里面的会话就哪里都没有了。清标记之前先等 SDK 的启动任务，再让正在进行的一轮上传结束（`wait_for_steady_state`，结果不管）：旧版本还是当前版本时服务器收下的请求，回答要是在清标记之后才到，SDK 会把那一批又记成已备份，这些会话就再也传不进新版本。旧版本这时已经不是当前版本，之后的请求服务器都拒收，所以等这一轮就够了。上传出错答 `Network`（`USIR_CLIENT_NETWORK`；SDK 不给原因，也可能是服务器拒收或者存储出错）；本机持有当前版本的密钥、SDK 却不往里传时答新的 `USIR_MATRIX_BACKUP_UPLOAD_STOPPED`（Conflict，见第 17 条）；三轮之后还不全答 `Internal`；都什么也不删。所以第 5 步按 `restore_room_keys_from_backup`、`reset_key_backup`、`delete_other_key_backups` 的顺序做完时（C7 `identity.md`，形状和 WP4 对过），这台设备的会话都在新版本里了。等待可能和上传一样久：SDK 一个请求传 100 个会话，请求之间隔 100 毫秒。请求都不重试：失败就停下，取回的、传了的、删掉的都留着。
17. SDK 停传和第 5 步的重做（PR 4c 审阅之后补的）。SDK 在内存里记着往哪个版本传；服务器只收当前版本，传给别的版本答 403 `M_WRONG_ROOM_KEYS_VERSION`（版本删掉了答 404），SDK 收到就停传、把每个会话记成没备份，不看失败的是哪个版本的请求。停传以后只有两种办法让它接着传：重开客户端（SDK 启动时用本机存的密钥和版本接着传），或者再调一次 `import_secrets_bundle`（`recover` 里调，SDK 发现没在传就用本机存的密钥接着传）。会停传的有两种情形：一是这台设备正往旧版本传，`recover` 恢复了别的设备新建的版本（SDK 在内存里还用旧版本，下一次上传就被拒；`recover` 清标记之前等的那一轮里有会话要传时，被拒就发生在 `recover` 里，接着的导入就让 SDK 往恢复的版本传，没有要传的就要等到下一次上传）；二是 `reset_key_backup` 时一个旧版本的上传请求在新版本建好之后才到服务器，SDK 收到 403 时已经换上了新版本，结果连新版本一起停传。删除这时答 `USIR_MATRIX_BACKUP_UPLOAD_STOPPED`：再 `recover` 一次（当前的口令或者恢复密钥）或者重开客户端，再删就行。第二种情形 `reset_key_backup` 尽量避开：先等 SDK 的启动任务（否则启动任务可能在新版本之后又换回旧版本），SDK 在备份时先让旧版本的上传赶上（`wait_for_steady_state`，结果不管：正在进行的一轮结束；没有在进行的，它自己开始一轮，把还没传进旧版本的传完，可能和这些会话的上传一样久，刚同步过时很少，新建了版本又失败、马上重做时是全部；SDK 的上传状态看不出有没有请求在路上，所以没法只在有一轮正在进行时才等），然后才新建版本；剩下的只是正好那时结束的一次同步又开始一轮上传，它的请求又正好在新版本建好之后才到服务器。重做：`POST /room_keys/version` 到了服务器、回答却丢了时，`Backups::create` 在改动本机之前就失败了，服务器上的当前版本是谁也没有密钥的那个，本机还持有上一个版本的密钥。所以取回不只认当前版本，也认本机持有、服务器还留着的更早的版本（取回只添加会话），只要当前版本里没有密钥（`GET /room_keys/version` 答的 `count` 是 0）：丢了回答的那个版本谁也没有密钥，没人往里传，是空的。第 5 步按原来的顺序重做时，取回从本机持有的版本取，删除答 `USIR_MATRIX_BACKUP_KEY_MISSING`（删除只认当前版本），再做一次 `reset_key_backup` 就有了本机持有的新版本，删除把丢了回答的那个和旧版本一起删掉。`recover` 在这里帮不上忙：密钥存储里是旧版本的密钥，当前版本不是它，`recover` 只答 `WithoutKeyBackup`。当前版本里有密钥时（别的设备重置以后往里传过，这台设备之后没有 `recover`），从更早的版本取回就漏读了它们，调用方看不出来，第 5 步接着把没读过的当前版本删掉（PR 4c 复核意见 K1）。所以这时取回也答 `USIR_MATRIX_BACKUP_KEY_MISSING`、什么也不取，调用方先 `recover`：别的设备重置时把新版本的密钥存进了密钥存储，恢复以后取回读的就是当前版本。这样取回成功时，读的不是当前版本，就是当前版本里什么也没有时更早的那个。`recover` 答 `WithoutKeyBackup` 时，密钥存储里没有当前版本的密钥，比如建它的那次 `reset_key_backup` 新建了版本、存密钥的时候失败了，又没有重做：只有建它的设备读得了这个版本，那台设备重做一次重置就把新的密钥存进去；别的设备读不了它，当前版本里有密钥时取回也不认更早的版本。

## 理由

- 检查和推导用同一份描述，才挡得住服务器中途换描述。
- 只留一份密文是 C7 的要求（“新的秘密只写在新口令的密钥下面”）：更换密钥是给“种子可能已经泄露”用的。
- 导入秘密包不核对，比对公钥是唯一的一道检查。服务器能写账号数据，可以塞来另一个账号的密钥存储，或者以前那套身份的。
- 密码学用 SDK 的，不自己实现 AES、HMAC 和 PBKDF2。
- 分步的三个方法各自可以重做，中间夹着别的步骤（C3 的 `rotateKey`、重置交叉签名、发布身份声明），所以不能只有一个一次做完的 `change_recovery_secret`。第 4 步的检查不解默认密钥下的密文，只看新密钥下有没有、解不解得开：调用方这时手里只有新口令。
- 重置分两步，是因为中间要用户做二次验证，可能要几分钟，C2 的方法不能挂着等。新私钥只在内存里，提交之前不落盘：App 停了就从 `start` 重来，代价只是再做一次二次验证，服务器和本机都不会只改了一半。
- 新私钥存进密钥存储不放进 `finish`：重置有两种用法，更换密钥时存在默认密钥下，丢了口令时从头建一个新的密钥存储，`enable_recovery` 两种都对；`finish` 只管上传，失败和重做的规则简单。
- 按房间下载、用 SDK 的导入：导入时 SDK 解密、核对、按位置合并、记下备份版本，和收到房间密钥走同一条路（第 2 条：密码学用 SDK 的）。一次取回全部（`GET /room_keys/keys`）的方法 SDK 不公开，自己写就要自己解密、导入，回答里还是账号全部的会话，同步过的房间之外的也要先下载。
- 先核对密钥：SDK 没有密钥时下载什么也不做、也不报错，调用方会以为取回了。删的时候也核对，留下的才是这台设备往里备份的版本：别的设备或者服务器在这之间新建了版本时，这台设备不删掉它自己的那个。
- 按号去问，不在本机记下建过哪些版本：别的设备建的、App 重装之前建的，本机都不知道。号是 Synapse 的做法，不是 Matrix 规范，所以只认它的写法，别家服务器的版本不删。
- 先读再删：读删过的版本答 404，重做时只发读的请求。Synapse 对删过的版本再 `DELETE` 也答 200，每次都要拿这个账号备份的写锁，上传要等它。
- 删之前等上传：先有新的一份，再删旧的。新版本建好以后，密钥存储里只有新版本的备份密钥（第 4 条），恢复也只认当前版本（第 6 条），旧版本别的设备反正用不上了；等上传是为了 `delete_other_key_backups` 返回之后，丢了这台设备也不丢它的会话，WP4 的更换密钥说明就是这样写的。SDK 的 `wait_for_steady_state` 只等一轮上传，正赶上上一轮刚结束时会立刻返回，所以每轮之后再数一遍。
- 先要求完成过同步：第 5 步接着就重置、删除，取回时漏掉的会话随旧版本删掉；这时答 0 比答一个错误危险得多。只能查“同步过”，查不了“刚同步过”，所以说明要求调用方取回之前同步一次。
- 取回也认更早的版本：它只添加会话、不改服务器；只认当前版本的话，重置的回答丢了以后第 5 步按顺序重做会卡在取回上，调用方得自己知道这时要跳过取回。只在当前版本里没有密钥的时候：这时有当前版本的密钥也读不到什么，读更早的版本不比先 `recover` 差；当前版本里有密钥时读更早的版本，漏掉的正是第 5 步接着要删的，调用方又看不出来。删除仍然只认当前版本。
- `recover` 换了版本就清掉“已备份”的标记：标记不记版本，也没有别的办法知道一个会话传进了哪个版本；清掉以后最坏是多传一遍。
- 停传答一个错误码，不在删除里自己让 SDK 接着传：接着传要再导入一次秘密包（交叉签名私钥和备份密钥），那是 `recover` 做的事，调用方手里有口令，再 `recover` 一次就行。
- 考虑过而没有选的做法：
  - 用 SDK 的 `SecretStore`、只在打开前检查一次描述：挡不住检查和推导之间的替换，换密钥时也删不掉旧密文。
  - 用 SDK 的 `Recovery`：一次做完、自己生成密钥，没法分步，也没法用调用方已有的恢复密钥。
  - 给 matrix-sdk-crypto 打补丁：理由同 ADR 0008，每次升级都要带着补丁。
  - 用 SDK 的 `Recovery::reset_identity` 重置：它接着自己新建密钥存储和密钥备份，不能分步，也不保留 App 自己的秘密。
  - 让 `set_secret` 也写在非默认的密钥下：第 4 步之后误用旧口令，秘密就回到旧密钥下面，还删了默认密钥下的那份。
  - 一次 `GET /room_keys/keys` 取回全部再导入：见上。
  - 用 SDK 的 `Backups::disable_and_delete` 删旧版本：它一个个删当前版本直到一个不剩，新版本也删掉。
  - 不读、直接按号 `DELETE`：重做时每个号都写一次（见上）。
  - 删的时候不等上传：返回时会话可能还只在这台设备上，App 也不知道什么时候传完。
  - 取回时也取登录之前就离开的房间（审阅意见 8）：`download_room_keys_for_room` 不要求本机知道这个房间，先 `GET /room_keys/keys?version=` 一次拿到全部房间 ID，再逐个房间下载，就能把全部会话移进新版本，代价是多下载一遍整个备份（要按每一页都很大来算），解密和导入还是 SDK 做。计划和 WP4 的更换密钥说明都接受了这些会话随旧版本删掉，所以不做（合并 #371 时 WP3 定的）；以后要改的话 C2 的说明和 WP4 的那句话一起改。
  - `reset_key_backup` 拿着客户端的同步锁新建版本：挡得住同步引起的那一轮上传，可是正在长轮询的一次同步要等到它结束，最长是同步的超时。
  - 删除里自己用本机的交叉签名私钥和备份密钥再导入一次秘密包，让 SDK 接着传：见上。
  - 当前版本里有密钥、本机只有更早版本的密钥时，取回照样从更早的版本取，然后再答 `USIR_MATRIX_BACKUP_KEY_MISSING`：`recover` 以后再取一次，两个版本都读到了，更早版本里有、当前版本里缺的会话也留得住；`recover` 答 `WithoutKeyBackup`、当前版本读不了时，至少更早版本的已经取回了。没有选：别的密钥错误都什么也不取，调用方碰到这个错误就得知道它之前做没做事；只在当前版本缺了更早版本里的会话时才有差别（建它的设备取回时不知道那些房间，或者没先取回）。合并 #371 时 WP3 定下不这样做。

## 影响

- WP4：按 C2（`core/usir-types/src/crypto.rs`）调用 `enable_recovery`、`recover`、`change_recovery_secret`、`reset_key_backup`、`secret`、`set_secret`，每一步失败后可以用同样的参数重做。更换密钥用分步的 `add_recovery_key`、`set_default_recovery_key`、`remove_other_recovery_keys`，加上 `set_secret_under`、`cross_signing_master_secret`、`start_cross_signing_reset` 和 `finish_cross_signing_reset`、`discard_outbound_room_keys`（PR 4b，形状 WP4 看过）。第 5 步的密钥备份按 `restore_room_keys_from_backup`、`reset_key_backup`、`delete_other_key_backups` 的顺序调用（PR 4c），三小步分别记下做到了哪一步：
  - 取回之前同步一次，第 3 步之后完成的那种（账号的其他设备都登出了，不会再加入房间）：从没同步过答 `USIR_MATRIX_NOT_SYNCED`，上一次同步之后加入的房间不在取回的范围里。
  - 没有备份时两个都答 `M_NOT_FOUND`。`USIR_MATRIX_BACKUP_KEY_MISSING`：取回时是本机没有服务器还留着的版本的密钥，或者只有更早版本的、而当前版本里有密钥（别的设备重置以后往里传过）；删除时是本机没有当前版本的密钥。取回答这个码就先 `recover`（新设备也是），再取回；`recover` 答 `WithoutKeyBackup` 时密钥存储里没有当前版本的密钥（第 17 条），只有建它的设备读得了：第 5 步里那台设备已经登出，接着做会删掉当前版本和更早版本里这台设备没有的会话，接着做还是停下由 WP4 定。`reset_key_backup` 失败了（也包括回答丢了，那时服务器上可能已经有一个谁也没有密钥的版本）就重做它，从取回开始按原来的顺序重做也行（丢了回答的那个版本是空的，取回认本机持有的更早版本）；第 5 步里删除答这个码，就是重置还没有成功，再做一次重置（`recover` 帮不上忙，见第 17 条）。
  - `reset_key_backup` 成功以后，重启了也只接着做 `delete_other_key_backups`（它等重启以后接着进行的上传），不要再重置：再重置又是一个新版本，又要从头传一遍。
  - 删除答 `USIR_CLIENT_NETWORK` 就重做；答 `USIR_MATRIX_BACKUP_UPLOAD_STOPPED` 就先用新口令 `recover` 一次再删。删除可能和上传一样久；答 `Unsupported` 时上传已经完成，只是旧版本删不掉。
- 调试构建里 PBKDF2 推导一次要 8 秒（matrix-sdk-crypto 里的泛型代码没有优化）。`core/Cargo.toml` 让 sha2、hmac、pbkdf2 在调试构建里也优化，降到 2 秒；一致性测试大多用恢复密钥。
- 恢复以后不自动从密钥备份取回房间密钥（客户端没有设下载策略，SDK 默认手动）：要取回时调 `restore_room_keys_from_backup`；收到解不开的消息时自动去取，和存档一起做。
- 移得过去的只是这台设备同步过的房间的会话：它登录之前就离开的房间不在 `Client::rooms()` 里，那些会话随旧版本删掉（WP4 在更换密钥的说明里写了这一点；另一种做法见“考虑过而没有选的做法”）。从 `reset_key_backup` 到 `delete_other_key_backups` 返回之间丢了这台设备，还没传进新版本的会话别的设备取不回（WP4 的威胁模型草稿记作 R15）。当前版本超过 1000 时删不了别的版本，答 `Unsupported`。`reset_key_backup` 只是把第 17 条的第二种停传缩小到一次正好结束的同步，没有完全排除；排除不了时删除答 `USIR_MATRIX_BACKUP_UPLOAD_STOPPED`，什么也不丢。密钥存储里没有当前版本的密钥时（第 17 条：建它的那次重置存密钥失败、没有重做），别的设备读不了当前版本，当前版本里有密钥时持有更早版本密钥的设备取回也被拒。
- 读的迭代次数上限是 1000000：以后设置时的次数要提高到上限以上，先发布放宽上限的 App（C7）。
- 假实现（`core/usir-testkit/src/matrix/secrets.rs`）照搬这些步骤和账号数据的样子，密码学是假的。一致性测试在两边都直接读改账号数据（`MatrixHarness::account_data`、`put_account_data`），所以两边要一致。
- 验证：一致性测试 `secret_storage_needs_the_app_parameters`（改坏参数，包括 40 亿次迭代：要是先推导了，这条测试在真服务器上会卡住）、`interrupted_changes_can_be_run_again`（两种中断的状态）、`recovery_refuses_keys_of_another_identity`（抄来另一个账号的密钥存储）等 10 个，在假实现和本地 Synapse 上都跑。PR 4b 加了 `recovery_keys_change_in_steps`（每一步重做、第 4 步缺秘密时拒绝、只在新密钥下的秘密）、`the_master_key_comes_from_secret_storage`、`cross_signing_resets_after_a_second_verification`（拒绝凭据后再试、另一台设备的 `has_private_keys` 和 `device_signed` 变成 false、密钥存储里的旧私钥对不上、`enable_recovery` 存新的）、`first_cross_signing_keys_need_no_verification`（再 `start` 一次换掉等着的密钥，旧会话的凭据不算）、`outbound_room_keys_can_be_discarded`。去掉第 4 步的检查或者让丢弃什么也不做，对应的测试在 Synapse 上就失败。PR 4c 加了 `room_keys_come_back_from_the_key_backup`（另一台设备恢复后、同步之前取回答 `USIR_MATRIX_NOT_SYNCED`；同步之后取回之前读不出、之后读得出；看到账号离开的房间也取回，登录之前就离开的不取回；再取一次是 0）、`room_keys_move_to_a_new_key_backup_version`（先模拟一次丢了回答的重置，按原来的顺序重做：取回从本机持有的版本取，删除答缺密钥，再重置；三个调用中间不同步，删完新版本里就有全部会话，旧版本和丢了回答的那个都没了；取回和删除各重做一次；第三台设备只靠新版本读出旧消息）、`key_backup_restores_need_the_current_key`（没有备份、没有密钥；取回认服务器还留着的更早版本（当前版本是空的）、删掉以后才答缺密钥，删除只认当前版本；只有一个版本时不删它；有密钥也要先同步）、`restores_take_an_earlier_version_only_while_the_current_one_is_empty`（复核意见 K1：别的设备重置、往新版本传过以后，持有更早版本密钥的设备取回答缺密钥、什么也不取，`recover` 以后从当前版本取回；丢了回答的空版本是当前版本时，持有它前一个版本密钥的设备从那个版本取回全部会话）、`key_backup_deletions_need_this_devices_upload`（往旧版本传的设备恢复了新版本的密钥：删除答 `USIR_MATRIX_BACKUP_UPLOAD_STOPPED`、什么也不删，再恢复一次后删掉，第三台设备只靠新版本读出它的消息）、`other_key_backups_go_past_gaps`（四个版本、第 2 个先删掉，删完只剩第 4 个）、`restores_take_earlier_message_indexes`（本机只从第二条消息知道的会话，取回时换成从第一条开始的那份、算一个）、`restored_room_keys_count_as_unseen`（取回的会话，带历史的邀请不交出），假实现的单独测试 `key_backup_deletions_stop_above_a_thousand_versions`、`failed_key_backup_uploads_delete_nothing`、`restored_room_keys_count_as_backed_up`（取回的会话算已备份：接着删除时不用上传，让下一次上传失败也删得掉），以及单元测试 `sessions_from_the_key_backup_are_not_seen_used`、`key_backup_versions_are_counted_from_one`。故意改坏代码复核过，对应的测试在 Synapse 上就失败：连当前版本一起删、删之前不核对密钥、删之前不等上传、从备份导入的会话记成用过（第一批）；没同步就取回、取回跳过离开了的房间、删除碰到空号就停或者只删一个版本、`recover` 换了版本不清已备份的标记、取回只认当前版本（审阅之后）；取回认更早的版本时不看当前版本里有没有密钥（复核之后，`restores_take_an_earlier_version_only_while_the_current_one_is_empty` 在两边都失败）。假实现上取回不记已备份、从更早的版本取回时读的是当前版本，对应的新测试也失败。
- 开发服务器上的二次验证走 fakes 的 Google 替身：测试账号经它注册（`usir_testkit::devlogin::DevServer::google_login`），二次验证用 method google（`google_reauth`）。服务器按客户端地址限制 Google 登录和二次验证，所以只有重置的两个测试用这种账号。
- 升级 SDK 时逐项核对：`SecretStorageKey::from_account_data` 在描述没有校验值时仍然不核对、它的错误种类（错误码按它分）、`new_from_passphrase` 的参数（单元测试 `the_sdk_sets_passphrase_keys_up_with_the_app_parameters`）、恢复密钥的写法（单元测试 `the_fake_writes_recovery_keys_like_the_sdk`）、`import_secrets_bundle` 仍然在导入备份密钥后接着备份、`import_secrets_unchecked` 仍然按给的私钥算出公钥，以及 `Backups::create` 仍然新建一个版本并开始备份；重置交叉签名：`reset_cross_signing` 在服务器不要认证时直接提交（返回 `None`），`CrossSigningResetHandle::auth` 在 UIA 的回答带着错误时立刻返回（不带错误时它每 0.5 秒重试、最长 2 分钟），失败时句柄里的新密钥还在，`AuthData::new` 对不认识的类型给自定义的认证数据；`Room::discard_room_key` 仍然让下一条消息换新会话；密钥备份（PR 4c）：`download_room_keys_for_room` 仍然用本机存的备份密钥和版本、没有密钥时什么也不做，导入时带着备份版本，返回之前把结果发到 `room_keys_for_room_stream` 的通道上（容量 100），一次取回全部仍然不公开；从密钥包导入的会话仍然不带备份版本存，合并时仍然留着旧会话的转发者数据；带历史的邀请仍然在建包之前下载这个房间的备份；`Backups::create` 仍然先清掉每个会话的已备份标记（`disable_backup`）；`wait_for_steady_state` 仍然自己开始一轮上传、等它传完，`inbound_group_session_counts` 和 SDK 挑要上传的会话仍然一致（SQLite 的存储不看版本，“已备份”的标记不记版本，`import_secrets_bundle` 不清它）；`Backups::create` 和上传任务仍然各拿各的锁、不互相挡，上传答 403 或 404 时 SDK 仍然不看是哪个版本就停传（`handle_deleted_backup_version`），停传以后仍然只在启动时、或者 `import_secrets_bundle` 发现没在传时用本机存的密钥接着传；`Encryption::wait_for_e2ee_initialization_tasks` 仍然公开（它把启动任务的句柄取走再等：等的时候被取消的调用，之后的调用就不再等，启动任务可能还没做完）；上传请求的回答到了才把那一批记成已备份，清标记不管还在等回答的那一批（`recover` 清标记之前先等这一轮）；SDK 仍然把同步令牌和那次同步的房间一起存；`download_room_keys_for_room` 仍然不要求本机知道这个房间（审阅意见 8 的做法靠它）。0.20.1（2026-12-22 升级）对照源码核对过，这些都没变；它修的 RUSTSEC-2026-0702（输入恢复密钥时一把私钥都没导入也把服务器给的身份标成已核对）在 `import_cross_signing_keys` 里，`recover` 走的是 `import_secrets_bundle`，导入之前先核对三把私钥都在、和服务器上现在的公钥一致。升级 Synapse 时核对：备份的版本号仍然从 1 编号、不重用，按号读删掉的版本仍然答 404，当前版本仍然是没删掉的最大号（`synapse/storage/databases/main/e2e_room_keys.py`）；往不是当前的版本上传仍然答 403 `M_WRONG_ROOM_KEYS_VERSION`（`synapse/handlers/e2e_room_keys.py`）；`GET /room_keys/version` 答的 `count` 仍然是这个版本里的密钥个数（`count_e2e_room_keys`，取回认更早的版本靠它）；按号读离开了的房间里自己加入时的事件仍然读得到（测试靠它）。

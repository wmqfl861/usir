# 0010 密钥存储自己读写账号数据，用 SDK 的密码学；恢复先比对公钥

- 状态：提议
- 日期：2026-12-17（2026-12-19 补充第 13 到 17 条：PR 4c 的密钥备份；2026-12-22 更换密钥的部分移到 [0015](0015-key-rotation.md)，它取代第 9、11、15 条，第 10、16、17 条跟着改；2026-12-23 按 #603 的安全评审改第 16、17 条，加第 18 条，#899 加第 19 条，#1515 加第 20 条，2026-12-30 加第 21 条）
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

更换密钥的第 5 步还要把房间密钥移进新的密钥备份版本、删掉旧版本（C7 的“更换密钥的做法”，见 0015），恢复以后也要能从备份取回房间密钥。SDK 只能一个房间一个房间地取回（`Backups::download_room_keys_for_room`，本机没有备份密钥时什么也不做、也不报错；一次取回全部的方法不公开）；删版本只有 `Backups::disable_and_delete`，它一个个删当前版本，直到一个不剩。Matrix 的接口不列出一个账号有哪些备份版本。SDK 的加密存储给每个会话只记一个“已备份”的标记，不记是哪个版本的。

## 决定

1. 账号数据自己读写（`core/usir-matrix/src/recovery.rs`）：每次直接问服务器（`Account::fetch_account_data`，不用同步缓存的），写用 `set_account_data_raw`。每份密钥描述只取一次，检查过才交给 SDK 推导。
2. 密码学全用 SDK 的 `SecretStorageKey`：PBKDF2-HMAC-SHA-512、描述里的校验值、AES-CTR 和 HMAC-SHA-256。PBKDF2 在 Tokio 的阻塞线程上算。调用方给的恢复密钥做成新密钥时，先用不带校验值的描述让 SDK 解出密钥，再按 Matrix 规范算校验值（32 个零字节在空名字下加密），最后让 SDK 用带校验值的描述核对一遍；密钥 ID 按 SDK 的做法随机生成。从口令推导一次有意做得很慢，而设恢复密码、重新设置加密这样的事要接连打开好几次，所以 `enable_recovery` 和 `create_default_recovery_key` 把推导出来的密钥交给调用方（`RecoveryKey`），后面几步直接拿它打开。可能新做一把密钥的那几步例外，仍然给口令：从现成的密钥做出来的，描述里没有口令的参数，口令打不开它。
3. 读的参数（C7，WP4 的 #294）：算法 `m.pbkdf2`，迭代次数是 1 到 1000000 的整数，`bits` 没有或者是 256，盐不超过 256 字节；描述里要有 `iv` 和 `mac`，没有校验值的描述 SDK 什么口令都接受。不满足的描述算没有密钥存储（`RecoveryState::Disabled`），恢复答 `USIR_MATRIX_RECOVERY_PARAMS_REJECTED`，什么也不推导。设置时用 SDK 的 `SecretStorageKey::new_from_passphrase`：500000 次、32 个字符的随机盐，单元测试核对这一点。
4. 平时换恢复密码或者恢复密钥（`change_recovery_secret`）的每一步都能重做：一个秘密先在新密钥下面加上一份，和旧的并存；然后把新密钥设为默认；最后每个秘密只留新密钥下面的那份，没有秘密再用的密钥描述写成 `{}`。重做时，新的口令或恢复密钥打得开的密钥（默认的，或者秘密的密文里写着的）当作上次建的新密钥再用。新的秘密（新版本的备份密钥、`set_secret`）只写在默认的密钥下面，而且只留这一份。密钥身份更换种子时不这样做，旧值一个也不写到新密钥下面，见 0015。
5. 恢复和读秘密先试默认的密钥，打不开再试秘密的密文里写着的其他密钥：更换做到一半（C7 的第 3 步之后、第 4 步之前）时，新口令打开的是还不是默认的新密钥。
6. 恢复先比对：从密钥存储解出三把私钥后，先向服务器查一次自己的身份，用这三把私钥建一个临时的私有身份（`PrivateCrossSigningIdentity::import_secrets_unchecked`），三把公钥都和服务器上现在的一样才导入秘密包，否则答 `USIR_MATRIX_CROSS_SIGNING_MISMATCH`，本机什么也不改。备份密钥只在和服务器现在的备份版本对得上时一起导入；读不出来只让结果变成 `WithoutKeyBackup`。导入之后用恢复的自签名密钥签本机设备。
7. `OwnCrossSigning::has_private_keys` 按同样的比对：本机有三把私钥，而且它们的公钥是服务器上现在的那一套。
8. 账号数据没法列出全部类型，App 自己的秘密的名字记在账号数据 `org.usir.secret_names`（`{"names": [...]}`），换密钥时一起重新加密。名字是 `org.usir.` 加上最多 64 个小写字母、数字、`.` 和 `_`，值是最多 64 KiB 的 UTF-8 文本（Matrix 的秘密是文本）。
9. （由 0015 取代。原来分步更换用 `add_recovery_key`、`set_secret_under` 和 `remove_other_recovery_keys`，每个旧值都先在新密钥下面加一份；#422 的评审定下旧值不写到新密钥下面以后，这三个方法去掉了。）`change_recovery_secret` 把第 4 条的几步连着做，改默认之前先核对新密钥下有现在的默认密钥下每个秘密的一份、而且解得开。删的时候先把没有秘密再用的密钥描述写成 `{}`，再删密文：中途停下，重做时还能从密文里找到这些密钥；先清空描述不丢东西，因为删的那些秘密在默认密钥下都有解得开的一份。
10. `set_secret` 只认默认的密钥。`cross_signing_master_secret` 只读主密钥的私钥（WP4 签身份声明用），也先比对公钥，对不上答 `USIR_MATRIX_CROSS_SIGNING_MISMATCH`。
11. （由 0015 取代：重置交叉签名不再用 SDK 的 `Encryption::reset_cross_signing`。）
12. `discard_outbound_room_keys` 丢弃本机每个房间的外发 Megolm 会话（SDK 的 `Room::discard_room_key`），之后的消息用新会话（C7 的 5.2）。
13. 从密钥备份取回房间密钥（`restore_room_keys_from_backup`，PR 4c）按房间用 SDK 的 `Backups::download_room_keys_for_room`：它用本机存着的备份密钥和版本取这个房间在那个版本里的会话，经 SDK 的导入存进加密存储，记作已经备份在那个版本里；本机没有的、或者本机只从更晚的位置知道的会话才导入。房间是 `Client::rooms()` 里的每一个（加入的、被邀请的、敲门的和看到离开的），跳过知道不加密的，一个房间一次请求。这是这台设备上一次同步时知道的房间：登录之前就离开的不在里面，上一次同步之后账号才加入的也不在里面。开始之前核对本机的备份密钥：本机记的版本服务器上还有、公钥对得上，通常就是当前版本（当前版本里没有密钥时也认更早的版本，见第 17 条）；没有备份答 `M_NOT_FOUND`，没有密钥、本机的版本服务器上已经没了，或者本机的是更早的版本而当前版本里有密钥，答新的 `USIR_MATRIX_BACKUP_KEY_MISSING`（Conflict）。接着要求本机完成过同步（有 SDK 存的同步令牌，SDK 把令牌和那次同步的房间在同一次保存里写进存储），否则答新的 `USIR_MATRIX_NOT_SYNCED`（Conflict）：没同步过时 `Client::rooms()` 是空的，答 0 和“本机都有了”分不出来。这几种情况都什么也不取。取回的个数从 SDK 的 `room_keys_for_room_stream` 数：下载之前订阅，SDK 在下载返回之前就把这次导入的会话发到这个通道上。带历史的邀请在建包之前也下载这个房间的备份、发到同一个通道上，所以每个房间的下载拿着客户端的 `history_lock`（带历史的邀请也拿着它），数到的只是这一次的。这样带历史的邀请最多等一个房间的下载（请求超时是 30 秒），取回也要等正在做的一次邀请做完，包括它往回翻页（WP6 留意）。
14. 从密钥备份导入的会话不算“见过被用到”（ADR 0009）：加密存储（`core/usir-matrix/src/stores.rs`）的 `save_inbound_group_sessions` 收到带备份版本的会话时一个也不记。从密钥包导入过的会话再从备份得到更早的位置时，SDK 合并两份：本机那份的发送方数据比备份那份可信时，留着本机那份的数据（包的转发者数据也在内），只换上备份的棘轮；两份一样可信时（包和备份导入的会话都从默认的发送方数据开始），备份那份直接换掉它。前一种情况合并出的会话看上去还是从包里来的，不加这一道就会被记成现在用过，下一次带历史的邀请就交出去。
15. （由 0015 取代：`delete_other_key_backups` 按 Synapse 的编号一个个去找别的版本，连没有取回过的也删；现在只删更换密钥时取回来的那几个，这个方法去掉了。）
16. 更换密钥收尾删旧版本之前（`finish_key_rotation`，见 0015），等这台设备把会话都传进当前版本。`reset_key_backup` 用 SDK 的 `Backups::create`，它清掉本机每个会话的“已备份”标记，SDK 在之后每次同步完在后台把它们传进新版本，App 重启后接着传。收尾先等 SDK 的启动任务（刚恢复会话时它也许还没接着上传），再数本机的会话是不是都在当前版本里了（加密存储的 `inbound_group_session_counts`），不全就让 SDK 传一轮（`Backups::wait_for_steady_state`）再数，最多三轮。“已备份”的标记不记版本（SQLite 的存储里只是一个布尔值），所以 `recover` 恢复的备份版本和本机原来备份的版本不同时，先让 SDK 忘掉原来的版本、把本机每个会话记成没备份（`disable_backup`，见第 17 条；SDK 的 `import_secrets_bundle` 只存密钥和版本，不清标记）：否则本机传进旧版本的会话会被当成已经在新版本里，旧版本一删，只在它里面的会话就哪里都没有了。清标记之前先等 SDK 的启动任务，再让正在进行的一轮上传结束（`wait_for_steady_state`，结果不管）：旧版本还是当前版本时服务器收下的请求，回答要是在清标记之后才到，SDK 会把那一批又记成已备份，这些会话就再也传不进新版本。旧版本这时已经不是当前版本，之后的请求服务器都拒收，所以等这一轮就够了。上传出错答 `Network`（`USIR_CLIENT_NETWORK`；SDK 不给原因，也可能是服务器拒收或者存储出错）；本机持有当前版本的密钥、SDK 却不往里传时答 `USIR_MATRIX_BACKUP_UPLOAD_STOPPED`（Conflict，见第 17 条）；三轮之后还不全答 `Internal`；都什么也不删。等待可能和上传一样久：SDK 一个请求传 100 个会话，请求之间隔 100 毫秒。请求都不重试：失败就停下，取回的、传了的都留着。
17. SDK 停传，和取回认哪个版本（PR 4c 审阅之后补的）。SDK 在内存里记着往哪个版本传；服务器只收当前版本，传给别的版本答 403 `M_WRONG_ROOM_KEYS_VERSION`（版本删掉了答 404），SDK 收到就停传、把每个会话记成没备份，不看失败的是哪个版本的请求。停传以后只有两种办法让它接着传：重开客户端（SDK 启动时用本机存的密钥和版本接着传），或者再调一次 `import_secrets_bundle`（`recover` 里调，SDK 发现没在传就用本机存的密钥接着传）。会停传的原来有两种情形。一是这台设备正往旧版本传，`recover` 恢复了别的设备新建的版本：SDK 导入时看到自己正在传，就接着用内存里的旧版本，下一次上传被拒，从此停传，到重开客户端为止；这时正好有会话要传的设备碰不到，因为那一次被拒就发生在导入之前（安全评审在 #603 上用真服务器重现）。所以换到别的版本之前先调 SDK 的 `BackupMachine::disable_backup`：它忘掉内存里的版本和失败过、等着重发的请求，把每个会话记成没备份，存着的密钥和服务器上的版本都不动，接着的导入就让 SDK 往新的版本传。（`Backups::disable` 会把服务器上的版本也删掉，不能用。）二是 `reset_key_backup` 时一个旧版本的上传请求在新版本建好之后才到服务器，SDK 收到 403 时已经换上了新版本，结果连新版本一起停传。收尾这时答 `USIR_MATRIX_BACKUP_UPLOAD_STOPPED`：再 `recover` 一次（当前的口令或者恢复密钥）或者重开客户端，再收尾就行。第二种情形 `reset_key_backup` 尽量避开：先等 SDK 的启动任务（否则启动任务可能在新版本之后又换回旧版本），SDK 在备份时先让旧版本的上传赶上（`wait_for_steady_state`，结果不管：正在进行的一轮结束；没有在进行的，它自己开始一轮，把还没传进旧版本的传完，可能和这些会话的上传一样久，刚同步过时很少，新建了版本又失败、马上重做时是全部；SDK 的上传状态看不出有没有请求在路上，所以没法只在有一轮正在进行时才等），然后才新建版本；剩下的只是正好那时结束的一次同步又开始一轮上传，它的请求又正好在新版本建好之后才到服务器。取回认哪个版本：`POST /room_keys/version` 到了服务器、回答却丢了时，`Backups::create` 在改动本机之前就失败了，服务器上的当前版本是谁也没有密钥的那个，本机还持有上一个版本的密钥。所以取回不只认当前版本，也认本机持有、服务器还留着的更早的版本（取回只添加会话），只要当前版本里没有密钥（`GET /room_keys/version` 答的 `count` 是 0）：丢了回答的那个版本谁也没有密钥，没人往里传，是空的；再做一次 `reset_key_backup` 就有了本机持有的新版本。当前版本里有密钥时（别的设备重置以后往里传过，这台设备之后没有 `recover`），从更早的版本取回就漏读了它们，调用方看不出来，所以答 `USIR_MATRIX_BACKUP_KEY_MISSING`、什么也不取，调用方先 `recover`：别的设备重置时把新版本的密钥存进了密钥存储，恢复以后取回读的就是当前版本。`recover` 答 `WithoutKeyBackup` 时，密钥存储里没有当前版本的密钥，比如建它的那次 `reset_key_backup` 新建了版本、存密钥的时候失败了，又没有重做：只有建它的设备读得了这个版本，那台设备重做一次重置就把新的密钥存进去。密钥存储里这时还是更早那个版本的密钥，用它取回来的做法见第 21 条。
18. 换掉的身份不再收回来（#603 的安全评审）。第 6 条比的是服务器现在给出的公钥，而服务器可以把重置之前的那一套再拿出来。那一套的私钥在用户自己的旧备份文件里，也在那时的密钥存储里，用户现在的恢复口令说不定还打得开。手机收下它，重置就白做了，而重置多半正是因为别人也有那三把私钥：他用旧私钥签一台设备，手机就把消息的密钥发给它。SDK 帮不上忙：服务器给出别的身份时它丢掉本机的私钥，以前持有的是哪一套，哪里都不记。所以（`core/usir-matrix/src/held.rs`）：
    - 本机持有过三把私钥的身份，主公钥按先后记在加密存储的自定义值 `org.usir.held_master_keys` 里，最后一个是最后持有的。新建之后记；重置、`recover` 和导入文件在写进私钥之前记（都走 `take_keys`），中途停了也不会漏；`own_cross_signing` 看到本机持有现在的一套时补记。记下的读不懂是错误，不猜。
    - 排在最后一个之前的都是换掉了的。服务器再给出其中一个，就当成对不上：`recover`、导入文件、`change_recovery_secret` 和读主密钥的私钥都答 `USIR_MATRIX_CROSS_SIGNING_MISMATCH`，什么也不改；`change_recovery_secret` 尤其不能把旧的私钥又存到新密钥下面。主公钥不会重复使用，老实的服务器不会因此被拒。
    - 从文件来的更严：本机持有过一套以后，只收最后持有的那一套，不问服务器。文件可能是重置之前写的。别的手机上重置过的，这台先用 `recover` 得到新的，再导入文件：密钥存储用用户现在知道的口令打开，能带来新的身份，文件不能。
    - `last_held_master_key` 把最后一个交给调用方，不联网，也不跟着服务器变。WP4 认备份文件是谁写的，用它和自己的记录，不用 `own_cross_signing` 和 `held_master_key`：服务器一给出别的身份，那两个就变了。
    - 只看见过、没有持有过私钥的身份不记：服务器随便编一个给手机看，手机要是因此不再收原来的那一套，就上了它的当。所以别的手机上重置过、这台还没有 `recover` 的时候，服务器再拿出旧的一套，这台照旧用着；它本来也可以一直不告诉这台手机重置过了。
    - 新手机没有持有过任何一套，挡不住旧的：它只能信服务器和文件。剩下的风险 C7 `backup.md` 写了。
19. 停在半路的，再调一次 `bootstrap_cross_signing` 就接着做（#899）。SDK 新建身份时先写进本机的存储，再上传；上传失败以后，它把本机那一份当作账号的，再调一次什么也不做，也不报错。所以：
    - `own_cross_signing` 看到本机持有私钥、`held_master_keys` 里却没有的一套，自己再向服务器问一次（`/keys/query`）：服务器没有，或者是别的，就照服务器说的答，本机算不持有；有了才记。
    - `bootstrap_cross_signing` 看到服务器没有本机存着的那一套，就再上传一次（SDK 的 `Encryption::bootstrap_cross_signing`，它用本机存着的，不新建）。
    - 服务器有了、只差本机设备的签名的（上传签名时断了，或者 `recover` 停在给自己签名之前），先照第 6 条和 C7“换私钥时清掉以前的信任”清掉以前的信任，再补上签名，不用恢复密钥。不能靠再上传一次身份：从密钥存储取回的主公钥上没有第一台设备的签名，Synapse 整份比较，当作换身份，要二次验证。
20. 默认的密钥恢复得了哪一套身份，记在全局的账号数据 `org.usir.recovery` 里（C2 的 `recovery_note`、`set_recovery_note`，`core/usir-matrix/src/recovery.rs`）。`recovery_state` 只看默认的密钥下面有没有 Matrix 的那几个秘密、这台手机有没有备份的密钥，分不出它们是账号的哪一套身份的，也不看 App 自己的秘密：设恢复口令或者重置断在中间、用户又换了手机时，新手机就看不出来。这两个方法只管读和写，不接在密钥存储的哪一步后面做：做完了没有，只有调用方知道（WP4，C7 `identity.md`“账号里记着什么能恢复它”）。读不出来的当作没有，不是错误；它不加密，服务器编得出来，所以只用来决定告诉用户什么、要不要把没做完的做完。`is_secret_name` 不收这个名字。考虑过而没有选的做法：
    - 从密钥存储本身看出来，比如在每份密文旁边写上属于哪把主公钥，或者另问一次 App 的某个秘密在不在：要给每样东西各加一条，重置时密钥备份属于哪一套还是看不出来；
    - 不认没有用账号现在的主公钥签过名的密钥备份版本：看得出备份是旧的，看不出记录密钥和默认的密钥；
    - 把没有做完的重置随备份文件和迁移带到新手机：只从服务器恢复的带不到，备份文件也可能是重置之前或者做完之后写的。
21. 旧的备份密钥用完再换（WP4 提出，C7 `identity.md`“换一份密钥备份”）。密钥存储里只有一把备份密钥，`reset_key_backup` 写进新的就顶替了它，而它可能是取回以前房间密钥的唯一办法。`recover` 用不上它：旁边的私钥要是账号现在的身份，它自己要属于现在的版本，差一样就不交给本机。所以：
    - `reset_key_backup` 新建版本以后，先等本机的房间密钥都传进去（第 16 条的做法，成不成都算），再写新的密钥。手机在这中间丢了，密钥存储里还是旧的那一把。等有时限，在本机的时钟上 10 秒，到了就写，没有传完的照旧在后台接着传：服务器一直不答，不能让设恢复口令、重置停在那里。更换密钥停着的时候不等，旧的备份密钥在过渡秘密里（0015）。
    - 新的版本一建好，还没有开始传，就丢弃本机的外发会话（同第 12 条）。它们多半已经进了旧的版本，拿着旧备份密钥的人解得开；等传完再丢，这几秒里发的消息他也读得到。
    - 新的方法 `restore_room_keys_with(secret)`：用密钥存储里、`secret` 打得开的备份密钥取回房间密钥。本机不留下这把密钥，不往它的版本传，也不收旁边的私钥。取的办法和收尾时取旧版本一样（0015 第 10 条）：自己下载、解密，像从文件导入那样交给 SDK，算没有备份过，所以接着传进本机自己的版本；没有人担保是谁发的。
    - 它属于哪个版本：先看当前版本的公钥，对不上再从前一个版本起往回一个个问（`GET /room_keys/version/{version}`），第一个对得上的就是，最多 10 个（`EARLIER_KEY_BACKUPS`）。Matrix 的接口不列出有哪些版本，规范也没有规定版本号怎么写。Synapse 从 1 往上数，不重用，删掉的答 404，跳过就是；版本号不是数字的服务器上只看当前版本。停在半路一次才多一个版本，正常的账号离不了几个，上限是为了真的没有的时候不问上许多遍。
    - `secret` 打得开几把密钥存储密钥，下面各有一份备份密钥的，每一份都算，属于最新版本的那一份算数。读不出来的当作没有，同第 6 条。

    考虑过而没有选的做法：
    - 把旧的备份密钥换个名字留在密钥存储里，以后再取：多出来的秘密要随换口令、重置、更换密钥一起管，重置时它又不能写到新的口令下面（C7“旧的备份密钥不写到新的口令下面”）；
    - `recover` 把更早版本的密钥也交给本机，照 `restore_room_keys_from_backup` 取：SDK 只记一个版本，会接着往更早的那个传，然后停传（第 17 条）；
    - 传完才写新的密钥，不设时限：见上。

## 理由

- 检查和推导用同一份描述，才挡得住服务器中途换描述。
- 只留一份密文是 C7 的要求（“新的秘密只写在新口令的密钥下面”）：更换密钥是给“种子可能已经泄露”用的。
- 导入秘密包不核对，比对公钥是唯一的一道检查。服务器能写账号数据，可以塞来另一个账号的密钥存储，或者以前那套身份的。
- 密码学用 SDK 的，不自己实现 AES、HMAC 和 PBKDF2。
- 按房间下载、用 SDK 的导入：导入时 SDK 解密、核对、按位置合并、记下备份版本，和收到房间密钥走同一条路（第 2 条：密码学用 SDK 的）。一次取回全部（`GET /room_keys/keys`）的方法 SDK 不公开，自己写就要自己解密、导入，回答里还是账号全部的会话，同步过的房间之外的也要先下载。
- 先核对密钥：SDK 没有密钥时下载什么也不做、也不报错，调用方会以为取回了。
- 删之前等上传：先有新的一份，再删旧的，丢了这台设备也不丢它的会话。SDK 的 `wait_for_steady_state` 只等一轮上传，正赶上上一轮刚结束时会立刻返回，所以每轮之后再数一遍。
- 先要求完成过同步：没同步过就不知道有哪些房间，更换密钥收尾时漏掉的会话接着就随旧版本删掉；这时答 0 比答一个错误危险得多。只能查“同步过”，查不了“刚同步过”，所以说明要求调用方取回之前同步一次。
- 取回也认更早的版本：它只添加会话、不改服务器；只认当前版本的话，重置的回答丢了以后，本机明明持有上一个版本的密钥也取不回来。只在当前版本里没有密钥的时候认：当前版本里有密钥时读更早的版本，漏掉了什么，调用方看不出来。
- `recover` 换了版本就清掉“已备份”的标记：标记不记版本，也没有别的办法知道一个会话传进了哪个版本；清掉以后最坏是多传一遍。
- 持有过的身份记成一串，不只记最后一个：只记最后一个就分不清服务器给出的是别的手机上刚重置的新身份（`recover` 要收），还是更早换掉的（不能收）。
- 停传答一个错误码，不在收尾里自己让 SDK 接着传：接着传要再导入一次秘密包（交叉签名私钥和备份密钥），那是 `recover` 做的事，调用方手里有口令，再 `recover` 一次就行。
- 考虑过而没有选的做法：
  - 用 SDK 的 `SecretStore`、只在打开前检查一次描述：挡不住检查和推导之间的替换，换密钥时也删不掉旧密文。
  - 用 SDK 的 `Recovery`：一次做完、自己生成密钥，没法分步，也没法用调用方已有的恢复密钥。
  - 给 matrix-sdk-crypto 打补丁：理由同 ADR 0008，每次升级都要带着补丁。
  - 用 SDK 的 `Recovery::reset_identity` 重置：它接着自己新建密钥存储和密钥备份，不能分步，也不保留 App 自己的秘密。
  - 让 `set_secret` 也写在非默认的密钥下：第 4 步之后误用旧口令，秘密就回到旧密钥下面，还删了默认密钥下的那份。
  - 一次 `GET /room_keys/keys` 取回全部再导入：见上。
  - 用 SDK 的 `Backups::disable_and_delete` 删旧版本：它一个个删当前版本直到一个不剩，新版本也删掉。
  - 删的时候不等上传：返回时会话可能还只在这台设备上，App 也不知道什么时候传完。
  - 取回时也取登录之前就离开的房间（审阅意见 8）：`download_room_keys_for_room` 不要求本机知道这个房间，先 `GET /room_keys/keys?version=` 一次拿到全部房间 ID，再逐个房间下载，就能把全部会话移进新版本，代价是多下载一遍整个备份（要按每一页都很大来算），解密和导入还是 SDK 做。计划和 WP4 的更换密钥说明都接受了这些会话随旧版本删掉，所以不做（合并 #371 时 WP3 定的）；以后要改的话 C2 的说明和 WP4 的那句话一起改。
  - `reset_key_backup` 拿着客户端的同步锁新建版本：挡得住同步引起的那一轮上传，可是正在长轮询的一次同步要等到它结束，最长是同步的超时。
  - 收尾里自己用本机的交叉签名私钥和备份密钥再导入一次秘密包，让 SDK 接着传：见上。
  - 用 SDK 的 `was_previously_verified` 认“这台手机认过自己的身份”（评审试过的改法）：挡得住文件，挡不住 `recover`；而且它只记认过没有，不记是哪一套，WP4 要的 `last_held_master_key` 答不出来。
  - 当前版本里有密钥、本机只有更早版本的密钥时，取回照样从更早的版本取，然后再答 `USIR_MATRIX_BACKUP_KEY_MISSING`：`recover` 以后再取一次，两个版本都读到了，更早版本里有、当前版本里缺的会话也留得住；`recover` 答 `WithoutKeyBackup`、当前版本读不了时，至少更早版本的已经取回了。没有选：别的密钥错误都什么也不取，调用方碰到这个错误就得知道它之前做没做事；只在当前版本缺了更早版本里的会话时才有差别（建它的设备取回时不知道那些房间，或者没先取回）。合并 #371 时 WP3 定下不这样做。

## 影响

- WP4：按 C2（`core/usir-types/src/crypto.rs`）调用 `enable_recovery`、`recover`、`change_recovery_secret`、`reset_key_backup`、`secret`、`set_secret`、`cross_signing_master_secret`，每一步失败后可以用同样的参数重做。更换密钥用的方法见 0015。从密钥备份取回房间密钥（`restore_room_keys_from_backup`）：
  - 取回之前同步一次：从没同步过答 `USIR_MATRIX_NOT_SYNCED`，上一次同步之后加入的房间不在取回的范围里。
  - 没有备份时答 `M_NOT_FOUND`。`USIR_MATRIX_BACKUP_KEY_MISSING`：本机没有服务器还留着的版本的密钥，或者只有更早版本的、而当前版本里有密钥（别的设备重置以后往里传过）。答这个码就先 `recover`（新设备也是），再取回；`recover` 答 `WithoutKeyBackup` 时密钥存储里没有当前版本的密钥（第 17 条），只有建它的设备读得了。`reset_key_backup` 失败了（也包括回答丢了）就重做它。
  - 口令打得开的地方没有当前版本的密钥、要新建一份之前，先 `restore_room_keys_with`：那里也许有更早版本的密钥，新建以后就没有了（第 21 条）。
- 调试构建里 PBKDF2 推导一次要 8 秒（matrix-sdk-crypto 里的泛型代码没有优化）。`core/Cargo.toml` 让 sha2、hmac、pbkdf2 在调试构建里也优化，降到 2 秒；一致性测试大多用恢复密钥。
- 恢复以后不自动从密钥备份取回房间密钥（客户端没有设下载策略，SDK 默认手动）：要取回时调 `restore_room_keys_from_backup`；收到解不开的消息时自动去取，和存档一起做。
- 取得回来的只是这台设备同步过的房间的会话：它登录之前就离开的房间不在 `Client::rooms()` 里（更换密钥时，那些会话随旧版本删掉，WP4 在更换密钥的说明里写了这一点；另一种做法见“考虑过而没有选的做法”）。`reset_key_backup` 只是把第 17 条的第二种停传缩小到一次正好结束的同步，没有完全排除；排除不了时更换密钥收尾答 `USIR_MATRIX_BACKUP_UPLOAD_STOPPED`，什么也不丢。密钥存储里没有当前版本的密钥时（第 17 条：建它的那次重置存密钥失败、没有重做），别的设备读不了当前版本，当前版本里有密钥时持有更早版本密钥的设备取回也被拒。
- 读的迭代次数上限是 1000000：以后设置时的次数要提高到上限以上，先发布放宽上限的 App（C7）。
- 假实现（`core/usir-testkit/src/matrix/secrets.rs`）照搬这些步骤和账号数据的样子，密码学是假的。一致性测试在两边都直接读改账号数据（`MatrixHarness::account_data`、`put_account_data`），所以两边要一致。
- 验证：一致性测试 `secret_storage_needs_the_app_parameters`（改坏参数，包括 40 亿次迭代：要是先推导了，这条测试在真服务器上会卡住）、`interrupted_changes_can_be_run_again`（两种中断的状态）、`recovery_refuses_keys_of_another_identity`（抄来另一个账号的密钥存储）等 10 个，在假实现和本地 Synapse 上都跑。PR 4b 加了 `the_master_key_comes_from_secret_storage`、`outbound_room_keys_can_be_discarded`（让丢弃什么也不做，它在 Synapse 上就失败）。PR 4c 加了 `room_keys_come_back_from_the_key_backup`（另一台设备恢复后、同步之前取回答 `USIR_MATRIX_NOT_SYNCED`；同步之后取回之前读不出、之后读得出；看到账号离开的房间也取回，登录之前就离开的不取回；再取一次是 0）、`key_backup_restores_need_the_current_key`（没有备份、没有密钥；取回认服务器还留着的更早版本，当前版本是空的；有密钥也要先同步）、`restores_take_an_earlier_version_only_while_the_current_one_is_empty`（复核意见 K1：别的设备重置、往新版本传过以后，持有更早版本密钥的设备取回答缺密钥、什么也不取，`recover` 以后从当前版本取回；丢了回答的空版本是当前版本时，从前一个版本取回全部会话）、`restores_take_earlier_message_indexes`（本机只从第二条消息知道的会话，取回时换成从第一条开始的那份、算一个）、`restored_room_keys_count_as_unseen`（取回的会话，带历史的邀请不交出），假实现的单独测试 `failed_key_backup_uploads_delete_nothing`、`stopped_key_backup_uploads_go_on_after_a_recovery`、`restored_room_keys_count_as_backed_up`，以及单元测试 `sessions_from_the_key_backup_are_not_seen_used`。更换密钥和重置的测试见 0015。故意改坏代码复核过，对应的测试在 Synapse 上就失败：从备份导入的会话记成用过、没同步就取回、取回跳过离开了的房间、`recover` 换了版本不清已备份的标记、取回只认当前版本、取回认更早的版本时不看当前版本里有没有密钥。
- #603 的评审之后加的一致性测试，两边都跑：`replaced_identities_do_not_come_back`（重置之后，服务器再拿出第一套身份和那时的密钥存储：旧的备份文件、`recover`、`change_recovery_secret`、读主密钥的私钥都被拒，重启以后也一样，密钥存储里什么也没改；服务器重新给出现在的一套，这台手机用 `recover` 又拿回来）、`backup_files_bring_no_other_identity`（持有过一套的手机不从文件收另一套，用 `recover` 收得到；重置之后才来的手机也不收旧文件）、`room_keys_go_to_the_key_backup_taken_last`（没有东西要上传的手机拿到新版本的密钥以后，下一把房间密钥传进新版本）。Synapse 不肯再收一次用过的公钥，所以真服务器这一边由测试里的网关说谎：它改写 `/keys/query` 的回答（`core/usir-matrix/tests/devserver.rs`）。这几处去掉任何一处，对应的测试在 Synapse 上就失败。
- 第 21 条的一致性测试在 `core/usir-testkit/src/matrix/conformance/stored_backup_key.rs`，两边都跑：`room_keys_come_back_with_the_stored_backup_key`（身份换掉了、谁也没有新的私钥，照样取得回来，新建一份以后别的设备也有）、`stored_backup_keys_open_earlier_versions`（正好 10 个以前的取得回来，再早一个就不行，删掉的跳过）、`the_last_of_several_stored_backup_keys_counts`、`new_key_backups_have_the_room_keys_first`、`new_key_backups_begin_new_sessions`、`stored_backup_keys_have_to_open`（没有备份、没有密钥、密文坏了、公钥对不上）。网关扣住或者拒收上传的 `a_new_key_backup_waits_only_so_long_for_its_room_keys` 只有真的客户端有（`core/usir-matrix/tests/devserver.rs`）：最多等 10 秒，这期间发的消息已经是新的会话。故意改坏 11 处代码，每一处都有测试在 Synapse 上失败。
- 开发服务器上的二次验证走 fakes 的 Google 替身：测试账号经它注册（`usir_testkit::devlogin::DevServer::google_login`），二次验证用 method google（`google_reauth`）。服务器按客户端地址限制 Google 登录和二次验证，所以只有重置和更换密钥的测试用这种账号。
- 升级 SDK 时逐项核对：`SecretStorageKey::from_account_data` 在描述没有校验值时仍然不核对、它的错误种类（错误码按它分）、`new_from_passphrase` 的参数（单元测试 `the_sdk_sets_passphrase_keys_up_with_the_app_parameters`）、恢复密钥的写法（单元测试 `the_fake_writes_recovery_keys_like_the_sdk`）、`import_secrets_bundle` 仍然在导入备份密钥后接着备份、`import_secrets_unchecked` 仍然按给的私钥算出公钥，以及 `Backups::create` 仍然新建一个版本并开始备份；`Room::discard_room_key` 仍然让下一条消息换新会话；密钥备份（PR 4c）：`download_room_keys_for_room` 仍然用本机存的备份密钥和版本、没有密钥时什么也不做，导入时带着备份版本，返回之前把结果发到 `room_keys_for_room_stream` 的通道上（容量 100），一次取回全部仍然不公开；从密钥包导入的会话仍然不带备份版本存，合并时仍然留着旧会话的转发者数据；带历史的邀请仍然在建包之前下载这个房间的备份；`Backups::create` 仍然先清掉每个会话的已备份标记（`disable_backup`）；`wait_for_steady_state` 仍然自己开始一轮上传、等它传完，`inbound_group_session_counts` 和 SDK 挑要上传的会话仍然一致（SQLite 的存储不看版本，“已备份”的标记不记版本，`import_secrets_bundle` 不清它）；`Backups::create` 和上传任务仍然各拿各的锁、不互相挡，上传答 403 或 404 时 SDK 仍然不看是哪个版本就停传（`handle_deleted_backup_version`），停传以后仍然只在启动时、或者 `import_secrets_bundle` 发现没在传时用本机存的密钥接着传；`Encryption::wait_for_e2ee_initialization_tasks` 仍然公开（它把启动任务的句柄取走再等：等的时候被取消的调用，之后的调用就不再等，启动任务可能还没做完）；上传请求的回答到了才把那一批记成已备份，清标记不管还在等回答的那一批（`recover` 清标记之前先等这一轮）；SDK 仍然把同步令牌和那次同步的房间一起存；`download_room_keys_for_room` 仍然不要求本机知道这个房间（审阅意见 8 的做法靠它）。0.20.1（2026-12-22 升级）和 0.21.0（2026-12-23 升级）都对照源码核对过，这些都没变，下一项也是；0.20.1 修的 RUSTSEC-2026-0702（输入恢复密钥时一把私钥都没导入也把服务器给的身份标成已核对）在 `import_cross_signing_keys` 里，`recover` 走的是 `import_secrets_bundle`，导入之前先核对三把私钥都在、和服务器上现在的公钥一致。更换密钥和重置用到的另见 0015。升级 Synapse 时核对：往不是当前的版本上传仍然答 403 `M_WRONG_ROOM_KEYS_VERSION`（`synapse/handlers/e2e_room_keys.py`）；`GET /room_keys/version` 答的 `count` 仍然是这个版本里的密钥个数（`count_e2e_room_keys`，取回认更早的版本靠它）；按号读离开了的房间里自己加入时的事件仍然读得到（测试靠它）；备份的版本号仍然是从 1 往上数的整数，删掉的号不再用，问一个删掉的答 404（第 21 条，`synapse/storage/databases/main/e2e_room_keys.py`）。
- 升级 SDK 时另外核对（#603）：`BackupMachine::disable_backup` 仍然只忘掉内存里的版本和等着重发的请求、清标记，不动存着的密钥，也不问服务器；服务器给出别的身份时仍然丢掉本机的私钥（第 18 条在这之前已经记下）；`core/usir-matrix/src/client.rs` 里的 `respect_login_well_known(false)` 仍然管用：SDK 默认在登录之后换到登录回答的 `well_known` 写的地址，那个地址没有人核对过，也可以不是 HTTPS（测试 `logins_stay_at_the_given_address`）；把入站会话交给加密存储时，仍然只有 `m.room_key` 和转来的密钥自己从密钥算出会话编号，文件、密钥备份和历史密钥包照抄写着的编号，而且都经 `save_inbound_group_sessions`（`stores.rs` 在那里核对编号）。

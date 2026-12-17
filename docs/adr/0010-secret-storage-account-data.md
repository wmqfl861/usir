# 0010 密钥存储自己读写账号数据，用 SDK 的密码学；恢复先比对公钥

- 状态：提议
- 日期：2026-12-17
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

## 理由

- 检查和推导用同一份描述，才挡得住服务器中途换描述。
- 只留一份密文是 C7 的要求（“新的秘密只写在新口令的密钥下面”）：更换密钥是给“种子可能已经泄露”用的。
- 导入秘密包不核对，比对公钥是唯一的一道检查。服务器能写账号数据，可以塞来另一个账号的密钥存储，或者以前那套身份的。
- 密码学用 SDK 的，不自己实现 AES、HMAC 和 PBKDF2。
- 分步的三个方法各自可以重做，中间夹着别的步骤（C3 的 `rotateKey`、重置交叉签名、发布身份声明），所以不能只有一个一次做完的 `change_recovery_secret`。第 4 步的检查不解默认密钥下的密文，只看新密钥下有没有、解不解得开：调用方这时手里只有新口令。
- 重置分两步，是因为中间要用户做二次验证，可能要几分钟，C2 的方法不能挂着等。新私钥只在内存里，提交之前不落盘：App 停了就从 `start` 重来，代价只是再做一次二次验证，服务器和本机都不会只改了一半。
- 新私钥存进密钥存储不放进 `finish`：重置有两种用法，更换密钥时存在默认密钥下，丢了口令时从头建一个新的密钥存储，`enable_recovery` 两种都对；`finish` 只管上传，失败和重做的规则简单。
- 考虑过而没有选的做法：
  - 用 SDK 的 `SecretStore`、只在打开前检查一次描述：挡不住检查和推导之间的替换，换密钥时也删不掉旧密文。
  - 用 SDK 的 `Recovery`：一次做完、自己生成密钥，没法分步，也没法用调用方已有的恢复密钥。
  - 给 matrix-sdk-crypto 打补丁：理由同 ADR 0008，每次升级都要带着补丁。
  - 用 SDK 的 `Recovery::reset_identity` 重置：它接着自己新建密钥存储和密钥备份，不能分步，也不保留 App 自己的秘密。
  - 让 `set_secret` 也写在非默认的密钥下：第 4 步之后误用旧口令，秘密就回到旧密钥下面，还删了默认密钥下的那份。

## 影响

- WP4：按 C2（`core/usir-types/src/crypto.rs`）调用 `enable_recovery`、`recover`、`change_recovery_secret`、`reset_key_backup`、`secret`、`set_secret`，每一步失败后可以用同样的参数重做。更换密钥用分步的 `add_recovery_key`、`set_default_recovery_key`、`remove_other_recovery_keys`，加上 `set_secret_under`、`cross_signing_master_secret`、`start_cross_signing_reset` 和 `finish_cross_signing_reset`、`discard_outbound_room_keys`（PR 4b，形状 WP4 看过）。第 5 步里把会话密钥移到新的备份版本、删掉旧版本在下一批（4c）。
- 调试构建里 PBKDF2 推导一次要 8 秒（matrix-sdk-crypto 里的泛型代码没有优化）。`core/Cargo.toml` 让 sha2、hmac、pbkdf2 在调试构建里也优化，降到 2 秒；一致性测试大多用恢复密钥。
- 恢复以后不自动从密钥备份取回房间密钥（客户端没有设下载策略，SDK 默认手动），和存档一起做。
- 读的迭代次数上限是 1000000：以后设置时的次数要提高到上限以上，先发布放宽上限的 App（C7）。
- 假实现（`core/usir-testkit/src/matrix/secrets.rs`）照搬这些步骤和账号数据的样子，密码学是假的。一致性测试在两边都直接读改账号数据（`MatrixHarness::account_data`、`put_account_data`），所以两边要一致。
- 验证：一致性测试 `secret_storage_needs_the_app_parameters`（改坏参数，包括 40 亿次迭代：要是先推导了，这条测试在真服务器上会卡住）、`interrupted_changes_can_be_run_again`（两种中断的状态）、`recovery_refuses_keys_of_another_identity`（抄来另一个账号的密钥存储）等 10 个，在假实现和本地 Synapse 上都跑。PR 4b 加了 `recovery_keys_change_in_steps`（每一步重做、第 4 步缺秘密时拒绝、只在新密钥下的秘密）、`the_master_key_comes_from_secret_storage`、`cross_signing_resets_after_a_second_verification`（拒绝凭据后再试、另一台设备的 `has_private_keys` 和 `device_signed` 变成 false、密钥存储里的旧私钥对不上、`enable_recovery` 存新的）、`first_cross_signing_keys_need_no_verification`（再 `start` 一次换掉等着的密钥，旧会话的凭据不算）、`outbound_room_keys_can_be_discarded`。去掉第 4 步的检查或者让丢弃什么也不做，对应的测试在 Synapse 上就失败。
- 开发服务器上的二次验证走 fakes 的 Google 替身：测试账号经它注册（`usir_testkit::devlogin::DevServer::google_login`），二次验证用 method google（`google_reauth`）。服务器按客户端地址限制 Google 登录和二次验证，所以只有重置的两个测试用这种账号。
- 升级 SDK 时逐项核对：`SecretStorageKey::from_account_data` 在描述没有校验值时仍然不核对、它的错误种类（错误码按它分）、`new_from_passphrase` 的参数（单元测试 `the_sdk_sets_passphrase_keys_up_with_the_app_parameters`）、恢复密钥的写法（单元测试 `the_fake_writes_recovery_keys_like_the_sdk`）、`import_secrets_bundle` 仍然在导入备份密钥后接着备份、`import_secrets_unchecked` 仍然按给的私钥算出公钥，以及 `Backups::create` 仍然新建一个版本并开始备份；重置交叉签名：`reset_cross_signing` 在服务器不要认证时直接提交（返回 `None`），`CrossSigningResetHandle::auth` 在 UIA 的回答带着错误时立刻返回（不带错误时它每 0.5 秒重试、最长 2 分钟），失败时句柄里的新密钥还在，`AuthData::new` 对不认识的类型给自定义的认证数据；`Room::discard_room_key` 仍然让下一条消息换新会话。

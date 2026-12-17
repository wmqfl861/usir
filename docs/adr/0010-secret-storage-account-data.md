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

## 理由

- 检查和推导用同一份描述，才挡得住服务器中途换描述。
- 只留一份密文是 C7 的要求（“新的秘密只写在新口令的密钥下面”）：更换密钥是给“种子可能已经泄露”用的。
- 导入秘密包不核对，比对公钥是唯一的一道检查。服务器能写账号数据，可以塞来另一个账号的密钥存储，或者以前那套身份的。
- 密码学用 SDK 的，不自己实现 AES、HMAC 和 PBKDF2。
- 考虑过而没有选的做法：
  - 用 SDK 的 `SecretStore`、只在打开前检查一次描述：挡不住检查和推导之间的替换，换密钥时也删不掉旧密文。
  - 用 SDK 的 `Recovery`：一次做完、自己生成密钥，没法分步，也没法用调用方已有的恢复密钥。
  - 给 matrix-sdk-crypto 打补丁：理由同 ADR 0008，每次升级都要带着补丁。

## 影响

- WP4：按 C2（`core/usir-types/src/crypto.rs`）调用 `enable_recovery`、`recover`、`change_recovery_secret`、`reset_key_backup`、`secret`、`set_secret`，每一步失败后可以用同样的参数重做。重置交叉签名和分步更换密钥（C7 的第 2、4、5 步）在下一批。
- 调试构建里 PBKDF2 推导一次要 8 秒（matrix-sdk-crypto 里的泛型代码没有优化）。`core/Cargo.toml` 让 sha2、hmac、pbkdf2 在调试构建里也优化，降到 2 秒；一致性测试大多用恢复密钥。
- 恢复以后不自动从密钥备份取回房间密钥（客户端没有设下载策略，SDK 默认手动），和存档一起做。
- 读的迭代次数上限是 1000000：以后设置时的次数要提高到上限以上，先发布放宽上限的 App（C7）。
- 假实现（`core/usir-testkit/src/matrix/secrets.rs`）照搬这些步骤和账号数据的样子，密码学是假的。一致性测试在两边都直接读改账号数据（`MatrixHarness::account_data`、`put_account_data`），所以两边要一致。
- 验证：一致性测试 `secret_storage_needs_the_app_parameters`（改坏参数，包括 40 亿次迭代：要是先推导了，这条测试在真服务器上会卡住）、`interrupted_changes_can_be_run_again`（两种中断的状态）、`recovery_refuses_keys_of_another_identity`（抄来另一个账号的密钥存储）等 10 个，在假实现和本地 Synapse 上都跑。
- 升级 SDK 时逐项核对：`SecretStorageKey::from_account_data` 在描述没有校验值时仍然不核对、它的错误种类（错误码按它分）、`new_from_passphrase` 的参数（单元测试 `the_sdk_sets_passphrase_keys_up_with_the_app_parameters`）、恢复密钥的写法（单元测试 `the_fake_writes_recovery_keys_like_the_sdk`）、`import_secrets_bundle` 仍然在导入备份密钥后接着备份、`import_secrets_unchecked` 仍然按给的私钥算出公钥，以及 `Backups::create` 仍然新建一个版本并开始备份。

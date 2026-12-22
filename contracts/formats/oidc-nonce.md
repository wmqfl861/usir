# 第三方登录的随机数

App 交给 Google 或 Apple 登录组件的随机数由 App 计算，把身份令牌绑定到目标服务器。一台服务器拿到用户的身份令牌后，不能拿到另一台服务器去冒用。

```
nonce = base64url( SHA-256( "usir:oidc-nonce:v1" ‖ server_nonce ‖ server_name ) )
```

| 部分 | 内容 |
| --- | --- |
| `"usir:oidc-nonce:v1"` | 这 18 个 ASCII 字节本身 |
| `server_nonce` | 服务器在 `POST /_usir/client/v1/auth/oidc/nonce` 里下发的随机数，32 字节。接口里以不带填充的 base64url 传送，计算时用解码后的 32 个原始字节 |
| `server_name` | 目标服务器的服务器名，就是它签发的账号 ID 里冒号后面的那一段，UTF-8 编码。取 App 自己确定的名字，不取服务器自报的，规则同 [identity.md](identity.md) 的“密钥登录的签名”：`server_info` 报的名字和自己确定的不一致时中止，不计算随机数。不是 [account-id.md](account-id.md) 的服务器名（比如带大写字母）时也不计算 |
| 结果 | SHA-256 的 32 字节，编码成 43 个字符的不带填充的 base64url |

三段直接相接，没有分隔符。标签和随机数的长度固定，所以不会有歧义。

模块校验身份令牌时，取出令牌里的 `nonce`，用自己下发的那个随机数和自己的服务器名按同样的算法算一遍，两者相同才接受。服务器下发的随机数只能用一次，短时间内有效，具体时限由 WP1 定。网页流程（Android 上的 Apple 登录、没有谷歌服务的手机上的 Google 登录）用同一个算法。

各台服务器校验身份令牌的受众是同一个公开的应用标识，所以绑定靠的就是这里的服务器名：App 算错了对象，绑定就落空了。

## 二次验证

用 Google 或 Apple 做二次验证时（`POST /_usir/client/v1/auth/reauth/start` 的 `method` 是 `google` 或 `apple`），随机数换一个标签，由 `reauth_id` 算出：

```
nonce = base64url( SHA-256( "usir:oidc-reauth:v1" ‖ reauth_id ‖ server_name ) )
```

`"usir:oidc-reauth:v1"` 是这 19 个 ASCII 字节本身，`reauth_id` 是 `reauth/start` 给的 32 字节（接口里是不带填充的 base64url，计算时用解码后的原始字节），`server_name` 同上。标签不同，登录拿到的身份令牌不能用来做二次验证，反过来也一样。模块在 `reauth/verify` 里按同样的算法核对，`reauth_id` 只能用一次。

## 测试向量

`oidc-nonce/nonce.json` 对三组随机数和三个服务器名给出登录的中间结果和最终结果，`oidc-nonce/reauth.json` 给出二次验证的；两份的 `refused` 都列出不计算随机数的服务器名（原因码 `invalid_server_name`）。

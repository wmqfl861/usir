# 验证原型

第一阶段的技术验证可以在这里写原型，G1 时清理。每个工作包只用自己的子目录 `core/spikes/wp<编号>/`，归属见 `OWNERS.yaml`。

原型不在核心库的 Rust 工作区里（根文件 `core/Cargo.toml` 写了 `exclude = ["spikes"]`），这样原型带进的依赖和特性不会进共享的 `Cargo.lock`，也不会改变正式代码的编译结果。规则如下。

- 每个原型是一个独立的 crate，自带 `[workspace]` 表和自己的 `Cargo.lock`，锁文件一并提交。
- 包名以 `spike-` 开头，例如 `spike-wp5-relay`。
- 用路径依赖引用工作区里的 crate，例如 `usir-matrix = { path = "../../../usir-matrix" }`。
- 编译时设 `CARGO_TARGET_DIR` 指向 `core/target`，复用工作区已经编好的依赖：`CARGO_TARGET_DIR=$(git rev-parse --show-toplevel)/core/target cargo run`。
- CI 不编译、不检查原型。原型里的代码不能被正式代码引用。
- `wp<编号>/` 下可以放笔记和数据，不是每个子目录都必须是 crate。

一个最小的 `Cargo.toml`：

```toml
[package]
name = "spike-wp5-example"
version = "0.0.0"
edition = "2024"
publish = false

[workspace]

[dependencies]
usir-matrix = { path = "../../../usir-matrix" }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

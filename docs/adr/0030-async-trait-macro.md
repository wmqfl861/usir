# 0030 核心库的异步接口用自己写的宏，编译快几倍

- 状态：提议
- 日期：2026-12-24
- 提出方：wp0
- 影响的工作包：wp3、wp4、wp5、wp6、wp9

## 背景

核心库里各模块之间的接口（C2）几乎都是 `async fn`，又要当 `dyn` 用，好在测试里换成假实现。我们用的 Rust 1.97 自己还做不到，要靠宏把每个 future 装进盒子，原来用的是 `async-trait` 这个 crate。

这样写出来的代码编得很慢。`usir-matrix` 一个 crate 要将近两分钟，用到它的都得等它；几个连开发环境的测试又各要二十秒到三分钟。CI 的缓存只留第三方代码，所以每个 PR 的几条任务都要重新编一遍，本机上每改一次 `usir-matrix` 也一样。

用 `rustc -Zself-profile` 量下来，时间几乎都花在一件事上：证明 future 能换线程（`Send`）。这要看里面的每一个类型，带着 matrix-sdk 的客户端时有几千个。编译器会记住看过的结果，但是 `async-trait` 给每个引用参数一条自己的生命周期，再声明它们都比 future 活得长：

```rust
fn join<'life0, 'life1, 'async_trait>(&'life0 self, room: &'life1 RoomId) -> Pin<Box<dyn Future<…> + Send + 'async_trait>>
where 'life0: 'async_trait, 'life1: 'async_trait, Self: 'async_trait;
```

有了 `where` 里的这些条件，记住的结果就用不上了，每个方法都从头看一遍。

## 决定

1. **自己写一个宏**，`core/usir-async-trait`，约两百行。所有引用用同一条生命周期，就是 future 自己的那一条，不需要任何条件：

   ```rust
   fn join<'future>(&'future self, room: &'future RoomId) -> Pin<Box<dyn Future<…> + Send + 'future>>;
   ```

2. **写法照旧。** 它在工作区里就叫 `async_trait`：`use async_trait::async_trait;`，接口和实现上都写 `#[async_trait]`。
3. **实现别的 crate 的接口时**，例如 matrix-sdk 的存储，写法要和对方一致，仍然用原来的那个宏。它在工作区里改叫 `async_trait_crate`。
4. **只支持我们用得到的写法**：`&self` 或 `&mut self`，方法没有自己的类型参数和生命周期参数，future 一律是 `Send`。别的写法编译时报错，并说明怎么改。

## 理由

同一台电脑（4 核），第三方代码都已经编好，只编我们自己的：

| 编什么 | 原来 | 现在 |
| --- | --- | --- |
| `usir-matrix` | 1 分 52 秒 | 18 秒 |
| `usir-community` 连开发环境的测试 | 3 分 3 秒 | 8 秒 |
| `usir-matrix` 连开发环境的测试 | 44 秒 | 8 秒 |
| 整个工作区，连同所有的测试 | 5 分 36 秒 | 1 分 12 秒 |

- **为什么调用的一方看不出来。** 活得更久的引用可以当活得短的用，所以几个参数各活多久都行。例外是 `&mut` 和 `Cell` 里面再放引用，例如 `&mut Vec<&str>`，这时编译会报错；现在的接口里没有这样的。
- **为什么不手写返回盒子的函数。** 结果一样，但是有一千多个方法，写起来啰嗦，也容易写漏。
- **为什么不等 Rust 自己支持。** 不知道要等多久。到那时把宏去掉就行，写法本来就是普通的 `async fn`。
- **为什么不加大机器或者改缓存。** 我们自己的代码每个 PR 都不一样，缓存留不住；账号同时能跑的任务有上限，每个任务短一些，大家等的都少。

## 影响

- 各工作包的代码不用改，新接口照原来的写法写。`usir-matrix` 的两个存储和 `usir-p2p` 里 webrtc 的一个接口改用 `async_trait_crate`，已在同一个 PR 里改好。
- `usir-matrix` 要写 `#![recursion_limit = "256"]`：SDK 的 future 一层套一层，超过了编译器默认的 128 层。别的 crate 以后遇到同样的报错，照着加一行。
- 宏是我们自己的代码，要自己维护。它的行为都有测试（`core/usir-async-trait/tests/methods.rs`），不支持的写法写在它的文档里，也有测试；升级 Rust 时跟着其余测试一起跑。

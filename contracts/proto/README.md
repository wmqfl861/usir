# C5 直连协议

直连协议的帧定义，Protobuf（proto3），定义方是 WP5。协议文档公开在 [`docs/protocol/`](../../docs/protocol/)。

- 包名与目录一致：`usir/p2p/v1/frame.proto` 的包是 `usir.p2p.v1`，CI 检查。
- 不兼容的改动升版本目录（`v2`），两个版本并存一段时间。
- 握手（建议 Noise NNpsk0）、预共享密钥的来源和前言的写法由 WP5 定，G1 的安全评审确认后冻结。
- Rust 端用纯 Rust 的 Protobuf 编译器生成类型，不依赖 `protoc`；CI 用 `grpcio-tools` 里的编译器检查文件能编译。
- 测试向量放在 `contracts/testvectors/p2p/`，由 WP5 补。

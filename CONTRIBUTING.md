# Contributing to Counting

[Share a use case](https://github.com/W-World-Labs/counting-rust/issues/new?template=showcase.md) or [open a bug report](https://github.com/W-World-Labs/counting-rust/issues/new). For bugs, include the version, OS, deployment mode, smallest reproduction, expected result and actual result. Keep sensitive details out of public issues. Follow [SECURITY.md](SECURITY.md) for vulnerabilities.

## Help a first-time user

Try the [English](README.md) or [Chinese](README.zh-CN.md) guide on a clean install. If a step is confusing, quote the step and suggest a replacement. For screenshots, use the disposable report below. You can also help by improving translations or adding a minimal integration example.

## Check a change

Run from the repository root with Rust and Python 3 installed. The final integration test also needs a local Redis installation.

```sh
cargo test --locked
cargo build --locked
python3 examples/first_report.py ./target/debug/counting-rust --check
python3 test/standalone.py ./target/debug/counting-rust
python3 test/rust.py
```

For pull requests, describe the user-visible change and the checks you ran. Update both quick starts if the steps changed. Use synthetic data for report permissions and error redaction tests.

## 贡献指南

提交前运行 cargo test --locked、cargo build --locked、python3 test/standalone.py 和 python3 test/rust.py。Redis 模式的集成测试依赖本机 Redis。请使用虚构数据验证报告授权与错误脱敏，勿提交配置、证书、密钥或访问日志。

欢迎从修正入门步骤、翻译或补充接入示例开始。修改入门流程后请同步中英文说明，并运行上面的示例检查。

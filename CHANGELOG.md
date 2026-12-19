# Counting Rust

## 2.0.0 · 2026-12-19

- First stable release. Run `./counting-rust standalone` for the embedded dashboard and a local redb database. No setup command, Redis, external Lua interpreter or web server is required.
- The same executable retains the existing Redis HTTP and CGI modes. Standalone uses its own data directory. It does not import or synchronize Redis data.
- 首个正式版提供 Linux x86_64、Linux ARM64 和 macOS 通用二进制，附 SHA-256 校验文件。
- 单机模式将请求日志、报告、授权、在线峰值和脱敏错误样本保存在本地。可选的 IP 索引和地图需单独安装。
- 升级已有 Redis 实例请保留原配置和启动参数，不要重复运行 `init`。切换单机模式前请阅读 README 的备份和隔离说明。

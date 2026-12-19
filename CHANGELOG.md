# Counting Rust

## 2.2.0 · 2026-12-19

- Standalone now runs counting, time series, reports, presence, permissions and error telemetry in native Rust. The embedded Lua interpreter and its build dependencies have been removed. Redis still executes the shared script on the server.
- The local writer receives structured dimensions directly. The homepage reuses its static template while keeping the nonce and session unique per request.
- 本地存储沿用原有 redb 键格式和恢复日志。升级前请停服并备份整个目录。默认每秒刷盘，需同步持久化时设置 `COUNTING_REDB_SYNC=always`。
- 性能表格见 GitHub Release。不同系统、文件系统和并发下的成绩会有差异。

## 2.1.0 · 2026-12-19

- Standalone now serves reads from in-memory changes and checkpoints them in the background. It appends a recovery journal before acknowledging requests. Keep the entire private data directory together.
- The default changed from synchronous commits to `COUNTING_REDB_SYNC=everysec`. Power loss can lose recent writes. Use `COUNTING_REDB_SYNC=always` for synchronous commits before acknowledgement.
- Both Rust backends now update homepage counters and the request ledger together. Image counting stays atomic. Redis deployments keep their configured AOF policy.
- 新增后台批量落盘、进程异常退出恢复和正常停服排空。升级前请停服备份。严格同步模式、恢复文件与降级步骤见 README。

## 2.0.0 · 2026-12-19

- First stable release. Run `./counting-rust standalone` for the embedded dashboard and a local redb database. No setup command, Redis, external Lua interpreter or web server is required.
- The same executable retains the existing Redis HTTP and CGI modes. Standalone uses its own data directory. It does not import or synchronize Redis data.
- 首个正式版提供 Linux x86_64、Linux ARM64 和 macOS 通用二进制，附 SHA-256 校验文件。
- 单机模式将请求日志、报告、授权、在线峰值和脱敏错误样本保存在本地。可选的 IP 索引和地图需单独安装。
- 升级已有 Redis 实例请保留原配置和启动参数，不要重复运行 `init`。切换单机模式前请阅读 README 的备份和隔离说明。

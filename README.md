# Counting · Rust

[PHP](https://github.com/W-World-Labs/counting-php) · [Node.js](https://github.com/W-World-Labs/counting-nodejs) · [Rust](https://github.com/W-World-Labs/counting-rust)

在网页或 Markdown 中放一张 1×1 透明图片，就能统计访问量、来源和在线趋势。私密报告还可以接收应用错误，按错误类型查看脱敏堆栈。服务自托管，界面支持简体中文与英文，时间使用 UTC。

- **访问分析**　按项目、统计点和来源查看 PV、估算 UV、在线峰值、浏览器与设备。
- **性能监控**　查看请求速率、分阶段耗时和 P50、P95、P99。记录方式与保留范围见 [SECURITY.md](SECURITY.md)。
- **可选离线数据**　安装本地索引后可查看地区、ASN 与网络类型估计。基础计数无需下载地图和 IP 数据库。

Single executable with an embedded dashboard and redb. [Download](https://github.com/W-World-Labs/counting-rust/releases/latest), extract and run `./counting-rust standalone`. Open http://127.0.0.1:8080. No Redis required.

![Counting 访问分析](docs/dashboard.png)

## Standalone 快速开始

[下载最新正式版](https://github.com/W-World-Labs/counting-rust/releases/latest)的系统压缩包和 `SHA256SUMS`。Linux 选择 x86_64 或 aarch64，macOS 通用包支持 Apple 芯片和 Intel。用 `shasum -a 256 文件名` 或 `sha256sum 文件名` 比对摘要。解压后在可写的私有目录中运行以下命令。

```sh
./counting-rust standalone
```

打开 [http://127.0.0.1:8080](http://127.0.0.1:8080)。访问 [/a/demo.gif](http://127.0.0.1:8080/a/demo.gif) 后打开 [/r/demo](http://127.0.0.1:8080/r/demo) 看结果。需要密码时先在首页创建私密项目，首次直接访问图片会创建公开项目。

- 一个可执行文件内含双语前端、HTTP 服务和 redb。Standalone 直接在 Rust 中处理统计和权限，不依赖 Redis、Node.js、Python 或 Lua。IP 索引和地图按需另装，见[离线数据](docs/SETUP.md)。
- 首次运行自动创建工作目录下的 `counting-data/counting.redb`，密钥也保存在库内。以后从同一目录启动，或固定 `COUNTING_DATA` 为私有目录的绝对路径。不要把数据库放在公开目录或提交到 Git。
- 默认只监听本机。用 `PORT=9090 ./counting-rust standalone` 改端口。公网使用下文的 HTTPS 反向代理，设置 `COUNTING_ORIGIN=https://stats.example.org` 并换成自己的域名。查看命令和版本可运行 `--help`、`--version`。
- 一份库限一个常驻进程，使用本地磁盘。单个写入线程每批取出最多 64 个已排队的操作，有请求立即处理，不等待凑满，成功追加恢复日志或同步提交数据库后才返回请求 ID。明细滚动保留 5 万条，聚合可持续增长。请监控磁盘余量和 503。UV 采用 1024 个寄存器的 HyperLogLog 估算。
- 备份或升级时先停服，将整个数据目录安全复制到别处。恢复时停服，在空目录还原备份，确保目录权限 0700、数据库权限 0600，指定该目录重启并核对报告。数据库没有加密，备份也需要访问控制。
- 单机数据与 Redis 相互独立，不会自动迁移、同步或在故障时互相切换。跨语言共享和 CGI 使用 Redis 模式。

## 2.2 持久化与升级

### Linux CPU 与 NUMA

Standalone 在创建工作线程和打开数据库前选择 CPU。无需安装 numactl。CGI 和 Redis 模式保留原有线程设置。

- `COUNTING_NUMA=auto` 是 Linux 默认值。多节点机器从允许的内存节点中选择可用逻辑 CPU 数最多的节点，相同时选择编号最低者。只绑定进程原本允许的 CPU 子集。单节点保留现有亲和性。系统不允许自动配置时继续启动并输出提示。
- `COUNTING_NUMA=1` 手动指定节点 1。节点不存在、被限制或没有可用 CPU 时启动失败。使用 `COUNTING_NUMA=off` 可完全沿用外部调度。选择节点后优先在本地分配新内存，保留已有内存策略。系统可能拒绝修改内存策略或回退到其他节点，启动日志中 `memory=inherited` 表示沿用原策略。
- `COUNTING_HTTP_WORKERS` 可设为 1 到 64，实际值受可用并行度限制。Linux 默认最多 4 个，其他平台默认最多 2 个。优先在实际流量下对比 2 和 4 个线程的吞吐和 P99。redb 保持单写入线程，工作线程数无需与 CPU 数相等。
- Standalone 启动时按可用并行度减一、每 64 MiB 页缓存预算一个线程、最多 8 个线程三者的最小值创建分片线程池。启动日志中的 `shard_workers` 为初始配置值，0 表示串行。内存预算只用于选择线程数，每个分片无需单独分配缓存。
- 单个项目也可并行。已排队的纯流量批次达到 8 条时，按项目、来源、追踪点分别并行计算访问维度和访客状态。每组按原顺序处理。首次初始化在线统计、过期清理、读取报告、权限变更和小批次沿用串行路径。写入线程依次执行授权、限流和请求编号，合并所有分片后统一提交，任一分片失败则整批不确认。数据库格式和恢复日志格式不变。
- Linux musl 构建静态链接 mimalloc（MIT，见 docs/mimalloc.license），编译需要目标平台的 C 工具链。通用 x86_64 构建保留 Intel 与 AMD 的兼容路径，SHA-256 由 sha2 在运行时选择支持的指令。请勿向未知 CPU 分发针对本机构建的专用二进制。

### 自适应调优

Standalone 默认启用 `COUNTING_AUTOTUNE=on`。指定 `COUNTING_HTTP_WORKERS`、设置 `COUNTING_AUTOTUNE=off` 或可用分片线程少于 2 个时使用固定配置。Redis 和 CGI 模式保持原样。启动命令示例为 `COUNTING_AUTOTUNE=off ./counting-rust standalone`。

- 服务根据实际并发、图片流量占比、吞吐和处理耗时 P99 选择组合。计时从 HTTP 处理器开始，包含任务转交、请求体、业务处理和入库等待，不包含请求进入处理器前的排队或响应传输。应用 P99 与客户端 P99 应分别观察。
- 主运行时一直负责网络，也能直接处理请求。另一组预建工作线程可以接手新请求，原请求继续执行。聚合线程池在批次间切换。两个 HTTP 执行选项和两个分片选项最多组成四组。线程数表示当前处理请求或处理批次的池大小，预建的备用线程也会占用系统资源。常见 Linux 配置是 4 或 8 个 HTTP 工作线程配 8 或 4 个分片线程，较小主机可能是 4 或 2 配 3 或 1。线程数不限制客户端并发。
- 只测真实流量。每窗至少 1,024 次完成，通常为 250 毫秒，达到 32,768 条提前结算。2 秒内样本不足时回到初始组合。首窗预热，平均在途数低于 2 时不试探。比较期间负载或图片占比明显变化时重新测量。
- 吞吐提高超过 5% 且 P99 增幅不超过 5%，或 P99 降低超过 10% 且吞吐下降不超过 5%，才采用候选。P99 增幅超过 40% 或吞吐下降超过 25% 时中止试探。正常选定后保持 30 秒再评估。当前配置出现服务端错误时退回初始组合并暂停搜索。试探阶段可能增加尾延迟，严格延迟预算建议用同机实测过的固定配置。
- 标准错误中的 `Counting tune` 只记录决策、线程数、吞吐与微秒级 P99。前一窗口对应 `from_http` 和 `from_shards`，下一配置对应 `http` 和 `shards`。重启重新学习。调优器不发送探测请求，不改变明细保留上限、写入队列、恢复日志或刷盘策略。

### 提交与恢复

默认 `COUNTING_REDB_SYNC=everysec`。首页和图片各用一次操作更新 PV、聚合和请求明细。内存合并同一键的多次修改，查询可立即读取最新状态。后台约每秒将变更提交到 redb，恢复日志达到启动时计算的阈值后提前提交。写入跟不上时服务会等待，避免无限积压。

- 图片按项目、统计点和来源分别维护在线人数。每批首次访问该范围时扫描在线成员并清理过期项，同批后续访问按访客原有时间更新人数，批次结束后释放缓存。PV 和请求明细逐条写入，首页多标签心跳独立处理。
- Linux 启动时取系统可用内存与可见 cgroup v2 各级剩余额度的最小值，按 `COUNTING_INSTANCES` 均分（默认 1，同机共用额度的多实例请设实际数量）。每实例的四分之一用于按需增长的 redb 页缓存上限，十六分之一作为恢复日志提前提交阈值（8–256 MiB）。可用 `COUNTING_REDB_BATCH_MIB` 手动指定该阈值。无法识别内存时单实例沿用 1 GiB 页缓存上限和 64 MiB 阈值。启动后不自动重算，调整配额请重启。严格同步提交不使用日志阈值。页缓存上限不代表进程 RSS 上限。
- 按项目分区时每个实例必须持有独立数据库，按同一项目稳定路由。单进程内自动分片计算，跨库路由由部署方配置，不合并不同数据库中的在线人数和访客。发布说明分别列出当前构建的配置，以及 [多核参考测试](docs/SCALING.md)。
- 打开 `/performance` 或 `/r/demo?performance=1` 查看慢请求诊断。每类最多 256 个样本，可切换 1、4、16、64、256 ms 阈值（含边界）。累计耗时按阶段均值乘有效样本数排序，波动按至少 20 个样本的 P95 与 P50 之差排序。二者覆盖整个样本窗口。少于 3 条时不显示诊断。统计截止日志提交前，单次请求可在响应头 `Server-Timing` 查看 `ledgercommit` 和 `full`。

- 普通请求成功前会向本地 `counting.wal` 追加带完整性校验的变更。此时操作系统可能仍在缓存写入。进程被强制终止后，下次启动会先恢复 `counting.flushing` 和 `counting.wal`，再开放 HTTP 服务。不要手动删除这两个文件。它们可能包含与数据库相同的敏感信息。
- 突然掉电或整机崩溃可能丢失最近约一秒的数据。繁忙或故障磁盘可能延长这个窗口。需要在每批响应前等待 redb 持久化时，使用 `COUNTING_REDB_SYNC=always ./counting-rust standalone`。创建项目、调整统计点、授权、锁定和令牌变更始终等待同步提交。
- 完整日志帧校验失败时启动中止。写入或后台提交失败时检查标准错误、HTTP 503 和 X-Request-Lost，保留整个目录供恢复。请先解决磁盘问题再重启。
- 从 2.0 或 2.1 升级前，先停服并备份整个目录。沿用原目录即可。2.0 默认同步提交，升级后如需保留此前的持久性请选择 `always`。使用 SIGTERM 或 Ctrl+C 让 2.2 排空请求并完成最后一次提交。降级前须用 2.2 完成恢复和正常停服，2.0 不会重放恢复日志。

## 源码构建

macOS 或 Linux 需要 Rust 1.98 或兼容工具链及平台链接器。独立源码包在根目录运行以下命令。

```sh
cargo test --locked
cargo build --release --locked
python3 test/standalone.py ./target/release/counting-rust
./target/release/counting-rust standalone
```

Python 3 仅用于测试及重新生成前端。预编译包可直接运行。

## Redis 共享模式

本模式需要 Redis 6.2 及以上，继续使用 Redis 服务器执行共享 Lua 脚本。Rust 二进制不再嵌入 Lua 解释器。先使用上面的构建命令生成程序，或将下文的 `./target/release/counting-rust` 换成已下载的可执行文件路径。

```sh
export COUNTING_DATA="$HOME/counting-data"
export COUNTING_ORIGIN=https://stats.example.org
export PORT=8080
mkdir -m 700 "$COUNTING_DATA"
```

请替换为自己的 HTTPS 域名，不带路径和尾斜线。用相同系统账号启动专用 Redis。正式环境请使用服务管理器，以下为前台示例。

```sh
redis-server --port 0 --dir "$COUNTING_DATA" \
  --unixsocket "$COUNTING_DATA/redis.sock" --unixsocketperm 700 \
  --appendonly yes --appendfsync everysec --maxmemory-policy noeviction
```

在设置好上述环境变量的终端中，仅对全新空库运行一次 `./target/release/counting-rust init`。已有实例请直接使用原密钥、原目录与原 Redis。运行 `./target/release/counting-rust` 启动服务。

| 环境变量 | 用途 |
| --- | --- |
| COUNTING_ORIGIN | 必填，外部 HTTPS 源 |
| COUNTING_DATA | 必填，私有目录绝对路径，权限 0700，内含权限 0600 的 presence.key |
| COUNTING_REDIS_SOCKET | 默认使用数据目录下的 redis.sock，可指定其他 Unix socket 绝对路径 |
| PORT | 默认 8080，HTTP 仅监听 127.0.0.1 |
| COUNTING_TRUST_PROXY | 默认关闭。仅当本机代理覆盖 X-Real-IP、且本机其他进程可信时设为 1，否则统计使用连接地址 |

在已启用 HTTPS 的 Nginx 站点中可使用以下配置。不要把数据目录或源码作为网站根目录。

```nginx
location / {
    proxy_pass http://127.0.0.1:8080;
    proxy_set_header Host $http_host;
    proxy_set_header X-Real-IP $remote_addr;
}
```

更新可选索引后重启服务。服务端对堆栈仅保留可识别的函数名、文件名与行列号。运行集成测试需 Python 3，先执行 `cargo build --locked`，再运行 `python3 test/rust.py`。测试自动使用临时 Redis。

## 共享主机上的 CGI 模式

可执行文件检测到 GATEWAY_INTERFACE 时使用标准 CGI。每个请求启动一次进程，无需常驻服务或其他语言运行时。与常驻 HTTP 模式相比，响应时间还包括 Web 服务器启动程序的成本。

1. 确认主机允许当前账户执行原生 CGI，支持对应 CPU 和操作系统。先按上文准备 Redis 和密钥。
2. 若服务器会过滤环境变量，在网站目录之外创建权限为 0600 的配置文件，内容如下。所有路径和域名均需自行填写。密钥保存在私有目录内。
3. 编译时通过 COUNTING_CGI_CONFIG 指定该文件在目标服务器上的绝对路径。例如 `COUNTING_CGI_CONFIG=/srv/counting/config.json cargo build --release --locked`。路径会编译进二进制，文件内容在运行时读取。不要公开自己的编译产物。
4. 将程序安装到已启用 CGI 的目录，设为仅所有者可写、可执行，确保脚本不会作为静态文件下载。配置站点 HTTPS 和路径重写，使所有路由进入 CGI，保留 REQUEST_URI、HTTPS、HTTP_HOST、REMOTE_ADDR。若服务器支持传递环境变量，可直接设置相同的三个变量。

```json
{
  "COUNTING_ORIGIN": "https://stats.example.org",
  "COUNTING_DATA": "/srv/counting/data",
  "COUNTING_REDIS_SOCKET": "/srv/counting/data/redis.sock"
}
```

Rust 用只读内存映射加载索引。更新时请将新文件写到同一文件系统的临时路径，校验后使用原子重命名替换。禁止直接截断或覆盖映射中的文件。常驻模式还需要重启以加载新文件。

## Release benchmark

在独立源码仓库根目录执行下列命令。基准测试另需 Python 3.9+、Node.js 20+、redis-server 和 redis-cli，均只用于测试。程序会使用临时目录、随机本机端口和独立的 Redis Unix socket。

```sh
cargo build --release --locked --bin counting-rust --example verify_ledger
python3 test/release.py
python3 scripts/benchmark.py target/release/counting-rust target/release/examples/verify_ledger Benchmark.md
```

每次推送正式版本标签（如 `v2.3.0`）时，GitHub Actions 的 **Release benchmark** 会用该标签的源码构建 Rust 服务，测首页与图片在 1、10、32 并发下的吞吐和延迟。每种模式测三轮。重启存储并核对所有请求 ID、方法、路径、状态码和 PV 后，工作流才会创建或更新草稿中的 Benchmark 表格。原有说明会保留。分支上手动运行只生成测试报告。

发布者上传三个系统压缩包和 `SHA256SUMS`，确认草稿后运行 `gh workflow run release-benchmark.yml --ref v2.3.0 -f publish=true`，将示例标签换成待发布版本。工作流复测、下载校验压缩包并更新表格，任何一步失败均不会通过该工作流发布。已发布的版本不会自动改写。直接在 GitHub 网页手动发布会绕过这项检查。

## 仪表盘与接口

本仓附带构建好的 `src/shared/ui.json`，不含运行配置和访问数据。改动页面、样式或翻译后，在项目根目录运行 `python3 scripts/prepare.py --bundle` 并提交更新后的前端包。Node.js 重启服务以加载变更，Rust 重新编译。界面提供简体中文和英文，切换语言不会重新记录 PV。

| 路径 | 行为 |
| --- | --- |
| `GET /api/data/overview`、`GET /api/data/performance` | 读取首页与性能数据，不增加 PV |
| `GET /api/data/r/{id}` | 报告数据，支持 point、source 和 performance。私密报告需要本站会话 |
| `POST /api/presence` | 同源心跳。前端通过 X-Counting-Tab 传入 32 位小写十六进制随机值，X-Counting-Presence 使用 pulse 或 leave |
| `GET /api/ip`、`GET /api/ip?ip=8.8.8.8` | 查询本次连接或单个公网 IPv4、IPv6。位置和网络类型均为估算。每分钟每来源 60 次、全站 1200 次，超过返回 429 |
| `GET /api/ip/credits` | 离线数据来源和许可 |

首页每 12 秒发送可见心跳，同一浏览器会话的标签页合并，最后一个标签隐藏或离开时下线，断线 36 秒过期。禁用 Cookie 时按 IP 和浏览器估算。图片只按最近 60 秒请求估算活跃量。IP 质量根据 ASN、代理与 VPN 数据提供线索，不能据此认定滥用。

只缓存带哈希的 JS、CSS 和公开地图。不要缓存计数图片、仪表盘文档、报告和 JSON API。应用在发送正常响应前确认数据库日志写入，成功后返回 X-Counting-Id。日志写入失败返回 503。请监控 X-Request-Lost 并检查存储容量。日志流近似保留最近 5 万条。浏览器缓存命中和上游直接拦截的请求不会到达应用。代理日志可能记录查询串，请按需关闭。多个实例共享同一个专用 Redis 和私有数据目录时，沿用已有 presence.key，禁止重复初始化。报告口令可跨站验证，登录 Cookie 限当前主机。

### 可选的全球城市数据

从 [DB-IP City Lite](https://db-ip.com/db/download/ip-to-city-lite) 下载 CSV gzip，设置 ARCHIVE、CSV_SHA1（解压后校验值）和 COUNTING_DATA。用服务账号在私有目录内构建，每月更新时最后替换清单。

```sh
python3 scripts/build_city.py "$ARCHIVE" "$CSV_SHA1" "$COUNTING_DATA/stage"
mv "$COUNTING_DATA"/stage/*.bin "$COUNTING_DATA/"
mv "$COUNTING_DATA/stage/city-index.json" "$COUNTING_DATA/"
rmdir "$COUNTING_DATA/stage"
```

数据经过区间编码与地名去重，按 [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) 使用。展示结果的页面须保留 [IP Geolocation by DB-IP](https://db-ip.com/) 链接。未安装索引时 IP 查询返回 503，首页和图片仍正常计数。

按 [配置指南](docs/SETUP.md) 安装基础地图与网络库。在私有构建目录准备 100000.json 和 [Natural Earth Admin 1](https://www.naturalearthdata.com/downloads/10m-cultural-vectors/10m-admin-1-states-provinces/) 的 10m GeoJSON（命名为 regions.json）。安装 Shapely 2 后运行项目的 scripts/map_regions.py，将 regions.bin、regions-index.json 一起安装到 COUNTING_DATA。每个统计范围最多保留 1024 个海外行政区与城市计数字段，每项满 3 次才展示。

## 第一个报告

1. 选择「创建报告」，输入标识并决定是否设置密码。可见性在创建后固定。
2. 复制报告中的 HTML 或 Markdown，放进页面。图片本身为 1×1 透明 GIF。
3. 在「打开报告」中输入标识。中国地图与离线网络数据需要另外安装，见[配置说明](docs/SETUP.md)。
4. 在私密报告中可选用「错误遥测」。写入令牌只显示一次。详见[错误接入](docs/ERRORS.md)。

**请先创建私密报告，再嵌入图片。** 未注册的标识首次被请求时会产生公开统计。公开报告允许任何知道链接的人查看。缓存、图片代取、预加载和自动请求都会影响结果。

| 路径 | 功能 |
| --- | --- |
| GET / | 首页分析，刷新计入首页 PV |
| GET /a/{project}.gif | 统计项目图片访问 |
| GET /a/{project}/{point}.gif | 统计命名页面 |
| GET /r/{project} | 查看报告，可用 point 和 source 筛选 |
| GET /performance | 查看当前实例的响应时间和吞吐 |
| POST /error | 提交结构化错误和可选脱敏样本 |

## 嵌入示例

先创建项目，将下方域名和 my-project 换成自己的值。浏览器允许时，服务从 Referer 提取来源域名。来源缺失时归入未提供，来源页面的路径和查询参数不会用于来源分组。

```html
<img src="https://stats.example.org/a/my-project.gif" width="1" height="1" alt="">
```

```markdown
![访问统计](https://stats.example.org/a/my-project/docs.jpg)
```

第二个例子将访问归入 docs 统计点，私密项目需先在报告中创建该点。两种后缀均返回透明 GIF。报告地址为 /r/my-project。访问统计受浏览器缓存、图片代理和自动化请求影响，不代表精确人数。

## 数据边界

服务会记录进入应用的请求元数据，包括 IP、浏览器信息、来源域名和响应耗时。部署前请向访问者说明收集目的与保留范围。报告密码限制读取，数据库和备份仍需妥善保护。请求流滚动保留约 5 万条。代理或 Web 服务器在应用入口前拒绝的请求无法由此服务记录。数据库不可用时应检查 503 和 X-Request-Lost，勿将日志视为永久审计档案。

参阅[安全说明](SECURITY.md)、[贡献指南](CONTRIBUTING.md)和[第三方来源](docs/NOTICES.md)。项目自有代码采用 [MIT](LICENSE)。

# Counting · Rust

[PHP](https://github.com/W-World-Labs/counting-php) · [Node.js](https://github.com/W-World-Labs/counting-nodejs) · [Rust](https://github.com/W-World-Labs/counting-rust)

在网页或 Markdown 中放一张 1×1 透明图片，就能统计访问量、来源和在线趋势。私密报告还可以接收应用错误，按错误类型查看脱敏堆栈。服务自托管，使用 Redis 保存数据。界面为中文，时间使用 UTC。

- **访问分析**　按项目、统计点和来源查看 PV、估算 UV、在线峰值、浏览器与设备。
- **性能监控**　查看请求速率、分阶段耗时和 P50、P95、P99。记录方式与保留范围见 [SECURITY.md](SECURITY.md)。
- **可选离线数据**　安装本地索引后可查看地区、ASN 与网络类型估计。基础计数无需下载地图和 IP 数据库。

![Counting 访问分析](docs/dashboard.png)

Rust 独立 HTTP 服务，使用 Axum、Tokio 和 Redis。编译和运行无需 Node.js、npm 或 PHP。前端模板和 Redis Lua 脚本编译进可执行文件。服务只监听 127.0.0.1，使用本机 HTTPS 反向代理对外服务。

## 构建与启动

在 macOS 或 Linux 上使用 Rust 1.98 或兼容工具链、Redis 6.2 及以上。以下命令从解压目录执行。

```sh
cargo test --locked
cargo build --release --locked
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

服务会记录进入应用的请求元数据，包括 IP、浏览器信息、来源域名和响应耗时。部署前请向访问者说明收集目的与保留范围。报告密码限制读取，Redis 和备份仍需妥善保护。请求流滚动保留约 5 万条。代理或 Web 服务器在应用入口前拒绝的请求无法由此服务记录。Redis 不可用时应检查 503 和 X-Request-Lost，勿将日志视为永久审计档案。

参阅[安全说明](SECURITY.md)、[贡献指南](CONTRIBUTING.md)和[第三方来源](docs/NOTICES.md)。项目自有代码采用 [MIT](LICENSE)。

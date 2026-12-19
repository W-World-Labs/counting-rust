# Counting

**[在线体验 Counting](https://w-world-labs.github.io/counting-rust/)** · [平台接入教程](docs/INTEGRATIONS.zh-CN.md) · [English](README.md)

**给网站、博客和 Markdown 文档加一张透明图片，就能在自己的服务器上看访问统计。** 你可以比较不同教程的阅读量，了解读者从哪里来，查看活跃高峰出现的时间。

选择安装教程或常见问题，模拟访问、复制代码、导出统计卡片。演示使用虚构数据，不发送计数请求。

[![GitHub Stars · Counting](https://w-world-labs.github.io/counting-rust/github.zh-CN.svg)](https://github.com/W-World-Labs/counting-rust/stargazers)

[给你的 README 添加动态卡片](docs/GITHUB-CARD.zh-CN.md) · 在首页输入仓库和公开项目即可生成 Markdown，无需 Actions。请使用 main 源码版。

[下载程序](https://github.com/W-World-Labs/counting-rust/releases/latest) · [部署与运维](OPERATIONS.md) · [分享使用案例](https://github.com/W-World-Labs/counting-rust/issues/new?template=showcase.md) · [MIT](LICENSE)

一个 Rust 可执行文件，内含中英文仪表盘和 redb 数据库。图片计数无需页面脚本，独立运行无需安装 Redis。

![Counting 仪表盘，展示访问量、独立访客估算与在线趋势](docs/dashboard.png)

## 先看到第一条访问

1. 在[下载页](https://github.com/W-World-Labs/counting-rust/releases/latest)选择 Linux x86_64、Linux ARM64 或 macOS 通用包，同时下载 `SHA256SUMS`。用 `shasum -a 256 压缩包文件名` 核对摘要，解压后在程序所在目录运行以下命令。

   ```sh
   ./counting-rust standalone
   ```

2. 打开[本机首页](http://127.0.0.1:8080/)，另开一个终端请求一次图片。

   ```sh
   curl -fsS -o /dev/null http://127.0.0.1:8080/a/demo/docs.gif
   ```

3. 打开 [demo 报告](http://127.0.0.1:8080/r/demo)。全新项目应显示 **1 次访问**。再运行一次 curl，刷新报告应变成 **2 次**。首页统计 Counting 自身的访问，项目图片的数据在对应报告里。

> **希望只有自己能看？** 请先在首页选择「创建报告」，用新的项目标识设置密码，再创建所需统计点。未注册的标识首次收到图片请求就会生成公开统计，创建后不能切换可见性。

## 用八次访问认识项目、统计点和来源

把仓库里的 [first_report.py](examples/first_report.py) 下载到程序旁边，运行下面的命令。只有这个可选演示需要 Python 3。

```sh
python3 first_report.py ./counting-rust
```

打开终端打印的报告地址，先看项目总量 **8**，再切换统计点或来源。

| 统计点 | 模拟来源 | 访问量 |
| --- | --- | ---: |
| docs | example.org | 5 |
| blog | example.com | 3 |

演示只访问本机，使用独立临时数据库。按 Ctrl+C 结束并清理数据。

## 接入自己的网站

按[部署指南](OPERATIONS.md)配置 HTTPS 反向代理和 `COUNTING_ORIGIN`。将示例中的 `stats.example.org` 换成你的统计域名，`manual` 换成项目标识。公开页面不能用本机回环地址。

在安装教程的 HTML 里加入下面的计数图片。

```html
<img src="https://stats.example.org/a/manual/install.gif" width="1" height="1" alt="">
```

在常见问题的 Markdown 里加入下面的计数图片。

```markdown
![](https://stats.example.org/a/manual/faq.gif)
```

打开 `https://stats.example.org/r/manual` 比较 `install` 和 `faq` 两个统计点。只想看总量时，用 `/a/manual.gif` 即可。需要接收应用报错时，参阅[私密报告错误接入](docs/ERRORS.md)。

## 常见问题

| 现象 | 原因与处理 |
| --- | --- |
| 图片是空白的 | 图片是 1×1 透明 GIF。可通过[报告 JSON](http://127.0.0.1:8080/api/data/r/demo)核对计数。 |
| 刷新后计数没变 | 图片代理、缓存或拦截插件可能挡住新请求。先用 curl 直连验证，并关闭计数图片、报告和 API 的代理缓存。 |
| 看不到来源 | 浏览器可能省略 Referer。指定来源域名在当前范围内满 3 次才可单独筛选，未达到时可能返回 404。 |
| 访问量高于实际人数 | 机器人、预览和预加载也会请求图片。UV 和最近 60 秒的图片活跃人数都是估算值。 |
| 重启后数据不见了 | 默认数据目录是当前工作目录下的 `counting-data`。从原目录启动，或用 `COUNTING_DATA` 固定私有目录绝对路径。升级前先停服并备份整个目录。 |

**隐私与留存**　报告展示汇总值，服务端仍记录 IP、浏览器、来源域名和耗时，明细约保留最近 5 万条，聚合数据可长期保留。请向访客说明收集目的与范围，按需取得同意。报告密码仅限制读取，数据库和备份需要单独保护。默认后台提交，异常断电可能丢失近期写入。详见[安全说明](SECURITY.md)。

## 和社区一起改进

欢迎[分享使用案例](https://github.com/W-World-Labs/counting-rust/issues/new?template=showcase.md)，聊聊你如何划分统计点、看完报告做了什么调整。公开截图请用演示数据，移除真实 IP、令牌、私密链接和日志。

[反馈问题](https://github.com/W-World-Labs/counting-rust/issues/new) · [参与贡献](CONTRIBUTING.md) · [性能实测](docs/SCALING.md) · [离线 IP 数据](docs/SETUP.md) · [PHP](https://github.com/W-World-Labs/counting-php) · [Node.js](https://github.com/W-World-Labs/counting-nodejs)

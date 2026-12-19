# 在 GitHub README 显示动态统计卡片

先从 [main 构建 Counting Rust](../OPERATIONS.md#源码构建)，通过公网 HTTPS 提供服务。动态 SVG 接口在 v2.4.0 之后加入。[在线演示](https://w-world-labs.github.io/counting-rust/)只生成示例链接。

1. 在 Counting 首页点击 **GitHub README**。也可以直接进入公开报告，在生成嵌入代码的区域选择统计点。
2. 粘贴公开仓库地址，例如 `https://github.com/W-World-Labs/counting-rust`，填入公开统计项目标识。统计点留空就展示全站数据。
3. 点击**生成并复制 Markdown**，确认预览后粘贴到 README。无需配置 GitHub Actions、上传图片或提供个人令牌。

假设你的 Counting 域名是 `stats.example.org`，项目标识为 `manual`，生成的链接如下。

```md
[![Counting · W-World-Labs/counting-rust](https://stats.example.org/card/manual.svg?repo=W-World-Labs/counting-rust&lang=zh-CN)](https://stats.example.org/r/manual)
```

卡片展示 GitHub Star 数、网站估算访客和浏览量。点击可打开原报告。仓库和项目由填写者选择，卡片不验证二者的归属关系。网站上仍需保留统计图片。卡片请求单独记入请求日志，不增加网站浏览量。

## 接口

`GET /card/{项目}.svg?repo=组织/仓库&point=docs&lang=zh-CN`

查询参数中只有 `repo` 必填。语言可选 `zh-CN` 或默认的 `en`。参数错误返回 400。项目或统计点不存在、项目受密码保护时统一返回 404，即使浏览器已登录也一样。

Counting 只查询 GitHub 公开仓库 API。Star 成功后缓存一小时，失败后等待五分钟再试。单个进程或共享 Redis 数据库每小时最多发起 48 次新查询。GitHub 不可用、仓库私有或额度耗尽时，Star 显示「—」。每次请求到达源站都会读取最新的网站统计。完整 SVG 允许缓存五分钟，GitHub 图片代理也可能延迟更新。

匿名 API 额度不足时，运营者可在服务环境中设置 `COUNTING_GITHUB_TOKEN`，使用仅能读取公开元数据的专用令牌。不要把凭据放进 Markdown 或查询参数。

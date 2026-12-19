# 把 Counting 接到网站和文档

[English](INTEGRATIONS.md) · [在线体验](https://w-world-labs.github.io/counting-rust/) · [中文入门](../README.zh-CN.md)

## 发布前的准备

1. 按[部署指南](../OPERATIONS.md)配置 HTTPS，使用自己的域名替换示例中的 `stats.example.org`。设置 `COUNTING_ORIGIN` 为完整 HTTPS 源，结尾不加斜杠。
2. 点击「创建报告」，用 `manual` 做项目标识，再添加统计点 `install`。若需要私密统计，务必在图片首次加载前设置密码。未注册的项目首次收到图片请求时会生成公开统计。
3. 在报告的「生成嵌入代码」里选择统计点和格式，点击「复制代码」。HTML 和 Markdown 用来嵌入透明 GIF，「图片地址」适用于只接受 URL 的输入框，「报告地址」供读者查看报告。生成代码不会触发计数。
4. 向访客说明[收集的数据](../SECURITY.md)，按需取得同意后再加载图片。站点启用了内容安全策略时，允许 `img-src` 加载你的统计域名。同一页面只选一种方式接入，避免重复计数。

下文示例都对应同一个页面。换到其他页面时，请更换统计点名称。不要把密码、用户标识或令牌写入地址。

## WordPress

在文章末尾添加[自定义 HTML 区块](https://wordpress.org/documentation/article/custom-html/)，粘贴生成的代码，保存后打开发布页。将统计地址排除在图片压缩、懒加载和 CDN 缓存之外。编辑器预览也可能触发计数。

```html
<img src="https://stats.example.org/a/manual/install.gif" width="1" height="1" alt="">
```

## Hugo

参考[短代码文档](https://gohugo.io/templates/shortcode/)，新建 `layouts/_shortcodes/counting.html`。旧项目可能使用 `layouts/shortcodes/`。在模板中固定域名和项目名。

```html
<img src="https://stats.example.org/a/manual/{{ .Get 0 }}.gif" width="1" height="1" alt="">
```

在 Markdown 正文加入以下短代码，运行 `hugo server` 后打开对应页面。

```md
{{< counting "install" >}}
```

## VitePress

在 `docs/install.md` 的页头配置之后插入下方 HTML。[VitePress 用 Vue 渲染 Markdown](https://vitepress.dev/guide/using-vue)，建议把图片放在每篇正文内，避免整个站点在常驻布局中共用同一张图片。

```html
<img src="https://stats.example.org/a/manual/install.gif" width="1" height="1" alt="" />
```

每页选用不同的统计点地址。分别测试直接打开和站内跳转，并在开发者工具中核对图片请求。如果路由切换时没有重新请求图片，就不会增加访问量。

## Astro

参考 [Astro 组件文档](https://docs.astro.build/en/basics/astro-components/)，将下方代码保存为 `src/components/Counting.astro`。

```astro
---
const { point } = Astro.props
---
<img src={`https://stats.example.org/a/manual/${point}.gif`} width="1" height="1" alt="" />
```

在 `src/pages/install.astro` 现有页头中导入组件，在正文中使用一次。

```astro
---
import Counting from '../components/Counting.astro'
---
<Counting point="install" />
```

## Docusaurus 与 MDX

在 `docs/install.mdx` 正文加入自闭合图片标签，参考 [MDX 与 React 文档](https://docusaurus.io/docs/markdown-features/react)。构建后确认远程图片地址未被替换为本地文件。

```jsx
<img src="https://stats.example.org/a/manual/install.gif" width={1} height={1} alt="" />
```

## GitHub README 与 Markdown

在公开报告中点击「分享统计卡片」，下载 PNG 并复制卡片链接。把 PNG 和 README 放到仓库的同一目录，粘贴 Markdown 后一起提交。点击图片可打开原报告。图片仅展示导出时的数据，更新时请替换 PNG。密码保护或按来源筛选的报告没有分享入口。也可以直接贴下面的演示卡片。

```md
[![Counting · 在线演示](https://w-world-labs.github.io/counting-rust/card.zh-CN.svg)](https://w-world-labs.github.io/counting-rust/)
```

### 透明计数图片

复制下方 Markdown 到文档中。[GitHub 会代理外部图片](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/about-anonymized-urls)。统计只覆盖到达 Counting 的请求。缓存命中可能没有新请求，来源位置与浏览器也可能反映代理服务器的信息。

```md
![](https://stats.example.org/a/manual/install.gif)
```

## 验证和分享

- 在浏览器开发者工具的网络面板筛选 `install.gif`，确认图片请求成功。直连 Counting 时，记录成功的响应带有 `X-Counting-Id`。如返回 503，请检查存储空间和服务端日志。
- 打开 `https://stats.example.org/r/manual?point=install` 刷新报告。暂停的统计点会对图片请求返回 410。遇到 404 请核对项目可见性和统计点是否已创建。当前范围内同一来源域名满 3 次才能单独筛选。
- 进入**公开报告**，选择全部来源，打开要分享的统计点，再点「分享统计卡片」。核对预览后下载 PNG，支持系统分享的设备还可以直接发送图片。卡片采用当前报告的数据，与代码生成器选项相互独立。图片包含项目及统计点名称、累计访问、估算访客、在线峰值和 UTC 时间。请使用不含敏感内容的名称。导出后图片不会自动更新。
- 私密报告和按来源筛选的报告不提供卡片导出。可以先在[在线演示](https://w-world-labs.github.io/counting-rust/)中体验，示例卡片带有演示标记。

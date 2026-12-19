# 自动更新的 GitHub README 卡片

[![Counting Stars](https://w-world-labs.github.io/counting-rust/github.zh-CN.svg)](https://github.com/W-World-Labs/counting-rust/stargazers)

卡片读取当前仓库的 Star 数，还可以展示 Counting 公开报告中的网站估算访客和浏览量。打开 README 不会触发网站计数。

1. 将 [github_card.py](../scripts/github_card.py) 复制到自己仓库的 `scripts/` 目录，无需额外安装 Python 包。
2. 要展示网站数据，在仓库的 Actions 变量中添加 `COUNTING_REPORT`，填入公开报告地址，如 `https://stats.example.org/r/manual` 或 `https://stats.example.org/r/manual?point=install`。留空只显示 Star。不要填写凭据。脚本不发送 Cookie，也不跟随重定向。
3. 已经使用 Actions 部署 Pages 的项目，只需在上传前加入下面的 **Render** 步骤，把 `_site` 换成自己的输出目录。如果尚未使用 Pages，选择 GitHub Actions 作为发布源，将完整示例保存为 `.github/workflows/card.yml`，手动运行一次。部署新的 Pages 产物会替换原站点。
4. 替换以下 OWNER 和 REPO。使用自定义域名时，请换成自己的 Pages 地址。点击目标也可以换成公开报告。

```md
[![项目统计](https://OWNER.github.io/REPO/github.zh-CN.svg)](https://github.com/OWNER/REPO)
```

计划每小时更新，任务排队和图片缓存可能造成延迟。请以卡片上的 UTC 时间为准。刷新失败会保留上一次发布的数据。要停止展示网站数据，请删除变量并重新部署，缓存副本可能暂时仍可见。

```yaml
name: README card
on:
  workflow_dispatch:
  schedule:
    - cron: '17 * * * *'
permissions:
  contents: read
  pages: write
  id-token: write
jobs:
  card:
    runs-on: ubuntu-latest
    environment: github-pages
    steps:
      - uses: actions/checkout@v4
        with:
          persist-credentials: false
      - name: Render
        env:
          GH_TOKEN: ${{ github.token }}
          COUNTING_REPORT: ${{ vars.COUNTING_REPORT }}
        run: |
          mkdir -p _site
          python3 scripts/github_card.py _site
      - uses: actions/upload-pages-artifact@v3
        with:
          path: _site
      - uses: actions/deploy-pages@v4
```

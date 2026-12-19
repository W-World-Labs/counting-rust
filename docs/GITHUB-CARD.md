# A dynamic card for your GitHub README

Build Counting Rust from [main](../OPERATIONS.md) and serve it over HTTPS. The SVG endpoint was added after v2.4.0. The [demo](https://w-world-labs.github.io/counting-rust/) generates example links only.

1. On the Counting home page choose **GitHub README**. From a public report, choose a point in the embed generator first if you want a page-specific card.
2. Paste a public repository URL such as `https://github.com/W-World-Labs/counting-rust` and enter your public Counting project ID. Leave **Point** empty for the whole site.
3. Click **Generate & copy Markdown**. Check the preview and paste the snippet into your README. No GitHub Actions, image upload or visitor token required.

For example, if your Counting host is `stats.example.org` and your project is `manual`, the generated Markdown looks like this.

```md
[![Counting · W-World-Labs/counting-rust](https://stats.example.org/card/manual.svg?repo=W-World-Labs/counting-rust)](https://stats.example.org/r/manual)
```

The SVG shows repository Stars plus estimated visitors and page views from Counting. The link opens the report. The person embedding the card chooses the pairing. It does not prove ownership. Keep the tracking image on your website. Card requests enter the request log without incrementing the website's views.

## Endpoint

`GET /card/{project}.svg?repo=owner/repository&point=docs&lang=zh-CN`

Only `repo` is required. Choose `en` (default) or `zh-CN`. Malformed parameters return 400. Unknown projects, unknown points and private projects return 404 even with an authenticated cookie.

Counting only queries the public GitHub repository API. It caches successful Star counts for one hour and backs off for five minutes on failure. Up to 48 fresh lookups per hour per process or shared Redis database are allowed. If GitHub is unavailable, the repository is private or the budget is exhausted, the Star field shows a dash. Website metrics are read on every origin request. Complete SVGs allow five minutes of caching. GitHub's image proxy may delay changes further.

If anonymous API requests are limited, the operator can set `COUNTING_GITHUB_TOKEN` in the service environment using a dedicated token with public metadata access only. Never put credentials in Markdown or query strings.

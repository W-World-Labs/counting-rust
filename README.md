# Counting

**[Open the interactive demo](https://w-world-labs.github.io/counting-rust/)** · [Platform guides](docs/INTEGRATIONS.md) · [简体中文](README.zh-CN.md)

**Self-hosted analytics for websites, documentation and Markdown.** Add one transparent image to a page. Open its report to see which pages get read, where requests come from and when activity peaks.

Choose Install or FAQ, simulate a view, copy an embed snippet and export a PNG. The demo uses synthetic data and sends no tracking requests.

[![GitHub Stars · Counting](https://w-world-labs.github.io/counting-rust/github.svg)](https://github.com/W-World-Labs/counting-rust/stargazers)

[Add an auto-updating card to your README](docs/GITHUB-CARD.md) · Enter a repository and public project on the home page. No Actions needed. Build from main for this feature.

[Download](https://github.com/W-World-Labs/counting-rust/releases/latest) · [Try a sample report](#try-a-sample-report) · [Deployment guide](OPERATIONS.md) · [MIT](LICENSE)

Counting ships as one Rust executable with an English and Chinese dashboard and an embedded redb database. The image works without client-side JavaScript. Redis is optional.

| You want to know | Where to look |
| --- | --- |
| Which guide gets more traffic? | Give each guide a named **point** and compare them in one project. |
| Who sent traffic to the docs? | Filter by referring domain when the browser sends one. |
| How busy is the site right now? | Check recent activity, the peak and its timestamp. |
| Did a deployment slow things down? | Open [Performance](#check-your-installation) for request timings and P50, P95 and P99. |

![Counting dashboard showing page views, estimated visitors and activity over time in Chinese](docs/dashboard.png)

## Count your first view

1. [Download a release](https://github.com/W-World-Labs/counting-rust/releases/latest) and its `SHA256SUMS`. Choose Linux x86_64, Linux aarch64 or macOS universal. Verify the archive with `shasum -a 256 <archive>` and compare the digest. Extract it and run the following in the extracted directory.

   ```sh
   ./counting-rust standalone
   ```

2. Open [the dashboard](http://127.0.0.1:8080/). In a second terminal, request the demo image once.

   ```sh
   curl -fsS -o /dev/null http://127.0.0.1:8080/a/demo/docs.gif
   ```

3. Open [the demo report](http://127.0.0.1:8080/r/demo). On a fresh install, the project has **1 view**. Repeat the command and refresh the report to see **2**. The home dashboard counts visits to Counting itself.

> **Want a private report?** Select **Create report** on the dashboard, choose a fresh project ID and set a password **before the first image request**. The first hit to an unregistered ID creates public statistics. Visibility is fixed. Create named points in the private report before using them.

## Try a sample report

Want data to explore without deploying a site? Download [first_report.py](examples/first_report.py) from this repository and place it beside the executable. This optional example uses Python 3 and its standard library.

```sh
python3 first_report.py ./counting-rust
```

Open the URL printed in the terminal. You should see **8 views** across two points. Filter by `docs` for 5 requests from `example.org`, or `blog` for 3 from `example.com`. The script sends synthetic requests only to a temporary loopback instance. Press Ctrl+C to stop it and remove its data.

## Add Counting to a real site

Serve Counting behind an HTTPS reverse proxy. Set `COUNTING_ORIGIN` to the public origin and keep the data directory private. Replace `stats.example.org` and `manual` below with your domain and project ID. Localhost URLs only work on your own machine.

**HTML** — Put this in your installation guide.

```html
<img src="https://stats.example.org/a/manual/install.gif" width="1" height="1" alt="">
```

**Markdown** — Put a different point in your FAQ.

```markdown
![](https://stats.example.org/a/manual/faq.gif)
```

Open `https://stats.example.org/r/manual` to compare both points. The pattern is `/a/{project}/{point}.gif`. For a single total, use `/a/manual.gif`.

| What you see | What to check |
| --- | --- |
| A blank image | Expected. The image is a transparent 1×1 GIF. |
| No change after a refresh | Image proxies, caches and blockers can prevent new requests. Test with curl. Disable proxy caching for images, reports and APIs. |
| A missing source | The browser may omit the Referer header. A named source needs three hits in the selected scope before filtering works. |
| More views than people | Bots, previews and prefetches can load images. Unique visitors and the 60-second image activity count are estimates. |

## Check your installation

- [Report JSON](http://127.0.0.1:8080/api/data/r/demo) gives the demo count without adding a view. Private reports require a session.
- [Performance](http://127.0.0.1:8080/performance) shows server timings. See [benchmark results and trade-offs](docs/SCALING.md) before changing thread settings.
- Start from the same directory on restart or set `COUNTING_DATA` to an absolute private directory. Stop Counting and back up the entire directory before upgrading. Default background persistence can lose recent writes after a power failure.
- [Operations guide](OPERATIONS.md) covers source builds, HTTPS, Redis, CGI and recovery in Chinese. [Offline IP data](docs/SETUP.md) and [private error reporting](docs/ERRORS.md) are optional.

**Privacy.** Reports display aggregates. The server records IP addresses, browser details, referring domains and timings in a rolling log of about 50,000 requests. Aggregates may persist longer. Disclose collection, obtain consent where required and protect the database and backups. A report password controls access without encrypting stored data. See [security guidance](SECURITY.md).

## Share what you built

[Show your setup](https://github.com/W-World-Labs/counting-rust/issues/new?template=showcase.md) or [report a bug](https://github.com/W-World-Labs/counting-rust/issues/new). Tell us what you measured, which decision the report helped you make and what was confusing. Use synthetic data for screenshots. Keep private URLs, credentials, IPs and logs out of public issues.

[Contribute](CONTRIBUTING.md) · [Changelog](CHANGELOG.md) · [PHP](https://github.com/W-World-Labs/counting-php) · [Node.js](https://github.com/W-World-Labs/counting-nodejs)

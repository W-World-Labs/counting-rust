# Add Counting to your site

[简体中文](INTEGRATIONS.zh-CN.md) · [Try the demo](https://w-world-labs.github.io/counting-rust/) · [Quick start](../README.md)

## Before publishing

1. Serve Counting over HTTPS. Replace `stats.example.org` with your host. Set `COUNTING_ORIGIN` to the HTTPS origin without a trailing slash.
2. Choose **Create report**. Use `manual` for the project and add a point named `install`. For a private report, set its password **before any image requests**. A first request to an unregistered project creates public statistics.
3. In the report, select **Generate embed code** → **Point** → **Format** → **Copy code**. HTML and Markdown embed a transparent GIF. Image URL is for a URL field. Report URL is a link for people reading the report. The generator does not send a test hit.
4. Disclose the [data collected](../SECURITY.md) and gate image loading on consent where required. If your site has a Content Security Policy, allow your statistics origin in `img-src`. Use one method per page to avoid double counting.

The examples use one fixed project and point. Change the point for other pages. Never put a password, user ID or token in a URL.

## WordPress

Add a [Custom HTML block](https://wordpress.org/documentation/article/custom-html/) at the end of the post. Paste the HTML from Counting, save, and open the published page. Exclude the counting URL from image optimization, lazy loading and CDN caching. Editor previews may generate requests too.

```html
<img src="https://stats.example.org/a/manual/install.gif" width="1" height="1" alt="">
```

## Hugo

Create `layouts/_shortcodes/counting.html` following the [shortcode guide](https://gohugo.io/templates/shortcode/). Older sites may use `layouts/shortcodes/`. Keep the host and project fixed in the template.

```html
<img src="https://stats.example.org/a/manual/{{ .Get 0 }}.gif" width="1" height="1" alt="">
```

In the Markdown page, insert the shortcode below. Run `hugo server` and inspect that page.

```md
{{< counting "install" >}}
```

## VitePress

In `docs/install.md`, place the following HTML after the front matter. [VitePress renders Markdown with Vue](https://vitepress.dev/guide/using-vue). Put the image in page content so a persistent layout does not keep the same image across pages.

```html
<img src="https://stats.example.org/a/manual/install.gif" width="1" height="1" alt="" />
```

Open the guide directly and then navigate from another page. Use a distinct point URL per page. Verify both flows in the network panel. A client-side navigation without a fresh image request adds no view.

## Astro

Save this [Astro component](https://docs.astro.build/en/basics/astro-components/) as `src/components/Counting.astro`.

```astro
---
const { point } = Astro.props
---
<img src={`https://stats.example.org/a/manual/${point}.gif`} width="1" height="1" alt="" />
```

In `src/pages/install.astro`, import the component in the page's existing front matter and place it once in the body.

```astro
---
import Counting from '../components/Counting.astro'
---
<Counting point="install" />
```

## Docusaurus and MDX

In `docs/install.mdx`, insert a self-closing image in the article body. See [MDX and React](https://docusaurus.io/docs/markdown-features/react). Keep the remote URL intact when building the docs.

```jsx
<img src="https://stats.example.org/a/manual/install.gif" width={1} height={1} alt="" />
```

## GitHub README and Markdown

In a public report, select **Share stats card**, download the PNG and copy the card link. Commit the PNG next to your README and paste the Markdown. Clicking the snapshot opens the report. Replace the PNG to update it. Password-protected and source-filtered reports have no sharing controls. To link to the demo instead, use this card.

```md
[![Counting · Interactive demo](https://w-world-labs.github.io/counting-rust/card.svg)](https://w-world-labs.github.io/counting-rust/)
```

### Transparent counter

Paste the Markdown snippet once. [GitHub proxies external images](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/about-anonymized-urls). The report measures fetches that reach Counting. A cache hit may add no request and a proxy may obscure the visitor's location and browser.

```md
![](https://stats.example.org/a/manual/install.gif)
```

## Verify and share

- In browser developer tools, filter Network by `install.gif`. Look for a successful image response. On direct requests, Counting returns `X-Counting-Id` after recording the request. If you see 503, inspect storage capacity and the server log.
- Open `https://stats.example.org/r/manual?point=install` and refresh. A disabled point returns 410 for the image. Check project visibility and point registration for 404. A named referrer needs three views in the selected scope before filtering.
- On a **public** report, choose all sources and open the point you want to share. Select **Share stats card**. Check the preview, then download the PNG or share the file on a supported device. The card uses the current report, independent of the point selected in the code generator. It includes the project and point name, views, estimated visitors, peak activity and UTC time. Use a non-sensitive name. The image is a snapshot and will not update automatically.
- Private reports and source-filtered reports do not offer card export. For a safe example, share a card from the [demo](https://w-world-labs.github.io/counting-rust/). It is marked as sample data.

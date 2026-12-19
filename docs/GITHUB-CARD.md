# An auto-updating GitHub README card

[![Counting Stars](https://w-world-labs.github.io/counting-rust/github.svg)](https://github.com/W-World-Labs/counting-rust/stargazers)

The card reads Stars from the current GitHub repository. Optionally add estimated visitors and page views from a public Counting report. These measure your website traffic. Viewing the card never loads the tracking pixel.

1. Copy [github_card.py](../scripts/github_card.py) into your repository under `scripts/`. No Python packages are required.
2. To add traffic, set the Actions repository variable `COUNTING_REPORT` to a public address like `https://stats.example.org/r/manual` or `https://stats.example.org/r/manual?point=install`. Leave it unset for Stars only. Never enter credentials. The reader sends no cookies and does not follow redirects.
3. For an existing GitHub Actions Pages site, add the **Render** step below before uploading your artifact. Replace `_site` with your output directory. For a new site, select GitHub Actions as the Pages source and save the entire example as `.github/workflows/card.yml`. Run it manually once. Deploying a new Pages artifact replaces the previous site.
4. Replace OWNER and REPO below with your own names. Use your actual Pages URL for a custom domain. You can link the card to the public report instead of the repository.

```md
[![Project stats](https://OWNER.github.io/REPO/github.svg)](https://github.com/OWNER/REPO)
```

The workflow is scheduled hourly. Runner delays and image caches can make the display older. Check the UTC timestamp. Failed refreshes leave the last published values visible. Remove the variable and redeploy to stop publishing traffic. Cached copies may persist.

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

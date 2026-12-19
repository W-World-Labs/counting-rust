"""Render a GitHub README card. No tokens or cookies are sent to Counting."""
from datetime import datetime, timezone
from html import escape
from http.client import HTTPSConnection
import json
import os
from pathlib import Path
import re
import subprocess
import sys
from urllib.parse import urlsplit


def traffic(report):
    if not re.fullmatch(r'https://[A-Za-z0-9.-]+/r/[A-Za-z0-9_-]+(?:\?point=[A-Za-z0-9_-]+)?', report):
        raise ValueError('Use a public HTTPS /r/project URL, optionally with ?point=name')
    u = urlsplit(report)
    conn = HTTPSConnection(u.hostname, timeout=10)
    try:
        conn.request('GET', u.path + ('?' + u.query if u.query else ''),
                     headers={'X-Counting-Presence': '1'})
        response = conn.getresponse()
        if response.status != 200 or response.headers.get_content_type() != 'application/json':
            raise ValueError('Public Counting report unavailable')
        metrics = json.loads(response.read(4 * 1024 * 1024))['insights']
        return metrics['uv'], metrics['total']
    finally:
        conn.close()


def render(repo, stars, stats, zh):
    def label(en, cn):
        return cn if zh else en
    rows = [('GitHub Stars', stars)]
    if stats is not None:
        uv, views = stats
        rows.extend([(label('Est. visitors', '估算访客'), uv), (label('Page views', '浏览量'), views)])
    width = 600
    stamp = datetime.now(timezone.utc).strftime('%Y-%m-%d %H:%M UTC')
    body = ''
    for i, (name, value) in enumerate(rows):
        if type(value) is not int or value < 0:
            raise ValueError('Invalid metric')
        x = 24 + i * 190
        size = min(34, 252 // len(f'{value:,}'))
        body += f'<text x="{x}" y="87" fill="#bbbfc9" font-size="15">{name}</text>'
        body += f'<text x="{x}" y="127" font-size="{size}" font-weight="700">{value:,}</text>'
    if stats is None:
        body += '<path transform="translate(538 99) scale(1.5)" fill="#ff695d" d="M0 -23L7 -7L24 -6L11 5L15 22L0 13L-15 22L-11 5L-24 -6L-7 -7Z"/>'
    title = escape(repo)
    return f"""<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="184" viewBox="0 0 600 184">
<title>{title} · Counting</title>
<rect width="600" height="184" rx="13" fill="#111217"/>
<g font-family="system-ui,sans-serif" fill="#fff">
<path fill="#ff6357" d="M24 25h5v15h-5zM32 17h5v23h-5zM40 23h5v17h-5zM48 30h5v10h-5z"/>
<text x="66" y="39" font-weight="600" font-size="{min(21, 695//len(repo))}">{title}</text>
<path stroke="#343640" d="M24 57H576"/>
{body}
<text x="24" y="164" font-size="13" fill="#a5a9b5">{stamp}</text>
<text x="576" y="164" text-anchor="end" font-size="14" fill="#ff857e">Counting ↗</text>
</g></svg>"""


if __name__ == '__main__':
    repo = os.environ['GITHUB_REPOSITORY']
    if not re.fullmatch(r'[\w.-]+/[\w.-]+', repo):
        raise ValueError('Invalid repository')
    stars = int(subprocess.check_output(['gh', 'api', 'repos/' + repo, '--jq', '.stargazers_count']))
    report = os.getenv('COUNTING_REPORT')
    stats = traffic(report) if report else None
    for lang in ('', '.zh-CN'):
        (Path(sys.argv[1]) / f'github{lang}.svg').write_text(render(repo, stars, stats, bool(lang)), encoding='utf-8')

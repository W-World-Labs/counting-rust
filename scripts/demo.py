"""Stage only the allow-listed, static tutorial files for GitHub Pages."""
from pathlib import Path
from shutil import copyfile
import sys

root = Path(__file__).resolve().parents[1]
out = Path(sys.argv[1])
out.mkdir(parents=True, exist_ok=False)
for name in ('index.html', 'demo.js', 'demo.css', 'card.svg', 'card.zh-CN.svg'):
    copyfile(root/'demo'/name, out/name)
for name in ('tools.js', 'tools.css'):
    copyfile(root/'src/web'/name, out/name)
(out/'.nojekyll').touch()

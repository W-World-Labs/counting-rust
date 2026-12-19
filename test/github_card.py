"""Exercise the public report reader against the local first-report fixture."""
from http.client import HTTPConnection
from pathlib import Path
import subprocess
import sys
from urllib.parse import urlsplit
from xml.etree import ElementTree

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'scripts'))
import github_card as card

proc = subprocess.Popen([sys.executable, 'examples/first_report.py', sys.argv[1]],
                        stdout=subprocess.PIPE, text=True)
try:
    addr = urlsplit(next(line for line in proc.stdout if "8 views" in line).split()[-1])
    card.HTTPSConnection = lambda host, timeout: HTTPConnection(addr.hostname, addr.port, timeout=timeout)
    for point, count in [('', 8), ('?point=docs', 5)]:
        stats = card.traffic('https://stats.example.org/r/demo' + point)
        assert stats == (1, count), stats
        for zh in (True, False):
            xml = card.render('owner/project', 0, stats, zh)
            ElementTree.fromstring(xml)
            assert f'>{count}</text>' in xml
            assert ('估算访客' if zh else 'Est. visitors') in xml
    for invalid in ['http://example.org/r/p', 'https://example.org/r/p?source=a', 'https://token@example.org/r/p']:
        try:
            card.traffic(invalid)
        except ValueError:
            continue
        raise AssertionError(invalid)
finally:
    proc.send_signal(2)
    proc.wait(timeout=20)

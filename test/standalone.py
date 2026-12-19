"""Run the distributed executable in isolation, including abrupt restart."""
from concurrent.futures import ThreadPoolExecutor
from http.client import HTTPConnection
from pathlib import Path
from probe import verify
import json
import os
import socket
import subprocess
import sys
import tempfile
import time

exe = Path(sys.argv[1] if len(sys.argv)>1 else Path(__file__).resolve().parents[1] / 'target/debug/counting-rust').resolve()
with tempfile.TemporaryDirectory() as root:
    with socket.socket() as sock:
        sock.bind(('127.0.0.1',0))
        port = sock.getsockname()[1]
    env = dict(PATH='', PORT=str(port))
    if os.getenv('COUNTING_TEST_PUBLIC_CARD'):
        env['COUNTING_GITHUB_TOKEN'] = os.environ['COUNTING_TEST_PUBLIC_CARD']
    invalid = [{'COUNTING_HTTP_WORKERS': value} for value in ('0', '65', 'bad')]
    if sys.platform.startswith('linux'):
        invalid.extend([{'COUNTING_NUMA': value} for value in ('bad', '999999')])
    for setting in invalid:
        fail = subprocess.run([exe, 'standalone'], env={**env, **setting}, cwd=root,
                              capture_output=True, timeout=5)
        assert fail.returncode != 0 and not list(Path(root).iterdir())
    with tempfile.TemporaryDirectory() as bad_dir:
        fail = subprocess.run([exe, 'standalone'], env=dict(env, COUNTING_AUTOTUNE='bad'),
                              cwd=bad_dir, capture_output=True, timeout=5)
        assert fail.returncode != 0 and b'COUNTING_AUTOTUNE' in fail.stderr
        assert not list(Path(bad_dir).rglob('*.redb'))
    host = f'127.0.0.1:{port}'
    def start():
        p = subprocess.Popen([exe,'standalone'],env=env,cwd=root)
        for _ in range(200):
            assert p.poll() is None
            try:
                with socket.create_connection(('127.0.0.1',port)):
                    return p
            except ConnectionRefusedError:
                time.sleep(.05)
        p.kill()
        p.wait()
        raise TimeoutError()
    def request(path,status=200):
        c = HTTPConnection('127.0.0.1',port,timeout=15)
        c.request('GET',path,headers={'Host':host,'Referer':'https://example.org/path'})
        r = c.getresponse()
        data = r.read()
        c.close()
        assert r.status==status and r.headers['X-Counting-Id'], (path,r.status)
        return r.headers['X-Counting-Id'],data
    def read(path):
        return json.loads(request(path)[1])
    p=start()
    try:
        if sys.platform.startswith('linux'):
            allowed = os.sched_getaffinity(0)
            assert os.sched_getaffinity(p.pid) <= allowed
        assert read('/?read=1')['database']=='redb'
        assert b'curtain' in request('/')[1]
        assert read('/api/data/overview')['count']==1
        request('/missing',404)
        with ThreadPoolExecutor(10) as pool:
            ids=list(pool.map(lambda _:request('/a/demo/one.gif')[0],range(60)))
        assert len(set(ids))==60
        assert read('/api/data/r/demo')['count']==60
        assert read('/api/data/r/demo?point=one&source=example.org')['count']==60
        card='/card/demo.svg?repo=W-World-Labs/counting-rust'
        request('/card/demo.svg?repo=bad/..',400)
        request(card+'&point=missing',404)
        request(card+'&source=example.org',400)
        request('/card/missing.svg?repo=owner/repo',404)
        if 'COUNTING_GITHUB_TOKEN' in env:
            svg=request(card+'&point=one')[1]
            assert b'<svg' in svg and b'>60</text>' in svg and '—'.encode() not in svg
            assert request(card+'&lang=zh-CN')[1].count('估算访客'.encode())==1
            assert read('/api/data/r/demo')['count']==60
            print('Live GitHub Stars and public SVG verified')
        db=Path(root)/'counting-data/counting.redb'
        assert db.stat().st_mode & 0o077==0
        assert db.parent.stat().st_mode & 0o077==0
        other=subprocess.run([exe,'standalone'],env=dict(env,PORT='12345'),cwd=root,capture_output=True,timeout=5)
        assert other.returncode!=0
    finally:
        p.kill()
        p.wait()
    env['COUNTING_ORIGIN']='https://stats.example.org'
    host='stats.example.org'
    p=start()
    try:
        assert read('/api/data/r/demo')['count']==60
        assert read('/api/data/overview')['count']==1
        assert read('/api/data/performance')['profiles']['image']
        verify(port,env['COUNTING_ORIGIN'])
    finally:
        p.kill()
        p.wait()
    p=start()
    try:
        request('/api/data/r/test',401)
        assert request('/a/test/unknown.gif',404)
        assert read('/api/data/r/demo')['count']==60
    finally:
        p.terminate()
        p.wait()
    wal=db.with_name('counting.wal')
    flushing=db.with_name('counting.flushing')
    assert p.returncode==0 and wal.stat().st_size==0 and not flushing.exists()
    assert wal.stat().st_mode & 0o077==0
    # A quiet server must checkpoint even if no more requests arrive.
    p=start()
    try:
        request('/a/idle.gif')
        for _ in range(150):
            time.sleep(.02)
            if wal.exists() and not wal.stat().st_size and not flushing.exists():
                break
        else:
            raise AssertionError('idle checkpoint did not finish')
    finally:
        p.kill()
        p.wait()
    # A torn final frame must not invalidate earlier, acknowledged batches.
    with wal.open('ab') as f:
        f.write(b'partial')
    env['COUNTING_REDB_SYNC']='always'
    p=start()
    try:
        assert read('/api/data/r/idle')['count']==1
        before=read('/api/data/overview')['count']
        request('/')
        assert wal.stat().st_size==0
    finally:
        p.kill()
        p.wait()
    p=start()
    try:
        assert read('/api/data/overview')['count']==before+1
    finally:
        p.terminate()
        p.wait()
    # A complete frame with invalid integrity data must never be accepted.
    wal.write_bytes(b'0'*64+b'{}\n')
    bad=subprocess.run([exe,'standalone'],env=env,cwd=root,capture_output=True,timeout=10)
    assert bad.returncode!=0 and b'Invalid journal signature' in bad.stderr
print('Standalone checks passed')

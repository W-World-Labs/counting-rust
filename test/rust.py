"""Use an isolated Redis socket and the local Rust executable."""
from contextlib import ExitStack
from pathlib import Path
import os
import json
import re
import socket
import subprocess
import tempfile
import time
from probe import verify

exe = Path(__file__).resolve().parents[1] / 'target/debug/counting-rust'
with tempfile.TemporaryDirectory(dir='/tmp') as tmp, ExitStack() as stack:
    with socket.socket() as listener:
        listener.bind(('127.0.0.1', 0))
        port = listener.getsockname()[1]
    env = {k: v for k, v in os.environ.items() if not k.startswith('COUNTING_')}
    env.update(COUNTING_DATA=tmp, PORT=str(port), COUNTING_ORIGIN='https://stats.example.org')
    def start(*args):
        p = subprocess.Popen(args, cwd=tmp, env=env, stdout=subprocess.DEVNULL)
        stack.callback(p.wait, timeout=5)
        stack.callback(p.terminate)
    sock = Path(tmp) / 'redis.sock'
    start('redis-server', '--port', '0', '--unixsocket', sock, '--dir', tmp, '--save', '')
    for _ in range(100):
        if sock.exists():
            break
        time.sleep(.05)
    subprocess.run([exe, 'init'], env=env, check=True)
    start(exe)
    verify(port, env['COUNTING_ORIGIN'])
    print('Rust checks passed')

    # Exercise the CGI adapter with the same isolated database.
    cgi = dict(env, GATEWAY_INTERFACE='CGI/1.1', HTTP_HOST='stats.example.org',
               REQUEST_METHOD='GET', REQUEST_URI='/a/cgi.gif', HTTPS='on',
               REMOTE_ADDR='127.0.0.1')
    def invoke_cgi(settings):
        result = subprocess.run([exe], env=settings, capture_output=True, check=True)
        head, body = result.stdout.split(b'\r\n\r\n', 1)
        assert b'x-counting-id:' in head.lower()
        return head, body
    head, body = invoke_cgi(cgi)
    assert b'Status: 200' in head and body.startswith(b'GIF89a')
    assert b'Status: 403' in invoke_cgi(dict(cgi, HTTPS='off'))[0]
    print('Rust CGI checks passed')
    def request(path, status=200, **settings):
        head, body = invoke_cgi(dict(cgi, REQUEST_URI=path, **settings))
        assert f'Status: {status}'.encode() in head, status
        return head.lower(), body
    head, home = request('/')
    assert b'id="curtain"' in home
    asset = re.search(rb'src="(/assets/console-[a-f0-9]+.js)"', home)[1].decode()
    assert b'immutable' in request(asset)[0]
    cookie = re.search(rb'(?i)set-cookie: ([^;]+)', invoke_cgi(dict(cgi, REQUEST_URI='/'))[0])[1].decode()
    def pulse(tab, action='pulse'):
        return request('/api/presence', 204 if action=='leave' else 200,
                       REQUEST_METHOD='POST', HTTP_ORIGIN=env['COUNTING_ORIGIN'],
                       HTTP_COOKIE=cookie, HTTP_X_COUNTING_TAB=tab*32, HTTP_X_COUNTING_PRESENCE=action)[1]
    assert json.loads(pulse('a'))['online']==json.loads(pulse('b'))['online']==1
    pulse('a','leave')
    pulse('b','leave')
    assert json.loads(pulse('a'))['online']==0
    request('/api/ip?ip=::1',400)
    request('/api/ip?ip=8.8.8.8',503)
    request('/api/data/r/test',401)
    assert json.loads(request('/api/data/r/cgi')[1])['count']==1
    assert json.loads(request('/api/data/overview')[1])['count']==json.loads(request('/api/data/overview')[1])['count']

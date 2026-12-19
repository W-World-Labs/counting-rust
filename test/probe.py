from http.client import HTTPConnection
import json
import secrets
import time
from urllib.parse import urlencode


def verify(port, origin):
    def request(path, form=None, cookie='', event=False, host='stats.example.org'):
        headers = {'Host': host, 'Origin': origin, 'Cookie': cookie}
        body = None
        if form:
            body = json.dumps(form) if event else urlencode(form)
            headers['Content-Type'] = 'application/json' if event else 'application/x-www-form-urlencoded'
        conn = HTTPConnection('127.0.0.1', port, timeout=5)
        conn.request('POST' if form else 'GET', path, body, headers)
        r = conn.getresponse()
        content = r.read()
        conn.close()
        return r.status, r.headers, content
    for _ in range(100):
        try:
            request('/?read=1')
            break
        except ConnectionRefusedError:
            time.sleep(.05)
    assert request('/', host='invalid.example.org')[0] == 400
    status, headers, body = request('/')
    assert status == 200 and headers['X-Counting-Id'] and b'__WORLD__' not in body, status
    page = '/r/test'
    password = secrets.token_hex(16)
    status, headers, _ = request(page, dict(action='create', visibility='private', password=password, confirm=password))
    assert status == 303, status
    cookie = headers['Set-Cookie'].split(';')[0]
    assert request(page)[0] == 401
    assert request('/a/test.gif')[2].startswith(b'GIF')
    token = json.loads(request(page, dict(action='issue'), cookie)[2])['token']
    event = dict(project='test', token=token, type='TypeError', code='TIMEOUT',
                 message='Failed user@example.org', stack='at start (https://example.org/app.js?secret=value:3:4)')
    assert request('/error', event, event=True)[0] == 202
    sample = dict(action='sample', group='TypeError|TIMEOUT|-|-|0')
    assert request(page, sample)[0] == 403
    status, _, body = request(page, sample, cookie)
    assert status == 200 and b'app.js:3:4' in body and b'example.org' not in body and b'secret' not in body
    assert request(page, dict(action='lock'), cookie)[0] == 303
    assert request(page, sample, cookie)[0] == 403
    assert request(page, dict(action='unlock', password=password))[0] == 303
    assert request('/performance')[0] == 200

#!/usr/bin/env python3
"""Smoke-test loopback ADB with debug and non-debuggable builds of tests/hello."""
import os
import pathlib
import platform
import re
import shlex
import socket
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET

if len(sys.argv) != 7 or platform.system() != 'Darwin' or platform.machine() != 'x86_64':
    sys.exit(f'usage (Intel macOS): {sys.argv[0]} BIN IMAGE ADB HELLO_DEBUG.apk HELLO_RELEASE.apk OUT')
bin, image, adb, debug, release, out = (pathlib.Path(x).resolve() for x in sys.argv[1:])
out.mkdir(parents=True, exist_ok=True)
run = pathlib.Path(tempfile.mkdtemp(prefix='adb.', dir=out))
print(f'Smoke artifacts: {run}', flush=True)
home = run / 'adb-home'
home.mkdir()
env = dict(os.environ, HOME=str(home), ANDROID_USER_HOME=str(home), ANDROID_ADB_LOG_PATH=str(run / 'adb-server.log'))
env.pop('ADB_SERVER_SOCKET', None)
env.pop('ANDROID_ADB_SERVER_ADDRESS', None)
with socket.socket() as device, socket.socket() as server:
    device.bind(('127.0.0.1', 0))
    server.bind(('127.0.0.1', 0))
    port = device.getsockname()[1]
    server_port = server.getsockname()[1]
env['ANDROID_ADB_SERVER_PORT'] = str(server_port)
serial = f'127.0.0.1:{port}'
base = [adb, '-P', str(server_port)]
activity = 'id.tinydroid.hello/.MainActivity'


def command(*args, check=True):
    print('$ ' + shlex.join(map(str, args)), flush=True)
    r = subprocess.run(args, env=env, capture_output=True, text=True, timeout=20)
    print(f'exit={r.returncode}\nstdout:\n{r.stdout}stderr:\n{r.stderr}', flush=True)
    if check:
        r.check_returncode()
    return r


def a(*args, check=True):
    return command(*base, '-s', serial, *args, check=check)


def dump(name):
    a('shell', 'uiautomator', 'dump', '/sdcard/window.xml')
    xml = a('shell', 'cat', '/sdcard/window.xml').stdout
    (run / name).write_text(xml)
    return list(ET.fromstring(xml).iter('node'))


def wait_for(resumed):
    end = time.monotonic() + 12
    while time.monotonic() < end:
        r = a('shell', 'dumpsys', 'activity', 'activities', check=False)
        if any('ResumedActivity' in line and resumed in line for line in r.stdout.splitlines()):
            return
        time.sleep(.2)
    raise AssertionError(f'Activity not resumed: {resumed}')


def wait_for_resume_log():
    # Activity state can say RESUMED before the app's onResume callback logs.
    end = time.monotonic() + 12
    while time.monotonic() < end:
        r = a('logcat', '-d', '-v', 'tag', '-s', 'Hello:I')
        if re.search(r'\bonResume\b', r.stdout):
            return
        time.sleep(.2)
    raise AssertionError('Hello did not log onResume within 12 seconds')


def start():
    assert 'Starting:' in a('shell', 'am', 'start', '-n', activity).stdout
    wait_for('id.tinydroid.hello')


argv = [bin, '--sys', image, '--data', run/'data', '--adb', str(port), '--log', '2',
        '--script', 'wait 300000']
print('$ '+shlex.join(map(str, argv)), flush=True)
with (run/'device.log').open('wb') as log:
    host = subprocess.Popen(argv, env=env, stdout=log, stderr=log)
    try:
        end = time.monotonic() + 12
        while time.monotonic() < end:
            if host.poll() is not None:
                raise AssertionError(f'Host exited: {host.returncode}')
            try:
                with socket.create_connection(('127.0.0.1', port), timeout=.2):
                    break
            except OSError:
                time.sleep(.1)
        else:
            raise AssertionError('No loopback listener')
        listening = command('lsof', '-Pan', '-p', str(host.pid), '-iTCP', '-sTCP:LISTEN').stdout
        assert [line.split()[-2] for line in listening.splitlines() if '(LISTEN)' in line] == [serial]
        command(*base, 'start-server')
        assert f'connected to {serial}' in command(*base, 'connect', serial).stdout
        assert re.search(rf'^{re.escape(serial)}\s+device\s', command(*base, 'devices', '-l').stdout, re.M)
        assert 'Success' in a('install', '-r', debug).stdout
        start()
        wait_for_resume_log()
        before = dump('before.xml')
        assert any(n.get('text') == 'Halo dari Tinydroid' for n in before)
        button = next(n for n in before if n.get('resource-id', '').endswith(':id/btn'))
        x1, y1, x2, y2 = map(int, re.findall(r'\d+', button.get('bounds', '')))
        a('shell', 'input', 'tap', str((x1+x2)//2), str((y1+y2)//2))
        assert any(n.get('text') == 'Ditekan 1 kali' for n in dump('after.xml'))
        assert 'Success' in a('install', '-r', release).stdout
        start()
        for args in (('input', 'tap', '10', '100'), ('uiautomator', 'dump', '/dev/tty')):
            r = a('shell', *args, check=False)
            assert r.returncode == 1 and 'debuggable' in (r.stdout+r.stderr).lower()
        print('Loopback ADB, app switch, debug UI and non-debuggable restrictions passed.')
    finally:
        if host.poll() is None:
            host.terminate()
        print(f'Device exit={host.wait(timeout=5)}', flush=True)
        command(*base, 'kill-server', check=False)

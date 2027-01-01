#!/usr/bin/env python3
"""Check scripts/prefetch-ghostty.py without the network, Cargo or Zig.

Downloads, Zig runs and sleeps are replaced with doubles, so this covers the lock parsing,
the retry and backoff policy, sha256 checking, archive extraction and the `$GITHUB_ENV`
output on any platform in well under a second. Every file is made inside this process's own
`TemporaryDirectory`, which is removed before exit.
"""
import gzip
import hashlib
import http.client
import importlib.util
import io
import json
from pathlib import Path
import subprocess
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location('prefetch', ROOT / 'scripts' / 'prefetch-ghostty.py')
prefetch = importlib.util.module_from_spec(spec)
spec.loader.exec_module(prefetch)

LOCK_TEXT = """# Pinned Ghostty source for libghostty-vt. Written by scripts/sync.sh.
commit = 83fb95624b0439ee660c2679b43b38c8b63769cd
version = 1.4.0-main+83fb956
url = https://tip.files.ghostty.org/83fb956/libghostty-vt-source.tar.gz
sha256 = {sha256}
root = libghostty-vt-1.4.0-main+83fb956
"""
ROOT_NAME = 'libghostty-vt-1.4.0-main+83fb956'


def raises(kind, action, text=''):
    try:
        action()
    except kind as error:
        assert text in str(error), f'{text!r} not in {error}'
        return error
    raise AssertionError(f'expected {kind.__name__}')


def archive(entries):
    """A .tar.gz of (name, bytes-or-None-for-directory, kind) entries."""
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode='w:gz', format=tarfile.PAX_FORMAT,
                      pax_headers={'comment': '83fb956'}) as tar:
        for name, data, kind in entries:
            info = tarfile.TarInfo(name)
            info.type = kind
            info.mode = 0o755 if name.endswith('.sh') else 0o644
            if kind == tarfile.SYMTYPE:
                info.linkname = '../../escape'
            if data is not None:
                info.size = len(data)
            tar.addfile(info, io.BytesIO(data) if data is not None else None)
    return buffer.getvalue()


SOURCE = archive([
    (ROOT_NAME, None, tarfile.DIRTYPE),
    (f'{ROOT_NAME}/build.zig', b'const std = @import("std");\n', tarfile.REGTYPE),
    (f'{ROOT_NAME}/pkg/zlib/build.zig.zon', b'.{}\n', tarfile.REGTYPE),
    (f'{ROOT_NAME}/tools/gen.sh', b'#!/bin/sh\n', tarfile.REGTYPE),
])
SHA256 = hashlib.sha256(SOURCE).hexdigest()
LOCK = prefetch.parse_lock(LOCK_TEXT.format(sha256=SHA256))
AROCC_COMMIT = 'd0c8c4d9c55daa7ef6e40cf0f630a5b5e900989b'
AROCC_HASH = 'aro-0.0.0-JSD1QtuBNwCASyBtNF3pqTl_W3oAJQGEVyFAtrBSE_Pa'
AROCC_ZON = f'''.{{
    .name = .translate_c,
    .version = "2.0.0",
    .dependencies = .{{
        .aro = .{{
            .url = "git+https://codeberg.org/ziglang/arocc#{AROCC_COMMIT}",
            .hash = "{AROCC_HASH}",
        }},
    }},
    .paths = .{{}},
}}
'''.encode()


def lock_parsing():
    assert LOCK == {
        'commit': '83fb95624b0439ee660c2679b43b38c8b63769cd',
        'version': '1.4.0-main+83fb956',
        'url': 'https://tip.files.ghostty.org/83fb956/libghostty-vt-source.tar.gz',
        'sha256': SHA256,
        'root': ROOT_NAME,
    }
    good = LOCK_TEXT.format(sha256=SHA256)
    raises(prefetch.Fatal, lambda: prefetch.parse_lock(good.replace('root =', 'rot =')), 'root')
    raises(prefetch.Fatal, lambda: prefetch.parse_lock(good.replace(SHA256, 'abc')), 'sha256')
    raises(prefetch.Fatal, lambda: prefetch.parse_lock(good.replace('https://', 'http://')),
           'not https')
    for root in ('..', '/abs', 'a/b'):
        bad = good.replace(f'root = {ROOT_NAME}', f'root = {root}')
        raises(prefetch.Fatal, lambda bad=bad: prefetch.parse_lock(bad), 'single directory')

    metadata = json.dumps({'packages': [
        {'name': 'ghostty-vt', 'manifest_path': '/registry/ghostty-vt-0.8.0/Cargo.toml'},
        {'name': 'ghostty-vt-sys', 'manifest_path': '/registry/ghostty-vt-sys-0.8.0/Cargo.toml'},
    ]})
    assert prefetch.find_crate(metadata) == Path('/registry/ghostty-vt-sys-0.8.0')
    raises(prefetch.Fatal, lambda: prefetch.find_crate('{"packages": []}'), 'no ghostty-vt-sys')


def zig_options():
    build_rs = '''
        .arg("build")
        .arg("-Demit-lib-vt")
        .arg("-Doptimize=ReleaseFast")
        .arg(format!("-Dtarget={}", zig_target(target)))
        .arg("-Demit-themes=false")
        .arg("--prefix")
    '''
    options = prefetch.define_options(build_rs)
    assert options == ['-Demit-lib-vt', '-Doptimize=ReleaseFast', '-Demit-themes=false']
    raises(prefetch.Fatal, lambda: prefetch.define_options('.arg("build")'), '-Demit-lib-vt')
    assert prefetch.zig_command('zig', 'vt', options) == [
        'zig', 'build', '--list-steps', *options]
    assert prefetch.zig_command('zig', 'all', options) == ['zig', 'build', '--fetch=all']


def retries_and_backoff():
    calls, sleeps, logs = [], [], []

    def flaky():
        calls.append(1)
        if len(calls) < 3:
            raise prefetch.Transient('connection reset')
        return 'done'

    log = lambda *args, **kwargs: logs.append(args[0])
    assert prefetch.retry(flaky, 4, 5, 'x', sleep=sleeps.append, log=log) == 'done'
    assert (len(calls), sleeps) == (3, [5, 15])
    assert 'attempt 1 of 4' in logs[0] and 'connection reset' in logs[0]

    calls.clear()
    sleeps.clear()

    def always():
        calls.append(1)
        raise prefetch.Transient('reset')

    error = raises(prefetch.Fatal,
                   lambda: prefetch.retry(always, 4, 2, 'x', sleep=sleeps.append, log=log),
                   'failed after 4 attempts')
    assert (len(calls), sleeps) == (4, [2, 6, 18]), (calls, sleeps)
    assert isinstance(error.__cause__, prefetch.Transient)

    calls.clear()

    def fatal():
        calls.append(1)
        raise prefetch.Fatal('sha256 mismatch')

    raises(prefetch.Fatal, lambda: prefetch.retry(fatal, 4, 1, 'x', sleep=sleeps.append))
    assert len(calls) == 1, 'a hash mismatch is never retried'


def tarball_download(temp):
    work = temp / 'work'
    work.mkdir()
    fetches = []

    def served(body, failures=0):
        def fetch(url, destination):
            fetches.append(url)
            if len(fetches) <= failures:
                destination.write_bytes(body[:10])  # a partial download, then a reset
                raise prefetch.Transient('connection reset by peer')
            destination.write_bytes(body)
        return fetch

    sleeps = []
    tarball = prefetch.fetch_tarball(LOCK, work, 4, 1, served(SOURCE, failures=2),
                                     sleep=sleeps.append)
    assert tarball.read_bytes() == SOURCE and len(fetches) == 3 and sleeps == [1, 3]
    assert sorted(p.name for p in work.iterdir()) == [tarball.name], 'no partial left'

    # A verified earlier download is reused without the network.
    fetches.clear()
    assert prefetch.fetch_tarball(LOCK, work, 4, 1, served(b'unused')) == tarball
    assert fetches == []

    # A stale or damaged earlier download is replaced.
    tarball.write_bytes(b'damaged')
    assert prefetch.fetch_tarball(LOCK, work, 4, 1, served(SOURCE)) == tarball
    assert tarball.read_bytes() == SOURCE and len(fetches) == 1

    # A tarball with other bytes is refused at once and nothing is kept.
    tarball.unlink()
    fetches.clear()
    raises(prefetch.Fatal,
           lambda: prefetch.fetch_tarball(LOCK, work, 4, 1, served(b'tampered')),
           'GHOSTTY.lock pins')
    assert len(fetches) == 1 and list(work.iterdir()) == []

    # A download that fails every time leaves no partial file behind.
    fetches.clear()
    raises(prefetch.Fatal,
           lambda: prefetch.fetch_tarball(LOCK, work, 3, 0, served(SOURCE, failures=9),
                                          sleep=lambda _: None),
           'failed after 3 attempts')
    assert len(fetches) == 3 and list(work.iterdir()) == [], list(work.iterdir())


def urllib_errors(temp):
    """Without curl, a stream cut short (not an OSError) is retried like a reset."""
    which, urlopen = prefetch.shutil.which, prefetch.urllib.request.urlopen

    class Response:
        def __enter__(self):
            return self

        def __exit__(self, *exc):
            return False

        def read(self, *args):
            raise http.client.IncompleteRead(b'partial', 100)

    class ShortResponse:
        def __init__(self, body, declared):
            self.chunks = [body]
            self.headers = {'Content-Length': str(declared)}

        def __enter__(self):
            return self

        def __exit__(self, *exc):
            return False

        def read(self, *args):
            return self.chunks.pop(0) if self.chunks else b''

    failures = [ConnectionResetError('reset'), http.client.RemoteDisconnected('closed'),
                None]
    try:
        prefetch.shutil.which = lambda name: None
        for failure in failures:
            def opener(url, timeout, failure=failure):
                if failure is not None:
                    raise failure
                return Response()
            prefetch.urllib.request.urlopen = opener
            raises(prefetch.Transient, lambda: prefetch.download('https://x/', temp / 'part'))

        # A clean early EOF with fewer bytes than Content-Length must retry as Transient,
        # not fail fatally on sha256 mismatch.
        calls = 0

        def short_then_full(url, timeout):
            nonlocal calls
            calls += 1
            if calls == 1:
                return ShortResponse(SOURCE[:3], len(SOURCE))
            return ShortResponse(SOURCE, len(SOURCE))

        prefetch.urllib.request.urlopen = short_then_full
        work = temp / 'short-eof'
        work.mkdir()
        got = prefetch.fetch_tarball(LOCK, work, 2, 0, sleep=lambda _: None)
        assert calls == 2 and got.read_bytes() == SOURCE
    finally:
        prefetch.shutil.which, prefetch.urllib.request.urlopen = which, urlopen


def extraction(temp):
    tarball = temp / 'source.tar.gz'
    tarball.write_bytes(SOURCE)
    destination = temp / 'src'
    destination.mkdir()
    (destination / 'zig-pkg').mkdir()  # left from an earlier run, and removed
    prefetch.extract(tarball, ROOT_NAME, destination)
    files = sorted(p.relative_to(destination).as_posix()
                   for p in destination.rglob('*') if p.is_file())
    assert files == ['build.zig', 'pkg/zlib/build.zig.zon', 'tools/gen.sh'], files
    assert (destination / 'build.zig').read_bytes() == b'const std = @import("std");\n'

    hostile = [
        ('outside', [('other/build.zig', b'', tarfile.REGTYPE)], 'outside'),
        ('parent', [(f'{ROOT_NAME}/../escape', b'', tarfile.REGTYPE)], 'outside'),
        ('absolute', [(f'/{ROOT_NAME}/x', b'', tarfile.REGTYPE)], 'outside'),
        ('backslash', [(f'{ROOT_NAME}/sub\\..\\..\\escape', b'', tarfile.REGTYPE)],
         'backslash'),
        ('drive', [(f'{ROOT_NAME}/C:/escape', b'', tarfile.REGTYPE)], 'outside'),
        ('drive-relative', [(f'{ROOT_NAME}/C:escape', b'', tarfile.REGTYPE)], 'outside'),
        ('link', [(f'{ROOT_NAME}/link', None, tarfile.SYMTYPE)], 'not a file'),
        ('fifo', [(f'{ROOT_NAME}/fifo', None, tarfile.FIFOTYPE)], 'not a file'),
        ('no build.zig', [(f'{ROOT_NAME}/README', b'', tarfile.REGTYPE)], 'no '),
    ]
    for name, entries, text in hostile:
        tarball.write_bytes(archive(entries))
        raises(prefetch.Fatal, lambda: prefetch.extract(tarball, ROOT_NAME, destination), text)
    assert not (temp / 'escape').exists()

    assert prefetch.entry_parts(f'{ROOT_NAME}/', ROOT_NAME) == ()
    assert prefetch.entry_parts(f'{ROOT_NAME}/a/b', ROOT_NAME) == ('a', 'b')
    for name in (f'{ROOT_NAME}\\x', f'{ROOT_NAME}/a\\b', f'{ROOT_NAME}/D:', f'{ROOT_NAME}/a:b',
                 f'{ROOT_NAME}/a/./b', f'{ROOT_NAME}/.', f'{ROOT_NAME}/a//b', f'{ROOT_NAME}/a//',
                 f'{ROOT_NAME}/..', f'{ROOT_NAME}/a/../../x', '..', '', '/x', 'C:/x'):
        raises(prefetch.Fatal, lambda name=name: prefetch.entry_parts(name, ROOT_NAME))


def zig_fetch(temp):
    runs, sleeps = [], []

    def run(command, cwd, env, stdout, timeout):
        runs.append((command, cwd, env['ZIG_GLOBAL_CACHE_DIR']))
        if len(runs) == 1:
            raise subprocess.TimeoutExpired(command, timeout)
        return subprocess.CompletedProcess(command, 1 if len(runs) == 2 else 0)

    prefetch.fetch_packages(['zig', 'build'], temp, temp / 'zig', 4, 2, run=run,
                            sleep=sleeps.append)
    assert len(runs) == 3 and sleeps == [2, 6]
    assert all(r == (['zig', 'build'], temp, str(temp / 'zig')) for r in runs)

    failing = lambda *a, **k: subprocess.CompletedProcess(a[0], 1)
    raises(prefetch.Fatal, lambda: prefetch.fetch_packages(
        ['zig'], temp, temp, 2, 0, run=failing, sleep=sleeps.append), 'after 2 attempts')


def arocc_manifest_parsing():
    assert prefetch.arocc_dependencies(AROCC_ZON.decode()) == [(AROCC_COMMIT, AROCC_HASH)]
    reversed_fields = f'''
    .{{
        .dependencies = .{{
            .aro = .{{
                .hash = "{AROCC_HASH}",
                .url = "git+https://codeberg.org/ziglang/arocc#{AROCC_COMMIT}",
            }},
        }},
    }}
    '''
    assert prefetch.arocc_dependencies(reversed_fields) == [(AROCC_COMMIT, AROCC_HASH)]
    assert prefetch.arocc_dependencies('''
    .{
        .dependencies = .{
            .other = .{
                .url = "https://example.com/archive.tar.gz",
                .hash = "other-0.0.0-hash",
            },
            .missing_hash = .{
                .url = "git+https://codeberg.org/ziglang/arocc#d0c8c4d9c55daa7ef6e40cf0f630a5b5e900989b",
            },
            .bad_commit = .{
                .url = "git+https://codeberg.org/ziglang/arocc#not-a-commit",
                .hash = "aro-0.0.0-hash",
            },
        },
    }
    ''') == []
    commented = f'''
    .{{
        .dependencies = .{{
            // .aro = .{{
            //     .url = "git+https://codeberg.org/ziglang/arocc#{AROCC_COMMIT}",
            //     .hash = "{AROCC_HASH}",
            // }},
            .aro = .{{
                // .hash = "aro-0.0.0-COMMENTED",
                .url = "git+https://codeberg.org/ziglang/arocc#{AROCC_COMMIT}",
                .hash = "{AROCC_HASH}",
            }},
        }},
    }}
    '''
    assert prefetch.arocc_dependencies(commented) == [(AROCC_COMMIT, AROCC_HASH)]
    in_string = f'''
    .{{
        .dependencies = .{{
            .aro = .{{
                .note = "a \\" // not a comment",
                .url = "git+https://codeberg.org/ziglang/arocc#{AROCC_COMMIT}",
                .hash = "{AROCC_HASH}",
            }},
        }},
    }}
    '''
    assert prefetch.arocc_dependencies(in_string) == [(AROCC_COMMIT, AROCC_HASH)]


def remove_cached_package_guard(temp):
    pkg_dir = temp / 'p'
    pkg_dir.mkdir()
    (pkg_dir / 'keep').write_text('keep')
    outside = temp / 'outside'
    outside.mkdir()
    (outside / 'file').write_text('safe')
    link = pkg_dir / 'aro-0.0.0-Link.tar.gz'
    try:
        link.symlink_to(outside, target_is_directory=True)
    except OSError:
        link = None
    for bad in ('.', '..', '', '/abs'):
        prefetch.remove_cached_package(pkg_dir, bad)
    assert pkg_dir.is_dir() and (pkg_dir / 'keep').read_text() == 'keep'
    assert outside.is_dir() and (outside / 'file').read_text() == 'safe'
    if link is not None:
        prefetch.remove_cached_package(pkg_dir, 'aro-0.0.0-Link')
        assert not link.exists() and not link.is_symlink()
        assert (outside / 'file').read_text() == 'safe'


def arocc_mirror(temp):
    zig_cache = temp / 'zig-cache'
    pkg_dir = zig_cache / 'p'
    pkg_dir.mkdir(parents=True)
    (pkg_dir / 'translate_c-test.tar.gz').write_bytes(archive([
        ('translate_c-test/build.zig.zon', AROCC_ZON, tarfile.REGTYPE),
    ]))
    fetched, runs = [], []
    mirror_tarball = archive([
        (f'arocc-{AROCC_COMMIT}', None, tarfile.DIRTYPE),
        (f'arocc-{AROCC_COMMIT}/build.zig',
         b'const std = @import("std");\n', tarfile.REGTYPE),
        (f'arocc-{AROCC_COMMIT}/build.zig.zon', AROCC_ZON, tarfile.REGTYPE),
    ])

    def fetch(url, destination):
        fetched.append(url)
        destination.write_bytes(mirror_tarball)

    def run(command, **kwargs):
        runs.append(command)
        assert command[:2] == ['zig', 'fetch']
        assert Path(command[2]).name == f'arocc-mirror-{AROCC_COMMIT}'
        assert kwargs['env']['ZIG_GLOBAL_CACHE_DIR'] == str(zig_cache)
        (pkg_dir / f'{AROCC_HASH}.tar.gz').write_bytes(b'cached')
        return subprocess.CompletedProcess(command, 0, stdout=f'{AROCC_HASH}\n', stderr='')

    quiet = lambda *args, **kwargs: None
    seeded = prefetch.seed_arocc_mirrors(
        'zig', zig_cache, 2, 0, fetch=fetch, run=run, sleep=lambda _: None, log=quiet)
    assert seeded == 1 and len(runs) == 1
    assert fetched == [f'https://github.com/Vexu/arocc/archive/{AROCC_COMMIT}.tar.gz']
    assert (pkg_dir / f'{AROCC_HASH}.tar.gz').is_file()
    assert not any(p.name.startswith('arocc-mirror-') for p in zig_cache.iterdir())

    # A populated cache needs no mirror fetch.
    assert prefetch.seed_arocc_mirrors(
        'zig', zig_cache, 2, 0, fetch=fetch, run=run, sleep=lambda _: None, log=quiet) == 0
    assert len(fetched) == 1 and len(runs) == 1


def arocc_mirror_mismatch(temp):
    zig_cache = temp / 'zig-cache'
    pkg_dir = zig_cache / 'p'
    pkg_dir.mkdir(parents=True)
    (pkg_dir / 'translate_c-test.tar.gz').write_bytes(archive([
        ('translate_c-test/build.zig.zon', AROCC_ZON, tarfile.REGTYPE),
    ]))
    wrong = 'aro-0.0.0-WrongHash'
    mirror_tarball = archive([
        (f'arocc-{AROCC_COMMIT}', None, tarfile.DIRTYPE),
        (f'arocc-{AROCC_COMMIT}/build.zig',
         b'const std = @import("std");\n', tarfile.REGTYPE),
    ])

    def fetch(url, destination):
        destination.write_bytes(mirror_tarball)

    def run(command, **kwargs):
        (pkg_dir / f'{wrong}.tar.gz').write_bytes(b'bad package')
        return subprocess.CompletedProcess(command, 0, stdout=f'{wrong}\n', stderr='')

    raises(prefetch.Fatal, lambda: prefetch.seed_arocc_mirrors(
        'zig', zig_cache, 2, 0, fetch=fetch, run=run, sleep=lambda _: None,
        log=lambda *args, **kwargs: None), 'has Zig package hash')
    assert not (pkg_dir / f'{wrong}.tar.gz').exists()
    assert not (pkg_dir / f'{AROCC_HASH}.tar.gz').exists()
    assert not any(p.name.startswith('arocc-mirror-') for p in zig_cache.iterdir())


def arocc_mirror_transient_failure(temp):
    zig_cache = temp / 'zig-cache'
    pkg_dir = zig_cache / 'p'
    pkg_dir.mkdir(parents=True)
    (pkg_dir / 'translate_c-test.tar.gz').write_bytes(archive([
        ('translate_c-test/build.zig.zon', AROCC_ZON, tarfile.REGTYPE),
    ]))
    logs = []

    def log(message, **kwargs):
        logs.append(message)

    fetch_calls = []

    def failing_fetch(url, destination):
        fetch_calls.append(url)
        destination.write_bytes(b'partial')
        raise prefetch.Transient('connection reset')

    seeded = prefetch.seed_arocc_mirrors(
        'zig', zig_cache, 2, 0, fetch=failing_fetch, run=lambda *a, **k: None,
        sleep=lambda _: None, log=log)
    assert seeded == 0 and len(fetch_calls) == 2
    assert any('arocc mirror:' in message for message in logs)
    assert not any(p.name.startswith('arocc-mirror-') for p in zig_cache.iterdir())
    assert not (pkg_dir / f'{AROCC_HASH}.tar.gz').exists()

    logs.clear()

    def corrupt_fetch(url, destination):
        destination.write_bytes(b'not a gzip tarball')

    seeded = prefetch.seed_arocc_mirrors(
        'zig', zig_cache, 1, 0, fetch=corrupt_fetch, run=lambda *a, **k: None,
        sleep=lambda _: None, log=log)
    assert seeded == 0
    assert any('could not extract' in message for message in logs)
    assert not any(p.name.startswith('arocc-mirror-') for p in zig_cache.iterdir())
    assert not (pkg_dir / f'{AROCC_HASH}.tar.gz').exists()

    # Single-bit gzip CRC corruption returns control to the outer Zig retry loop.
    raw = io.BytesIO()
    with tarfile.open(fileobj=raw, mode='w', format=tarfile.USTAR_FORMAT) as tar:
        data = b'const std = @import("std");\n'
        info = tarfile.TarInfo(f'arocc-{AROCC_COMMIT}/build.zig')
        info.size = len(data)
        tar.addfile(info, io.BytesIO(data))
    packed = bytearray(gzip.compress(raw.getvalue().rstrip(b'\0')))
    packed[-8] ^= 1
    outer_cache = temp / 'outer-zig-cache'
    outer_pkg = outer_cache / 'p'
    outer_pkg.mkdir(parents=True)
    (outer_pkg / 'translate_c-test.tar.gz').write_bytes(archive([
        ('translate_c-test/build.zig.zon', AROCC_ZON, tarfile.REGTYPE),
    ]))
    zig_calls, sleeps, outer_logs = [], [], []

    def run(command, **kwargs):
        zig_calls.append(command)
        return subprocess.CompletedProcess(command, 1 if len(zig_calls) == 1 else 0)

    fetch_calls.clear()

    def crc_fetch(url, destination):
        fetch_calls.append(url)
        destination.write_bytes(packed)

    def fallback():
        return prefetch.seed_arocc_mirrors(
            'zig', outer_cache, 3, 2, fetch=crc_fetch, run=lambda *a, **k: None,
            sleep=lambda _: None,
            log=lambda message, **kwargs: outer_logs.append(message), fallback=True) > 0

    prefetch.fetch_packages(['zig', 'build'], temp, outer_cache, 3, 2, run=run,
                            sleep=sleeps.append, on_failure=fallback)
    assert len(zig_calls) == 2 and sleeps == [2] and len(fetch_calls) == 1
    assert any('could not extract' in message for message in outer_logs)
    assert not any(p.name.startswith('arocc-mirror-') for p in outer_cache.iterdir())


def zig_fetch_fallback(temp):
    calls, fallbacks, sleeps = [], [], []

    def run(command, **kwargs):
        calls.append(command)
        return subprocess.CompletedProcess(command, 1 if len(calls) == 1 else 0)

    def fallback():
        fallbacks.append(1)
        return True

    prefetch.fetch_packages(['zig', 'build'], temp, temp / 'zig', 3, 2, run=run,
                            sleep=sleeps.append, on_failure=fallback)
    assert len(calls) == 2 and fallbacks == [1] and sleeps == []


def zig_fetch_delayed_manifest(temp):
    calls, fallbacks, sleeps = [], [], []

    def run(command, **kwargs):
        calls.append(command)
        return subprocess.CompletedProcess(command, 1 if len(calls) <= 2 else 0)

    def fallback():
        fallbacks.append(len(calls))
        return len(fallbacks) >= 2

    prefetch.fetch_packages(['zig', 'build'], temp, temp / 'zig', 4, 2, run=run,
                            sleep=sleeps.append, on_failure=fallback)
    assert len(calls) == 3 and fallbacks == [1, 2] and sleeps == [2]


def github_env(temp):
    path = temp / 'github_env'
    path.write_text('EARLIER=1\n')
    prefetch.export(path, {'GHOSTTY_SOURCE_DIR': 'D:\\a\\_temp\\ghostty', 'ZIG_GLOBAL_CACHE_DIR': '/z'})
    assert path.read_text() == 'EARLIER=1\nGHOSTTY_SOURCE_DIR=D:\\a\\_temp\\ghostty\nZIG_GLOBAL_CACHE_DIR=/z\n'
    raises(prefetch.Fatal, lambda: prefetch.export(path, {'X': 'a\nY=b'}), 'line break')

    # A release build refuses a Zig cache that something already filled.
    lock = temp / 'GHOSTTY.lock'
    lock.write_text(LOCK_TEXT.format(sha256=SHA256))
    cache = temp / 'cache'
    (cache / 'p').mkdir(parents=True)
    assert prefetch.main(['--lock', str(lock), '--work-dir', str(temp / 'w'),
                          '--zig-cache', str(cache), '--fresh-cache', '--fetch', 'all',
                          '--github-env', str(path)]) == 1
    assert not (temp / 'w').exists()


def main():
    lock_parsing()
    zig_options()
    retries_and_backoff()
    arocc_manifest_parsing()
    with tempfile.TemporaryDirectory() as temp:
        for check in (tarball_download, urllib_errors, extraction, zig_fetch,
                      arocc_mirror, arocc_mirror_mismatch, arocc_mirror_transient_failure,
                      remove_cached_package_guard, zig_fetch_fallback,
                      zig_fetch_delayed_manifest, github_env):
            folder = Path(temp) / check.__name__
            folder.mkdir()
            check(folder)
    print('prefetch-ghostty: all checks passed')


if __name__ == '__main__':
    main()

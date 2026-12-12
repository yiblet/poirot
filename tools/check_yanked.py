"""Reject yanked crates.io versions in tracked Cargo lockfiles."""
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import subprocess
import tomllib


CRATES_IO = 'registry+https://github.com/rust-lang/crates.io-index'


def index_path(name):
    """Map a crate name to its crates.io sparse index entry."""
    name = name.lower()
    if len(name) <= 2:
        return f'{len(name)}/{name}'
    if len(name) == 3:
        return f'3/{name[0]}/{name}'
    return f'{name[:2]}/{name[2:4]}/{name}'


def yank_status(name):
    """Read the current status of each published version, failing on lookup errors."""
    url = f'https://index.crates.io/{index_path(name)}'
    data = subprocess.check_output([
        'curl', '--globoff', '--fail', '--silent', '--show-error', '--retry', '3', '--max-time', '30', url,
    ])
    return {entry['vers']: entry['yanked'] for entry in map(json.loads, data.splitlines())}


def check_lockfiles(paths):
    """Look up each crate once and report every affected version and lockfile."""
    locked = {}
    for path in paths:
        for package in tomllib.loads(path.read_text())['package']:
            if package.get('source') == CRATES_IO:
                versions = locked.setdefault(package['name'], {})
                versions.setdefault(package['version'], []).append(str(path))

    failures = []
    with ThreadPoolExecutor(max_workers=6) as pool:
        for name, status in zip(locked, pool.map(yank_status, locked)):
            for version, files in locked[name].items():
                if status.get(version) is not False:
                    reason = 'yanked' if status.get(version) is True else 'unknown yank status'
                    failures.append(f"{name} {version}: {reason} ({', '.join(files)})")
    if failures:
        raise SystemExit('\n'.join(failures))


if __name__ == '__main__':
    files = subprocess.check_output(['git', 'ls-files', '-z', 'Cargo.lock', '**/Cargo.lock'])
    check_lockfiles(Path(name) for name in files.decode().split('\0') if name)

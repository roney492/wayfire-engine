"""Writes the licences of the crates built into the two exes of the Windows download, read from
cargo's own list and each crate's folder, so that they are never out of date.

    python .github/notices.py THIRD-PARTY.txt [target triple]"""
import json
import subprocess
import sys
from pathlib import Path

NAMES = ('LICENSE', 'LICENCE', 'COPYING', 'COPYRIGHT', 'NOTICE', 'UNLICENSE')


def run(*command):
    return subprocess.check_output(command, encoding='utf-8')


TARGET = sys.argv[2] if len(sys.argv) > 2 else 'x86_64-pc-windows-msvc'
SYSTEM, EXE = ('Windows', '.exe') if 'windows' in TARGET else ('Linux', '')
meta = json.loads(run('cargo', 'metadata', '--format-version', '1', '--locked',
                      '--filter-platform', TARGET))
packages = {p['id']: p for p in meta['packages']}
nodes = {n['id']: n for n in meta['resolve']['nodes']}
# what the two programs depend on to run, not what only builds or tests them
seen, todo = set(), list(meta['workspace_members'])
while todo:
    crate = todo.pop()
    if crate not in seen:
        seen.add(crate)
        todo += [d['pkg'] for d in nodes[crate]['deps'] if any(k['kind'] is None for k in d['dep_kinds'])]
crates = sorted((packages[c] for c in seen.difference(meta['workspace_members'])),
                key=lambda p: (p['name'], p['version']))

# the plain texts that come with Rust, for a crate that names its licence and ships none
standard = Path(run('rustc', '--print', 'sysroot').strip(), 'share/doc/rust/licenses')
listed, texts, bare = [], {}, []


def keep(text, user):
    users = texts.setdefault(text.replace('\r\n', '\n').strip(), [])
    if user not in users:
        users.append(user)


for p in crates:
    user = f"{p['name']} {p['version']}"
    folder = Path(p['manifest_path']).parent
    files = [f for f in folder.rglob('*') if f.name.upper().startswith(NAMES) and f.suffix != '.rs' and f.is_file()]
    if p['license_file']:
        files.append(folder / p['license_file'])
    named = p['license'] or ''
    if not files and not named:
        bare.append(user)
    for file in sorted(files):
        keep(file.read_text('utf-8', errors='replace'), user)
    if not files:
        for name in named.replace('/', ' ').replace('(', ' ').replace(')', ' ').split():
            if (standard / f'{name}.txt').is_file():
                keep((standard / f'{name}.txt').read_text('utf-8'), user)
    if p['name'] == 'meshopt':
        # the C++ it compiles, meshoptimizer, has its notice at the end of its header
        notice = (folder / 'vendor/src/meshoptimizer.h').read_text('utf-8').rpartition('/**')[2].partition('*/')[0]
        if 'Permission is hereby granted' not in notice:
            sys.exit('meshoptimizer.h no longer ends with its licence')
        keep('\n'.join(line.strip().removeprefix('*').strip() for line in notice.splitlines()),
             f'meshoptimizer, in {user}')
    by = ', '.join(p['authors'])
    listed.append(f"{user}: {named or 'its own licence, below'}{'  (' + by + ')' if by else ''}\n"
                  f"    https://crates.io/crates/{p['name']}/{p['version']}")

if bare:
    sys.exit(f"no licence text and no SPDX line: {', '.join(bare)}")

head = f"""Wayfire Engine for {SYSTEM}: what others wrote that is built into valley{EXE} and wayfire{EXE}.

Wayfire Engine itself is under the licence in LICENSE, and its font under OFL.txt. The Rust standard
library is in both programs: its notices are in THIRD-PARTY-rust-std.html. Below are the
{len(crates)} crates, each with its licence and where its source at this version is, and then the
licence texts; for a crate that ships none, the standard text of what it names, its authors being
those beside it. The Mozilla Public License 2.0 is at https://mozilla.org/MPL/2.0/."""
parts = [head, '\n'.join(listed)]
parts += [f"{'-' * 79}\nUsed by: {', '.join(users)}\n\n{text}" for text, users in texts.items()]
Path(sys.argv[1]).write_text('\n\n'.join(parts) + '\n', 'utf-8')
print(f'{len(crates)} crates, {len(texts)} licence texts')

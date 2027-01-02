"""Assemble local preview archives from an explicit allowlist after the release build."""
import json, subprocess, shutil, sys, tomllib, zipfile
from pathlib import Path
from package_samples import local, stage
stage()
exe=Path('CircuitForge.exe')
# Optional binary path, for a build outside target/release.
binary=Path(sys.argv[1] if len(sys.argv)>1 else 'target/release/circuitforge.exe')
# The icon is a PNG inside the program. A build without windres has none.
icon=Path('assets/icon.ico').read_bytes()
size,start=(int.from_bytes(icon[a:a+4],'little') for a in (14,18))
assert icon[start:start+size] in binary.read_bytes(),'This build has no icon. Install windres (MinGW binutils) and build again.'
# Windows shows these, and code signing checks them.
version=tomllib.loads(Path('Cargo.toml').read_text(encoding='utf8'))['package']['version']
for name,value in (('ProductName','CircuitForge'),('ProductVersion',version)):
    assert f'{name}\0'.encode('utf-16-le') in binary.read_bytes() and f'{value}\0'.encode('utf-16-le') in binary.read_bytes(),f'This build has no {name} {value}.'
if not exe.exists() or exe.read_bytes()!=binary.read_bytes():
    shutil.copy2(binary,exe)
meta=json.loads(subprocess.check_output(['cargo','metadata','--offline','--locked','--format-version','1','--filter-platform','x86_64-pc-windows-gnu']))
notices=['Windows Rust dependency notices. Tiny Tapeout demo files are from the KiCad 10.0.8 source mirror, demos/tiny_tapeout. See samples/TinyTapeout/LICENSE.txt.']
for p in meta['packages']:
    if not p['source']:continue
    d=Path(p['manifest_path']).parent
    names={f.name.upper():f for f in d.iterdir()}
    text=names.get('LICENSE-MIT',names.get('LICENSE'))
    if not text:  # other spellings: LICENSE.md, LICENSE-MIT.txt, LICENSE-APACHE, COPYING
        cands=sorted((k for k in names if k.startswith(('LICENSE','LICENCE','COPYING'))),key=lambda k:('MIT' not in k,k))
        text=names[cands[0]] if cands else None
    assert text or p.get('license'), p['name']
    body=text.read_text(encoding='utf8') if text else f"The published crate ships no license file. License: {p['license']}. Source: {p.get('repository') or 'crates.io'}"
    notices.append(f"{p['name']} {p['version']} {p['license']}\n"+body)
    for other in ('LICENSE-UNICODE','NOTICE'):
        if other in names:notices.append(names[other].read_text(encoding='utf8'))
notices.append('webview2-com-sys 0.38.2 MIT (patched copy in vendor/webview2-com-sys: loads the WebView2 loader on demand)\nCopyright (c) Microsoft Corporation and webview2-rs contributors. Licensed under the MIT License (see the webview2-com crate notice above).')
notices.append('tiny_http 0.12.0 MIT OR Apache-2.0 (patched copy in vendor/tiny_http: a new connection never waits for a busy thread)\n'+Path('vendor/tiny_http/LICENSE-MIT').read_text(encoding='utf8'))
notices.append('Microsoft Edge WebView2 Loader (WebView2Loader.dll, embedded in the executable)\nCopyright (C) Microsoft Corporation. All rights reserved. Redistributed under the Microsoft Edge WebView2 SDK license (BSD 3-Clause): https://www.nuget.org/packages/Microsoft.Web.WebView2/')
notices.append('three.js 0.180.0 MIT (embedded 3D viewer modules, ui/vendor/three)\n'+Path('ui/vendor/three/LICENSE').read_text(encoding='utf8'))
Path('THIRD-PARTY.txt').write_text('\n\n'.join(notices),encoding='utf8')
def files(*roots):
    return [p for d in roots for p in Path(d).rglob('*') if p.is_file() and not local(p)]
shared=[Path('README.md'),Path('LICENSE'),Path('THIRD-PARTY.txt'),Path('docs/PHASE2.md'),Path('docs/WORKSPACE.md'),Path('docs/TUTORIAL.md'),Path('docs/PRIVACY.md'),Path('docs/CODE-SIGNING.md')]+files('samples/Divider','samples/Blank','samples/Probe','samples/TinyTapeout','samples/Examples')
source=files('src','tests','core','ui','experiments','vendor','assets','installer','docs')+list(Path().glob('*.md'))+list(map(Path,['Cargo.lock','Cargo.toml','.gitignore','build.rs','rust-toolchain.toml','.github/workflows/ci.yml','.github/workflows/release.yml']))
for name,items in [('CircuitForge-Windows.zip',[exe]),('CircuitForge-Agent-Source.zip',source)]:
    entries=sorted(set(shared+items))
    with zipfile.ZipFile(name,'w',zipfile.ZIP_DEFLATED,compresslevel=6) as z:
        for p in entries:
            staged=Path("target/installer-samples",*p.parts[1:]) if name=="CircuitForge-Windows.zip" and p.parts[0]=="samples" and p.parts[1] not in ("Blank","Examples") else p
            z.write(staged,p.as_posix())
    with zipfile.ZipFile(name) as z:
        assert z.testzip() is None
        assert not [n for n in z.namelist() if local(Path(n))],name
        for p in entries:
            staged=Path("target/installer-samples",*p.parts[1:]) if name=="CircuitForge-Windows.zip" and p.parts[0]=="samples" and p.parts[1] not in ("Blank","Examples") else p
            assert z.read(p.as_posix())==staged.read_bytes()
    print(name,len(entries),Path(name).stat().st_size)

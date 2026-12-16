"""Package the Showcase catalog, runtime and optional Playground compiler."""

from hashlib import sha256
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

from fontTools.ttLib import TTFont

work = Path(sys.argv[1])
sdk = sys.argv[2]
out = work / 'generated'


def encode(value):
    return json.dumps(value, ensure_ascii=False, separators=(',', ':')).encode()


def digest(data):
    return sha256(data).hexdigest()[:16]


def publish(folder, name, extension, data):
    path = f'{folder}/{name}.{digest(data)}.{extension}'
    (out / path).write_bytes(data)
    return path


def publish_compiler():
    root = Path('build/glui-compiler-wasm')
    (out / 'compiler').mkdir()
    name = 'glui_compiler_wasm'
    return {
        'js': publish('compiler', name, 'js', (root / f'{name}.js').read_bytes()),
        'wasm': publish('compiler', name, 'wasm', (root / f'{name}_bg.wasm').read_bytes()),
        'dependencies': publish('compiler', 'dependencies', 'json', (root / 'dependencies.json').read_bytes()),
    }


def compile_examples():
    examples = json.loads(Path('web/examples.json').read_text(encoding='utf8'))
    characters = set('，。！？；：“”‘’、（）【】《》…—·　')
    for example in examples:
        name, entry = example['id'], example['entry']
        if example['project'] == 'starter':
            project = work / 'starter'  # Built by ./glui during SDK bootstrap.
        else:
            project = Path(example['project'])
            subprocess.run([sdk, '--sdk', 'build', '--project', project, '--entry', entry], check=True)
        package = (work / 'native' / f'{entry}.glui').read_bytes()
        if not package.startswith(b'GLUI\x07') or len(package) <= 5:
            raise ValueError(f'{name}: expected GLUI v7 package')
        sources = {}
        for file in example['files']:
            path = Path(file)
            if path.parts[0] != 'src' or '..' in path.parts or path.suffix != '.gleam':
                raise ValueError(f'{name}: invalid source path {file}')
            text = (project / path).read_text(encoding='utf8')
            sources[file] = text
            characters.update(text)
        example['artifact'] = publish('artifacts', name, 'glui', package)
        example['source'] = publish('sources', name, 'json', encode(sources))
        for file in example.pop('priv', []):
            path = Path(file)
            if path.is_absolute() or '..' in path.parts:
                raise ValueError(f'{name}: invalid priv path {file}')
            data = (project / 'priv' / path).read_bytes()
            url = publish('priv', path.stem, path.suffix[1:], data)
            example.setdefault('privAssets', []).append({'path': file, 'url': url})
    return examples, characters


def locate(candidates, label):
    for candidate in candidates:
        path = Path(candidate)
        if path.is_file():
            return path
    searched = ', '.join(str(p) for p in candidates)
    raise FileNotFoundError(f'Missing {label}; searched: {searched}')


def subset_fonts(characters):
    latin = '0000-024F,0300-036F,1E00-1EFF,2000-206F,20A0-20CF,2100-27FF'
    demo = ','.join(f'{ord(c):04X}' for c in sorted(characters))
    font_root = Path(os.environ.get('GLUI_FONT_DIR', '/usr/share/fonts'))
    fonts = {}
    for name, files, ranges in [
        ('latin', ('TTF/DejaVuSans.ttf', 'truetype/dejavu/DejaVuSans.ttf'), latin),
        ('mono', ('TTF/DejaVuSansMono.ttf', 'truetype/dejavu/DejaVuSansMono.ttf'), latin),
        ('cjk-demo', ('noto-cjk/NotoSansCJK-Regular.ttc', 'opentype/noto/NotoSansCJK-Regular.ttc'), demo),
        (
            'rtl',
            ('noto/NotoSansArabic-Regular.ttf', 'truetype/noto/NotoSansArabic-Regular.ttf'),
            '0600-06FF,0750-077F,0870-08FF,200C-200F,FB50-FDFF,FE70-FEFF',
        ),
    ]:
        source = locate([font_root / file for file in files], f'font `{name}`')
        target = work / f'{name}.ttf'
        # Face 2 of the Noto collection is Simplified Chinese (CFF outlines).
        face = ['--font-number=2'] if name == 'cjk-demo' else []
        subprocess.run(['pyftsubset', source, *face,
                        f'--unicodes={ranges}', '--layout-features=*', '--no-recalc-timestamp',
                        '--drop-tables+=FFTM', f'--output-file={target}'], check=True)
        with TTFont(target) as font:
            if not font.getBestCmap() or not ('glyf' in font or 'CFF ' in font):
                raise ValueError(f'Empty subset: {name}')
            if name == 'rtl' and not {'GSUB', 'GPOS'}.issubset(font.keys()):
                raise ValueError('Missing Arabic shaping tables')
        fonts[name] = publish('fonts', name, 'ttf', target.read_bytes())
    for license_name, candidates in [
        (
            'ttf-dejavu',
            (
                '/usr/share/licenses/ttf-dejavu/LICENSE',
                '/usr/share/doc/fonts-dejavu-core/copyright',
                '/usr/share/doc/fonts-dejavu/copyright',
            ),
        ),
        (
            'noto-fonts',
            (
                '/usr/share/licenses/noto-fonts/LICENSE',
                '/usr/share/doc/fonts-noto-core/copyright',
                '/usr/share/doc/fonts-noto-extra/copyright',
            ),
        ),
        (
            'noto-fonts-cjk',
            (
                '/usr/share/licenses/noto-fonts-cjk/LICENSE',
                '/usr/share/doc/fonts-noto-cjk/copyright',
            ),
        ),
    ]:
        shutil.copyfile(locate(candidates, f'license `{license_name}`'), out / 'fonts' / f'{license_name}.txt')
    return fonts


for folder in ('artifacts', 'sources', 'fonts', 'runtime', 'priv'):
    (out / folder).mkdir(parents=True)
examples, characters = compile_examples()
runtime = {}
for key, suffix in [('js', '.js'), ('wasm', '_bg.wasm')]:
    file = 'glui_runtime_web' + suffix
    path = out / 'runtime' / file
    shutil.copyfile(work / 'pkg' / file, path)
    runtime[key] = f'runtime/{file}?v={digest(path.read_bytes())}'
# wasm-bindgen emits relative imports for the host's inline JS (clipboard and input).
shutil.copytree(work / 'pkg/snippets', out / 'runtime/snippets')
shutil.copyfile(work / 'pkg/glui_runtime_web.d.ts', out / 'runtime/glui_runtime_web.d.ts')
manifest = {'runtime': runtime, 'fonts': subset_fonts(characters), 'examples': examples}
if os.environ.get('GLUI_WEB_COMPILER', '1') == '1':
    manifest['compiler'] = publish_compiler()
manifest['version'] = digest(encode(manifest))
(out / 'manifest.json').write_bytes(encode(manifest))
headers = Path('web/_headers')
if headers.is_file():
    shutil.copyfile(headers, out / '_headers')

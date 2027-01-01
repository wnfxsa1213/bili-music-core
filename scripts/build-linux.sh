#!/usr/bin/env bash
# 只在本机构建并签名，不创建 tag 或上传文件。
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -sm) = 'Linux x86_64' ]]
key="$HOME/.bili-music-core/linux-update.key"
test -f "$key" && test "$(stat -c '%a' "$key")" = 600 || { echo '缺少权限为 600 的 Linux 发布私钥' >&2; exit 1; }
cargo +stable build --release --locked --bin bili-music-core
cargo +stable build --locked --example update-sign
mkdir -p dist
install -m 755 target/release/bili-music-core dist/bili-music-core-linux-x86_64
python3 - <<'PY'
import datetime, hashlib, json, pathlib, subprocess, tomllib
asset = pathlib.Path('dist/bili-music-core-linux-x86_64')
version = tomllib.loads(pathlib.Path('Cargo.toml').read_text())['package']['version']
if not all(x.isdecimal() for x in version.split('.')) or len(version.split('.')) != 3:
    raise SystemExit('仅支持三段式正式版本')
digest = hashlib.sha256(asset.read_bytes()).hexdigest()
signature = subprocess.check_output(['target/debug/examples/update-sign','--version',version,'--sha256',digest],text=True).strip()
manifest = dict(version=version, pub_date=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                url=f'https://github.com/wnfxsa1213/bili-music-core/releases/download/linux-v{version}/{asset.name}',
                sha256=digest, signature=signature)
pathlib.Path('dist/latest-linux-x86_64.json').write_text(json.dumps(manifest,indent=2)+'\n')
print(f'linux-v{version}')
PY
cargo +stable test --locked --lib verifies_release_manifest -- --ignored
(cd dist && sha256sum bili-music-core-linux-x86_64 latest-linux-x86_64.json > SHA256SUMS && sha256sum --check SHA256SUMS)

#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export ARCH=x86_64
test "$(uname -m)" = "$ARCH"
cargo build --release --locked --manifest-path native/Cargo.toml
mkdir -p dist
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
app=$work/KiZPlayer-NEO.AppDir
version=$(node --input-type=module -e "import { releaseVersion } from './packaging/portable.mjs'; console.log(releaseVersion('.'))")
mkdir -p "$app/fonts"
cp "${CARGO_TARGET_DIR:-native/target}/release/kizplayer" "$app/AppRun"
cp packaging/NOTICE.txt RELEASE.md "$app/"
node --input-type=module - "$app" <<'NODE'
import { resolve } from 'node:path';
import { copyAdapters, installDependencies } from './packaging/adapters.mjs';
import { installTools } from './packaging/tools.mjs';

const app = process.argv[2];
copyAdapters(process.cwd(), app);
installDependencies(app);
await installTools(app, resolve('dist/downloads'));
NODE
"$app/tools/node" --test native/test_extension.cjs
(
  cd "$app/native"
  ../tools/node --input-type=module -e "import './update.mjs'; import './import/spotify/archive.mjs'"
)
cp /usr/share/fonts/truetype/dejavu/DejaVuSans{,Mono}{,-Bold}.ttf "$app/fonts/"
cp /usr/share/doc/fonts-dejavu-core/copyright "$app/fonts/"
if find "$app" -type f \( -iname '*.py' -o -iname '*.pyc' -o -iname '*.pyo' -o -iname 'python[0-9]*' -o -iname 'libpython*.so*' \) -print -quit | grep -q .; then
  echo "Unexpected Python files in AppDir" >&2
  exit 1
fi
convert 'player.ico[0]' -resize 256x256 "$app/kizplayer.png"
cat > "$app/kizplayer.desktop" <<'EOF'
[Desktop Entry]
Name=KiZPlayer NEO
Type=Application
Exec=AppRun
Icon=kizplayer
Categories=AudioVideo;Audio;Player;
Terminal=false
EOF
curl -fsSL --retry 3 https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage -o "$work/tool"
echo "e8c1169c4af66c3184d7ee110713d4be04befe671fa358e2c1591ee840553b03  $work/tool" | sha256sum -c -
chmod +x "$work/tool"
"$work/tool" --appimage-extract-and-run "$app" "dist/KiZPlayer-NEO-$version-linux-x86_64.AppImage"

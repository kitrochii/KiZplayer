#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export ARCH=x86_64
test "$(uname -m)" = "$ARCH"
cargo build --release --locked --manifest-path native/Cargo.toml
mkdir -p dist
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
app=$work/KiZplayer.AppDir
mkdir -p "$app"/{native/sources,tools,fonts}
cp "${CARGO_TARGET_DIR:-native/target}/release/kizplayer" "$app/AppRun"
cp live.py music_cache.py "$app/"
cp native/{youtube,services,playlists,cloud,update}.py "$app/native/"
cp native/sources/*.py "$app/native/sources/"
cp native/spotify.cjs "$app/native/"
curl -fsSL --retry 3 https://registry.npmjs.org/playwright-core/-/playwright-core-1.66.0.tgz -o "$work/playwright.tgz"
echo "48c71e982a7bfa578df2dd534f26aab915d19e85ea7aa931ea550da25ef30890  $work/playwright.tgz" | sha256sum -c -
mkdir "$app/tools/playwright-core"
tar -xzf "$work/playwright.tgz" --strip-components=1 -C "$app/tools/playwright-core"
node=node-v22.24.0-linux-x64
curl -fsSL --retry 3 "https://nodejs.org/dist/v22.24.0/$node.tar.xz" -o "$work/node.tar.xz"
echo "d97f6cf3dcda8aac8401ffc168b0e6b6debb387a10816752e40e4bc88de33fa2  $work/node.tar.xz" | sha256sum -c -
tar -xJf "$work/node.tar.xz" -C "$work" "$node/bin/node" "$node/LICENSE"
cp "$work/$node/bin/node" "$app/tools/node"
cp "$work/$node/LICENSE" "$app/tools/NODE-LICENSE.txt"
"$app/tools/node" --version
"$app/tools/node" --test native/test_extension.cjs
if [[ -f native/telegram-api.json ]]; then
  cp native/telegram-api.json "$app/native/"
fi
cp /usr/share/fonts/truetype/dejavu/DejaVuSans{,Mono}{,-Bold}.ttf "$app/fonts/"
cp /usr/share/doc/fonts-dejavu-core/copyright "$app/fonts/"
cp /usr/share/common-licenses/GPL-3 "$app/tools/"
convert 'player.ico[0]' -resize 256x256 "$app/kizplayer.png"
cat > "$app/kizplayer.desktop" <<'EOF'
[Desktop Entry]
Name=KiZplayer
Type=Application
Exec=AppRun
Icon=kizplayer
Categories=AudioVideo;Audio;Player;
Terminal=false
EOF
python3 -m pip install --target "$work/uv" uv
uv=$work/uv/bin/uv
export UV_PYTHON_INSTALL_DIR="$work/python"
"$uv" python install 3.12 --no-bin
py=$("$uv" python find --managed-python 3.12)
cp -a "$(dirname "$(dirname "$(realpath "$py")")")" "$app/runtime"
"$uv" pip install --python "$app/runtime/bin/python3" --target "$app/media_lib" -r packaging/requirements.txt
"$uv" pip install --python "$app/runtime/bin/python3" --target "$work/encoder" imageio-ffmpeg==0.8.2
cp "$work"/encoder/imageio_ffmpeg/binaries/ffmpeg-linux* "$app/tools/ffmpeg"
chmod +x "$app/tools/ffmpeg"
"$app/tools/ffmpeg" -version
PYTHONPATH="$app/media_lib" "$app/runtime/bin/python3" -B -c 'import yt_dlp, ytmusicapi, requests'
PYTHONPATH="$app/media_lib" "$app/runtime/bin/python3" -B native/test_services.py
curl -fsSL --retry 3 https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage -o "$work/tool"
echo "e8c1169c4af66c3184d7ee110713d4be04befe671fa358e2c1591ee840553b03  $work/tool" | sha256sum -c -
chmod +x "$work/tool"
"$work/tool" --appimage-extract-and-run "$app" dist/KiZplayer-x86_64.AppImage

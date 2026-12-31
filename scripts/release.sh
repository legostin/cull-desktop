#!/bin/zsh
# Собирает подписанный выпуск: приложение, DMG, архив обновления и latest.json в папке release/.
# Ничего не публикует. Версию берёт из src-tauri/tauri.conf.json.
#   scripts/release.sh ["Что нового"]
# Нужны сертификат Developer ID Application, ключ обновлений ~/.config/space-safer/update.key,
# пароль к нему в Связке ключей («Space Safer: update key») и профиль нотариуса «space-safer».
# NOTARIZE=0 пропускает проверку в Apple: такая сборка годится только для своего Mac.
set -euo pipefail
cd "${0:A:h}/.."
V=$(plutil -extract version raw -o - src-tauri/tauri.conf.json)
NAME=$(plutil -extract productName raw -o - src-tauri/tauri.conf.json); FILE=${NAME// /-}
ID=${SIGN_AS:-$(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application: .*\)"/\1/p' | head -1)}
[[ -n $ID ]] || { echo "Нет сертификата Developer ID Application" >&2; exit 1 }
export APPLE_SIGNING_IDENTITY=$ID
export TAURI_SIGNING_PRIVATE_KEY=$(<~/.config/space-safer/update.key)
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD=$(security find-generic-password -s "Space Safer: update key" -w)
# Пути этого Mac не должны попасть в программу, которую скачивают другие.
export RUSTFLAGS="--remap-path-prefix=$HOME/.cargo=/cargo --remap-path-prefix=$PWD=/src"
export CARGO_TARGET_DIR=$PWD/target
APP="target/release/bundle/macos/$NAME.app"
OUT=release; rm -rf $OUT; mkdir $OUT
pnpm tauri build --bundles app
codesign --verify --deep --strict "$APP"
if grep -rqaF "$HOME/" "$APP"; then echo "В сборке остались пути $HOME" >&2; exit 1; fi
notarize() { xcrun notarytool submit "$1" --keychain-profile space-safer --wait }
# Сервер отметок Apple иногда не отвечает с первого раза.
staple() { for i in 1 2 3 4 5 6; do xcrun stapler staple "$1" && return; sleep $((i * 10)); done; return 1 }
if [[ ${NOTARIZE:-1} == 1 ]]; then
  ditto -c -k --keepParent "$APP" $OUT/app.zip
  notarize $OUT/app.zip; rm $OUT/app.zip
  staple "$APP"
fi
# Архив обновления делаем после отметки Apple, чтобы она была внутри.
TAR=$OUT/${FILE}_${V}_aarch64.app.tar.gz
COPYFILE_DISABLE=1 tar -czf $TAR -C "${APP:h}" "${APP:t}"
pnpm -s tauri signer sign $TAR >/dev/null
DMG=$OUT/${FILE}_${V}_aarch64.dmg
T=$(mktemp -d); ditto "$APP" "$T/${APP:t}"; ln -s /Applications $T/Applications
hdiutil create -quiet -volname "$NAME" -srcfolder $T -format UDZO -ov $DMG; rm -r $T
codesign --sign "$ID" --timestamp $DMG
if [[ ${NOTARIZE:-1} == 1 ]]; then notarize $DMG; staple $DMG; fi
V=$V FILE=$FILE NOTES=${1:-} SIG=$(<$TAR.sig) python3 - > $OUT/latest.json <<'P'
import datetime, json, os
v = os.environ["V"]
url = f"https://github.com/legostin/cull-desktop/releases/download/v{v}/{os.environ['FILE']}_{v}_aarch64.app.tar.gz"
print(json.dumps({"version": v, "notes": os.environ["NOTES"], "pub_date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    "platforms": {"darwin-aarch64": {"signature": os.environ["SIG"], "url": url}}}, ensure_ascii=False, indent=1))
P
rm $TAR.sig
ls -lh $OUT
echo "Опубликовать: gh release create v$V $OUT/* --title '$NAME $V'"

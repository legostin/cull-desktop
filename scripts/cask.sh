#!/bin/zsh
# Пишет cask для Homebrew по собранному DMG из release/. Запускать после публикации выпуска.
#   scripts/cask.sh /путь/к/homebrew-tap
set -euo pipefail
cd "${0:A:h}/.."
V=$(sed -n 's/^ *"version": "\(.*\)",$/\1/p' release/latest.json | head -1)
SHA=$(shasum -a 256 release/Cull-Desktop_${V}_aarch64.dmg | cut -d' ' -f1)
mkdir -p $1/Casks
cat > $1/Casks/cull-desktop.rb <<C
cask "cull-desktop" do
  version "$V"
  sha256 "$SHA"

  url "https://github.com/legostin/cull-desktop/releases/download/v#{version}/Cull-Desktop_#{version}_aarch64.dmg",
      verified: "github.com/legostin/cull-desktop/"
  name "Cull Desktop"
  desc "Disk space map, cleanup and growth tracking"
  homepage "https://legostin.github.io/cull-desktop/"

  livecheck do
    url :url
    strategy :github_latest
  end

  auto_updates true
  depends_on arch: :arm64
  depends_on macos: :ventura

  app "Cull Desktop.app"

  uninstall quit: "app.spacesafer.desktop"

  zap trash: [
    "~/Library/Application Support/app.spacesafer.desktop",
    "~/Library/Caches/app.spacesafer.desktop",
    "~/Library/LaunchAgents/Cull Desktop.plist",
    "~/Library/Preferences/app.spacesafer.desktop.plist",
    "~/Library/WebKit/app.spacesafer.desktop",
  ]
end
C
echo "$1/Casks/cull-desktop.rb: $V $SHA"

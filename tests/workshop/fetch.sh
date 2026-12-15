#!/usr/bin/env bash
# Disposable Linux runner only. Never use an existing Steam library or user login.
set -euo pipefail
destination=${1:?expected a new absolute destination}
[[ "$destination" == /* && ! -e "$destination" ]]
mkdir -m 700 "$destination"
export HOME="$destination"
export STEAM_PLATFORM=linux64
cd "$destination"
curl --fail --silent --show-error --max-time 90 -o steamcmd.zip \
  https://client-update.akamai.steamstatic.com/steamcmd_steamrt64.zip.7f3846cf54e62a254f0c99f654efd4a1f4b94e12
echo "4dd91ad9e05bf4d4b7b5a60e346a125a7d676d56760ecf2a95018eae41c12113  steamcmd.zip" | sha256sum --check
unzip -q steamcmd.zip steamcmd.sh linux64/steamcmd
chmod +x steamcmd.sh linux64/steamcmd
args=()
for id in 3809306528 3854597699 3622986450 3684572876 3718604798 3619913448 3842343091; do
  args+=(+workshop_download_item 108600 "$id" validate)
done
timeout 300 ./steamcmd.sh +force_install_dir "$destination/items" +login anonymous "${args[@]}" +quit > steamcmd.log 2>&1

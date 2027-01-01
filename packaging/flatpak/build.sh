#!/usr/bin/env bash
# Wrap a built rex-rune as a Flatpak and write a repository site around it:
#   build.sh <binary> <version> <site url> <out dir> [gpg key id]
# <out dir> must not exist. It gets repo/, rex-rune.flatpakref and index.html. Needs only the
# flatpak command: the runtime is fetched on the machine that installs, not here.
set -euo pipefail

binary=$(realpath "$1") version=$2 url=${3%/} out=$4 key=${5:-}
here=$(cd "$(dirname "$0")" && pwd)
resources=$here/../../resources
id=io.github.kitten_lily.rex-rune
upstream=dev.shuv.rex-rune
[[ $version =~ ^[0-9.]+$ ]] || { echo "bad version: $version" >&2; exit 1; }

mkdir "$out"
out=$(realpath "$out")
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
app=$work/app files=$work/app/files
mkdir -p "$files" "$app/var"
cp "$here/metadata" "$app/metadata"

install -Dm755 "$binary" "$files/libexec/rex-rune"
install -Dm755 "$here/rex-rune.sh" "$files/bin/rex-rune"
for tool in rex tailscale axel systemctl; do
    install -Dm755 "$here/host-tool.sh" "$files/bin/$tool"
done
install -Dm644 "$resources/../LICENSE" "$files/share/licenses/$id/LICENSE"
mkdir -p "$files/share/applications"
sed "s/$upstream/$id/g; /^TryExec=/d" "$resources/$upstream.desktop" \
    > "$files/share/applications/$id.desktop"
for size in 32 128 256; do
    install -Dm644 "$resources/icons/${size}x$size/apps/$upstream.png" \
        "$files/share/icons/hicolor/${size}x$size/apps/$id.png"
done

# What `flatpak list` and software centres show.
component="  <component type=\"desktop-application\">
    <id>$id</id>
    <name>Rex Rune</name>
    <summary>Terminal workspace for your own Rex install</summary>
    <metadata_license>CC0-1.0</metadata_license>
    <project_license>MIT</project_license>
    <description><p>kitten-lily's build of Rex Rune, a native client for Rex terminal servers. It uses the Rex installed on this machine.</p></description>
    <url type=\"homepage\">https://github.com/kitten-lily/rex-rune</url>
    <launchable type=\"desktop-id\">$id.desktop</launchable>
    <releases><release version=\"$version\" date=\"$(date -u +%F)\"/></releases>"
mkdir -p "$files/share/metainfo" "$files/share/app-info/xmls"
printf '<?xml version="1.0" encoding="UTF-8"?>\n%s\n  </component>\n' "$component" \
    > "$files/share/metainfo/$id.metainfo.xml"
printf '<?xml version="1.0" encoding="UTF-8"?>\n<components version="0.14" origin="flatpak">\n%s\n    <icon type="cached" width="128" height="128">%s.png</icon>\n    <bundle type="flatpak" runtime="org.freedesktop.Platform/x86_64/26.08">app/%s/x86_64/stable</bundle>\n  </component>\n</components>\n' \
    "$component" "$id" "$id" | gzip -n > "$files/share/app-info/xmls/$id.xml.gz"
install -Dm644 "$files/share/icons/hicolor/128x128/apps/$id.png" \
    "$files/share/app-info/icons/flatpak/128x128/$id.png"

# This is packaging, not confinement: Rex's socket alone can run anything as you, and the
# host tools need org.freedesktop.Flatpak.
permissions=(
    --share=network --share=ipc --device=dri
    --socket=wayland --socket=fallback-x11 --socket=pulseaudio --socket=ssh-auth
    # Files a terminal names, for links, uploads and downloads. Flatpak keeps the system
    # folders (/usr, /etc and so on) its own.
    --filesystem=host --filesystem=/tmp
    # A personal server's socket, and a machine-wide one's. The first is made if it is missing,
    # so a server set up while the app runs is found.
    --filesystem=xdg-run/rex:create --filesystem=/run/rex
    # SSH agents Settings can pick.
    --filesystem=xdg-run/gcr --filesystem=xdg-run/keyring --filesystem=xdg-run/gnupg
    --filesystem=xdg-run/ssh-agent.socket --filesystem=xdg-run/openssh_agent
    --filesystem=xdg-run/yubikey-agent
    --talk-name=org.freedesktop.Flatpak
    --talk-name=org.freedesktop.Notifications
    --talk-name=org.freedesktop.FileManager1
)
flatpak build-finish "$app" --command=rex-rune "${permissions[@]}"
sign=()
[[ -z $key ]] || sign=(--gpg-sign="$key")
flatpak build-export --arch=x86_64 "${sign[@]}" --subject="Rex Rune $version" \
    "$out/repo" "$app" stable
flatpak build-update-repo "${sign[@]}" --title="Rex Rune (kitten-lily)" --default-branch=stable \
    "$out/repo"

{
    echo "[Flatpak Ref]"
    echo "Title=Rex Rune (kitten-lily)"
    echo "Name=$id"
    echo "Branch=stable"
    echo "Url=$url/repo/"
    echo "SuggestRemoteName=rex-rune-kitten-lily"
    echo "Homepage=https://github.com/kitten-lily/rex-rune"
    echo "RuntimeRepo=https://dl.flathub.org/repo/flathub.flatpakrepo"
    echo "IsRuntime=false"
    [[ -z $key ]] || echo "GPGKey=$(gpg --export "$key" | base64 -w0)"
} > "$out/rex-rune.flatpakref"

cat > "$out/index.html" <<HTML
<!doctype html><html lang="en"><meta charset="utf-8"><title>Rex Rune Flatpak</title>
<h1>Rex Rune $version</h1>
<p>kitten-lily's build of <a href="https://github.com/kitten-lily/rex-rune">Rex Rune</a>, for Linux x86_64.</p>
<pre>flatpak install --user $url/rex-rune.flatpakref</pre>
HTML

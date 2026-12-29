#!/bin/sh
set -eu
umask 022
die() { echo "$*" >&2; exit 1; }
usage() { die "usage: sh install.sh {install|upgrade} vX.Y.Z DIR | revert | uninstall"; }

root=${DESTDIR:-}
base=$root/opt/hybridscale-host
conf=$root/etc/hybridscale
units=$root/etc/systemd/system
rc=$root/etc/init.d/hybridscale-host
src=$(dirname "$0")
action=${1:-}

release() {
    case $1 in *[!v0-9.]*) return 1 ;; esac
    echo "$1" | grep -Eq '^v[0-9]+\.[0-9]+\.[0-9]+$'
}

target() {
    link=$(readlink "$base/$1") || die "No $1 release"
    case $link in
        releases/*) release "${link#releases/}" || die "Invalid $1 release" ;;
        *) die "Invalid $1 link" ;;
    esac
    [ -d "$base/$link" ] && [ ! -L "$base/$link" ] || die "Unknown $1 release"
    echo "$link"
}

case $action in
    install|upgrade)
        [ "$#" = 3 ] || usage
        version=$2
        release "$version" || usage ;;
    revert|uninstall) [ "$#" = 1 ] || usage ;;
    *) usage ;;
esac

unused() {
    [ ! -e "$1" ] && [ ! -L "$1" ] || die "Already exists: $1"
}

if [ "$action" = install ]; then
    unused "$base"
    init=${INIT:-systemd}
    case $init in
        systemd)
            unused "$units/hybridscale-host.service"
            unused "$units/hybridscale-host.timer" ;;
        openrc) unused "$rc" ;;
        *) die "Set INIT=systemd or INIT=openrc" ;;
    esac
    mkdir -p "$root/opt"
else
    [ ! -L "$base" ] && [ ! -L "$base/releases" ] || die "Unexpected package symlink"
    [ -f "$base/init" ] && [ ! -L "$base/init" ] || die "Missing package identity"
    init=$(cat "$base/init")
    case $init in systemd|openrc) ;; *) die "Unknown host installation" ;; esac
fi

# Record the complete private tree and the selected init files, not the
# operator's configuration. Link targets change independently on revert.
inventory() (
    cd "$root/"
    pkg=opt/hybridscale-host
    find "$pkg" ! -path "$pkg/manifest" ! -path "$pkg/current" ! -path "$pkg/previous" -print
    set -- "$pkg/init" "$pkg/run"
    if [ "$init" = systemd ]; then
        set -- "$@" etc/systemd/system/hybridscale-host.service etc/systemd/system/hybridscale-host.timer
    else
        set -- "$@" etc/init.d/hybridscale-host
    fi
    for dir in "$pkg"/releases/*; do
        release "${dir##*/}" && [ ! -L "$dir" ] || die "Unexpected release: $dir"
        set -- "$@" "$dir/hybridscale" "$dir/hybridscale.sha256"
    done
    for file do
        [ -f "$file" ] && [ ! -L "$file" ] || die "Not a package file: $file"
    done
    sha256sum "$@"
)

manifest() {
    inventory >"$tmp/files"
    LC_ALL=C sort "$tmp/files" >"$tmp/manifest"
}

tmp=$(mktemp -d "$root/opt/.hybridscale-host.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
next=
if [ "$action" != install ]; then
    old=$(target current)
    if [ -e "$base/previous" ] || [ -L "$base/previous" ]; then
        next=$(target previous)
    fi
fi
if [ "$action" = uninstall ] || [ "$action" = upgrade ]; then
    [ -f "$base/manifest" ] && [ ! -L "$base/manifest" ] || die "Missing package manifest"
    manifest
    cmp "$tmp/manifest" "$base/manifest" || die "Package changed; inspect before $action"
fi

if [ "$action" = uninstall ]; then
    if [ "$init" = systemd ]; then
        rm -f "$units/hybridscale-host.service" "$units/hybridscale-host.timer"
    else
        rm -f "$rc"
    fi
    rm -f "$base/current" "$base/previous" "$base/run"
    for dir in "$base"/releases/*; do
        rm -f "$dir/hybridscale" "$dir/hybridscale.sha256"
        rmdir "$dir"
    done
    rmdir "$base/releases"
    rm "$base/init" "$base/manifest"
    rmdir "$base"
    exit 0
fi

if [ "$action" = revert ]; then
    [ -n "$next" ] || die "No previous release"
    test -x "$base/$next/hybridscale" || die "Missing previous executable"
    (cd "$base/$next" && sha256sum -c hybridscale.sha256)
else
    archive=hybridscale-$version-linux-amd64.tar.gz
    cp "$3/$archive" "$tmp/$archive"
    (cd "$tmp" && sha256sum "$archive" >archive.sha256)
    cmp "$tmp/archive.sha256" "$3/$archive.sha256" || die "Checksum mismatch: $archive"
    next=releases/$version
    unused "$base/$next"
    mkdir "$tmp/release"
    tar -xOzf "$tmp/$archive" hybridscale >"$tmp/release/hybridscale"
    test -s "$tmp/release/hybridscale"
    chmod 0755 "$tmp/release/hybridscale"
    (cd "$tmp/release" && sha256sum hybridscale >hybridscale.sha256)
    if [ "$action" = install ]; then
        mkdir -p "$base/releases" "$conf"
        echo "$init" >"$base/init"
        install -m 0755 "$src/run" "$base/run"
        if [ "$init" = systemd ]; then
            mkdir -p "$units"
            install -m 0644 "$src/hybridscale-host.service" "$units/"
            install -m 0644 "$src/hybridscale-host.timer" "$units/"
        else
            mkdir -p "$root/etc/init.d"
            install -m 0755 "$src/hybridscale-host.openrc" "$rc"
        fi
    fi
    mv -T "$tmp/release" "$base/$next"
    manifest
    mv -Tf "$tmp/manifest" "$base/manifest"
fi

# Prepare both links before changing a live selection. On upgrade, retain the
# current release first. On revert, activate the fallback before replacing it.
ln -s "$next" "$tmp/current"
if [ "$action" != install ]; then
    ln -s "$old" "$tmp/previous"
fi
if [ "$action" = upgrade ]; then
    mv -Tf "$tmp/previous" "$base/previous"
fi
mv -Tf "$tmp/current" "$base/current"
if [ "$action" = revert ]; then
    mv -Tf "$tmp/previous" "$base/previous"
fi

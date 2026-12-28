#!/usr/bin/env bash
# Makes the archive of a release for this system, and tries it in a throwaway home.
#
#   scripts/package.sh [--out DIR]
#
# On Linux the program needs the C library of the system that built it, or a newer one. Releases are built on
# Ubuntu 24.04 (glibc 2.39): DuckDB's official library needs the C++ library of GCC 13, which older ones do
# not have. Prints the path of the archive last.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd -P)
cd "$ROOT"
out="$ROOT/dist"
while [ $# -gt 0 ]; do
    case "$1" in
        --out) out=${2:?--out needs a folder}; shift 2 ;;
        -h | --help) awk 'NR > 1 { if (!/^#/) exit; sub(/^# ?/, ""); print }' "$0"; exit 0 ;;
        *) echo "package: unknown argument: $1" >&2; exit 2 ;;
    esac
done
arch=$(uname -m)
arch=${arch/arm64/aarch64}
case "$(uname -s)" in
    Darwin) system=macos target="$arch-apple-darwin" ;;
    Linux) system=linux target="$arch-unknown-linux-gnu" ;;
    *) echo "package: only macOS and Linux" >&2; exit 2 ;;
esac
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
name="dragonfly-$version-$system-$arch"
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}/ship

scripts/duckdb.sh
export MACOSX_DEPLOYMENT_TARGET=13.0
RUSTFLAGS="--remap-path-prefix=$ROOT=. --remap-path-prefix=$HOME=~" \
    cargo build --locked --release -p dragonfly --target "$target" --target-dir "$TARGET"

work=$(mktemp -d "${TMPDIR:-/tmp}/dragonfly-package.XXXXXX")
trap 'rm -rf -- "${work:?}"' EXIT
folder="$work/$name"
mkdir -p "$folder"
cp "$TARGET/$target/release/dragonfly" "$folder/"
git ls-files README.md CHANGELOG.md CONTRIBUTING.md LICENSE THIRD-PARTY-NOTICES.txt docs >"$work/files"
while IFS= read -r f; do
    mkdir -p "$folder/$(dirname "$f")"
    case "$f" in
        # What is not in the archive is in the repository.
        *.md) sed -E "s#\]\((\.\./)*((crates|data|scripts|licences|\.github)/)#](https://github.com/omakasekim/Dragonfly/blob/v$version/\2#g" \
            "$f" >"$folder/$f" ;;
        *) cp "$f" "$folder/$f" ;;
    esac
done <"$work/files"
python3 -I scripts/gate-scan.py links "$folder"
cp scripts/install.sh "$folder/"
mkdir -p "$out"
# Without the name of whoever packs it.
case $(tar --version 2>/dev/null) in
    *GNU*) owner=(--owner=0 --group=0 --numeric-owner) ;;
    *) owner=(--uid 0 --gid 0 --uname '' --gname '') ;;
esac
COPYFILE_DISABLE=1 tar -C "$work" "${owner[@]}" -czf "$out/$name.tar.gz" "$name"
python3 -I scripts/gate-scan.py names "$out/$name.tar.gz"
(cd "$out" && if command -v sha256sum >/dev/null; then sha256sum "$name.tar.gz"; else shasum -a 256 "$name.tar.gz"; fi >"$name.tar.gz.sha256")

# As somebody would who has just downloaded it.
mkdir "$work/new" "$work/home"
tar -C "$work/new" -xzf "$out/$name.tar.gz"
if [ "$system" = macos ]; then
    # With the mark that a browser leaves: it says what to do, before macOS refuses it with a window.
    cp -R "$work/new/$name" "$work/marked"
    xattr -w com.apple.quarantine "0083;00000000;Browser;" "$work/marked/dragonfly"
    if said=$(env -i HOME="$work/home" PATH="/usr/bin:/bin:/usr/sbin:/sbin" "$work/marked/install.sh" 2>&1); then
        echo "package: install.sh does not notice that macOS will block the program" >&2
        exit 1
    fi
    grep -q "xattr -dr com.apple.quarantine .*/marked" <<<"$said"
    [ ! -e "$work/home/.local" ]
fi
env -i HOME="$work/home" PATH="/usr/bin:/bin:/usr/sbin:/sbin" TMPDIR="$work" "$work/new/$name/install.sh"
env -i HOME="$work/home" PATH="$work/home/.local/bin:/usr/bin:/bin:/usr/sbin:/sbin" TMPDIR="$work" scripts/smoke.sh "$version"
env -i HOME="$work/home" PATH="/usr/bin:/bin:/usr/sbin:/sbin" TMPDIR="$work" "$work/new/$name/install.sh" --uninstall
[ ! -e "$work/home/.local/bin/dragonfly" ]
echo "$out/$name.tar.gz"

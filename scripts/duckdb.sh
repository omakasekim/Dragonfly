#!/bin/sh
# scripts/duckdb.sh [FOLDER]: fetches the official static library of DuckDB for this system into FOLDER (.duckdb), about
# 30 MB from github.com/duckdb, and checks its SHA-256. Compiling DuckDB would take very long and gigabytes of memory.
set -eu
version=2.0.1 # the one that the crate `duckdb` in Cargo.toml is made for
cd "$(dirname "$0")/.."
to=${1:-.duckdb}
case "$(uname -s)-$(uname -m)" in
Darwin-arm64) name=osx-arm64 sum=adaada35202db67d010b06277320aa700f1313d9997b549a948349c9fd749a41 ;;
Darwin-x86_64) name=osx-amd64 sum=c4458122a44182f8e790d2b1e731139d7f8437ce0b14fe5a0e461612979db76b ;;
Linux-x86_64) name=linux-amd64 sum=2d5655fd5948dfb0cd16df5fc8f7cdf0b37948374cf0629af995cf4a5e3a4c82 ;;
Linux-aarch64 | Linux-arm64) name=linux-arm64 sum=3d581ff935f1836363cc459e640737cdc1892ab3ed69e74853e93f01d9d071f0 ;;
*)
  echo "duckdb.sh: DuckDB has no static library for $(uname -s) $(uname -m)" >&2
  exit 1
  ;;
esac
if [ "$(cat "$to/VERSION" 2>/dev/null || true)" = "$version $name $sum" ]; then
  echo "DuckDB $version for $name is there: $to"
  exit 0
fi
work=$(mktemp -d "${TMPDIR:-/tmp}/dragonfly-duckdb.XXXXXX")
trap 'rm -rf "$work"' EXIT
url=https://github.com/duckdb/duckdb/releases/download/v$version/duckdb-static-libs-$name.tar.gz
echo "fetching $url"
curl --proto '=https' --tlsv1.2 -fsSL --retry 3 --max-time 900 -o "$work/a.tar.gz" "$url"
if command -v sha256sum >/dev/null 2>&1; then
  got=$(sha256sum "$work/a.tar.gz")
else
  got=$(shasum -a 256 "$work/a.tar.gz")
fi
if [ "${got%% *}" != "$sum" ]; then
  echo "duckdb.sh: the SHA-256 is ${got%% *} and not $sum: nothing was unpacked" >&2
  exit 1
fi
mkdir "$work/new"
tar -xzf "$work/a.tar.gz" -C "$work/new"
printf '%s\n' "$version $name $sum" >"$work/new/VERSION"
rm -rf "$to"
mkdir -p "$(dirname "$to")"
mv "$work/new" "$to"
echo "DuckDB $version for $name is in $to"

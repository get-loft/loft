#!/usr/bin/env bash
# Builds the program Linux computers run in helper mode (ADR 0014) on this Mac, for x86_64 Linux, from commit <commit>
# of this checkout:
#
#   scripts/build-linux-helper.sh <folder> <commit>
#
# leaves it at <folder>/loft-<commit>. It is one file with no libraries of its own to find (musl), so it runs on any
# Linux. All else it needs stays in <folder> too: a clone at that commit (never the checkout, which may have moved on),
# cargo's output, and Zig, whose C compiler builds for Linux. Zig comes from its own site, once, and is used only when
# it has the checksum below. The Rust target is added with rustup.
set -euo pipefail

zig=0.17.1
case "$(uname -s) $(uname -m)" in
  "Darwin arm64") zig_arch=aarch64 zig_sum=75f1bc7a1e9852f17ec9a0c1895f767c4ec56d46bc8a834920eece1d0359dd8d ;;
  "Darwin x86_64") zig_arch=x86_64 zig_sum=9af07b20319fbd0c92ee46ad23e81d6a782b1aaea2cfb8dcbff35f1d2c7ddbb7 ;;
  *) echo "error: the Linux helper is built on a Mac" >&2; exit 1 ;;
esac
target=x86_64-unknown-linux-musl

[ $# -eq 2 ] || { echo "usage: $0 <folder> <commit>" >&2; exit 2; }
mkdir -p "$1"
folder=$(cd "$1" && pwd -P)
commit=$2
repo=$(dirname "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)")

# One at a time: a Loft that restarted may start another while this one still builds.
if [ -z "${LOFT_LINUX_LOCKED:-}" ]; then
  LOFT_LINUX_LOCKED=1 exec /usr/bin/lockf -k "$folder/lock" bash "${BASH_SOURCE[0]}" "$folder" "$commit"
fi
[ ! -x "$folder/loft-$commit" ] || exit 0

command -v rustup >/dev/null || { echo "error: rustup isn't on this Mac, and adding Rust's Linux target needs it (https://rustup.rs)" >&2; exit 1; }

if [ ! -x "$folder/zig-$zig/zig" ]; then
  rm -rf "$folder"/zig-* "$folder/zig.tar.xz"
  curl -fsSL --retry 2 -o "$folder/zig.tar.xz" "https://ziglang.org/download/$zig/zig-$zig_arch-macos-$zig.tar.xz" ||
    { echo "error: Zig, which builds for Linux, couldn't be downloaded from ziglang.org" >&2; exit 1; }
  echo "$zig_sum  $folder/zig.tar.xz" | shasum -a 256 -c - >/dev/null 2>&1 ||
    { rm -f "$folder/zig.tar.xz"; echo "error: the Zig that was downloaded doesn't match its checksum" >&2; exit 1; }
  mkdir "$folder/zig-new"
  tar -xf "$folder/zig.tar.xz" -C "$folder/zig-new" --strip-components 1
  mv "$folder/zig-new" "$folder/zig-$zig"
  rm "$folder/zig.tar.xz"
fi
# As a C compiler and linker for Linux. Rust's crates name the target in a way Zig doesn't know.
cat > "$folder/cc" <<EOF
#!/bin/bash
args=()
for a in "\$@"; do case "\$a" in --target=*) ;; *) args+=("\$a") ;; esac; done
exec "$folder/zig-$zig/zig" cc -target x86_64-linux-musl "\${args[@]}"
EOF
printf '#!/bin/bash\nexec "%s" ar "$@"\n' "$folder/zig-$zig/zig" > "$folder/ar"
chmod +x "$folder/cc" "$folder/ar"

# It shares the checkout's objects, so it holds only the files.
[ -d "$folder/src/.git" ] || { rm -rf "$folder/src"; git clone -q --shared --no-checkout "$repo" "$folder/src"; }
git -C "$folder/src" checkout -q --force --detach "$commit"

cd "$folder/src/backend"
rustup target add "$target" >/dev/null
export CC_x86_64_unknown_linux_musl="$folder/cc" AR_x86_64_unknown_linux_musl="$folder/ar"
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER="$folder/cc"
# Zig brings the C library's own start files.
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_RUSTFLAGS="-Clink-self-contained=no"
export ZIG_GLOBAL_CACHE_DIR="$folder/zig-cache" ZIG_LOCAL_CACHE_DIR="$folder/zig-cache"
# Without the features only the Loft in charge uses.
nice cargo build --release --locked --no-default-features --target "$target" --target-dir "$folder/target"
cp "$folder/target/$target/release/loft" "$folder/loft.new"
rm -f "$folder"/loft-*
mv "$folder/loft.new" "$folder/loft-$commit"

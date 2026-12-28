#!/usr/bin/env bash
# Checks, builds or tests WEEP for Windows from a Linux machine with Nix: cargo for the
# target x86_64-pc-windows-gnu, MinGW-w64's GCC from nixpkgs for the C the crates build,
# and the standard library built from the source of the rustc in use (-Zbuild-std), so no
# rustup target is needed. `test` runs the test binaries under Wine.
#
#   tools/windows/cross.sh check [cargo args]    e.g. check -p weep --all-targets
#   tools/windows/cross.sh clippy [cargo args]
#   tools/windows/cross.sh test [cargo args]     e.g. test -p weep-toolchain job::
#
# What it proves: `check` and `clippy` that the `cfg(windows)` code type-checks (the app
# too, gpui's Windows platform included); `test` that it runs under Wine, which is not
# Windows: a test passing there says nothing about how Windows itself behaves.
#
# The standard library's source is `library/` of the rustc's own source tarball
# (`rustc-<version>-src.tar.gz`, looked for in the Nix store), unpacked once into
# target/rust-src-<version>; with rustup's `rust-src` component that one is used instead.
# When the store has no tarball and <nixpkgs>' rustc is the one in use, its `rustc.src` is
# fetched; for another rustc the script ends naming the command that fetches it.
# The first run fetches MinGW (some 120 MB) and, for `test`, Wine (some 75 MB) from the
# Nix cache. The Wine prefix is target/wine, made on first use.
set -euo pipefail

cd "$(dirname "$0")/../.."
command=${1:?usage: tools/windows/cross.sh check|clippy|test [cargo args]}
shift

version=$(rustc -V | awk '{print $2}')
sysroot=$(rustc --print sysroot)
target_dir=${CARGO_TARGET_DIR:-target}
# An absolute CARGO_TARGET_DIR is used as it is, a relative one from the checkout's root.
case $target_dir in /*) ;; *) target_dir="$PWD/$target_dir" ;; esac
if [ -d "$sysroot/lib/rustlib/src/rust/library" ]; then
    library="$sysroot/lib/rustlib/src/rust/library"
else
    library="$target_dir/rust-src-$version/library"
    if [ ! -f "$library/Cargo.lock" ]; then
        # `|| true`: with none, ls fails and pipefail would end the script before its message.
        find_tarball() { ls -d /nix/store/*-rustc-"$version"-src.tar.gz 2>/dev/null | head -1 || true; }
        tarball=$(find_tarball)
        if [ -z "$tarball" ] &&
            [ "$(nix-instantiate --eval '<nixpkgs>' -A rustc.version 2>/dev/null)" = "\"$version\"" ]; then
            # <nixpkgs>' own rustc is the one in use: its source comes as MinGW does.
            nix-build '<nixpkgs>' -A rustc.src --no-out-link >/dev/null
            tarball=$(find_tarball)
        fi
        if [ -z "$tarball" ]; then
            echo "no source of rustc $version: neither rustup's rust-src nor" \
                "rustc-$version-src.tar.gz in the Nix store." >&2
            # The rustc in use is not <nixpkgs>' own: its derivation names the tarball, when
            # the store still holds the derivation; else the address nixpkgs' rustc fetches.
            deriver=$(nix-store -q --deriver "$sysroot" 2>/dev/null || true)
            source_drv=
            if [ -f "$deriver" ]; then
                source_drv=$(nix-store -q --requisites "$deriver" 2>/dev/null |
                    grep -- "-rustc-$version-src.tar.gz.drv\$" | head -1 || true)
            fi
            if [ -n "$source_drv" ]; then
                echo "Fetch it with: nix-store --realise $source_drv" >&2
            else
                echo "Fetch it with: nix-prefetch-url --name rustc-$version-src.tar.gz" \
                    "https://static.rust-lang.org/dist/rustc-$version-src.tar.gz" >&2
            fi
            exit 1
        fi
        mkdir -p "$target_dir/rust-src-$version"
        tar xzf "$tarball" -C "$target_dir/rust-src-$version" --strip-components=1 \
            --wildcards "rustc-$version-src/library/*"
    fi
fi

pthreads=$(nix-build '<nixpkgs>' -A pkgsCross.mingwW64.windows.pthreads --no-out-link)
# cmake: tree-sitter's `wasm` feature builds wasmtime's C API with it.
packages=(pkgsCross.mingwW64.stdenv.cc cmake)
if [ "$command" = test ]; then
    packages+=(wineWow64Packages.stable)
fi

export RUSTC_BOOTSTRAP=1
# Cargo's hook for a standard library source outside the sysroot.
export __CARGO_TESTS_ONLY_SRC_ROOT="$library"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="-L native=$pthreads/lib"
# The C that includes <sched.h> or <pthread.h> (aws-lc-sys) finds them in pthreads' own folder.
export CFLAGS_x86_64_pc_windows_gnu="${CFLAGS_x86_64_pc_windows_gnu:+$CFLAGS_x86_64_pc_windows_gnu }-I$pthreads/include"
# nix-shell sets CC and AR for the host; the C of the crates is the target's.
export CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc AR_x86_64_pc_windows_gnu=x86_64-w64-mingw32-ar
export WINEPREFIX="$target_dir/wine" WINEDEBUG=-all WINEDLLOVERRIDES="mscoree,mshtml="
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER=wine
unset DISPLAY WAYLAND_DISPLAY

args=$(printf '%q ' "$@")
nix-shell -p "${packages[@]}" --run "
    set -e
    if [ $command = test ] && [ ! -d \"\$WINEPREFIX\" ]; then wineboot -i; wineserver -w; fi
    cargo $command -Zbuild-std --target x86_64-pc-windows-gnu $args
"

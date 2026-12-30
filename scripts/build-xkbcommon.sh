#!/usr/bin/env bash
# Build the pinned libxkbcommon used by Cocoa-Way's legacy macOS target.
#
# Homebrew bottles and default source builds use the host SDK's deployment
# target, which currently raises the app's LSMinimumSystemVersion far above
# 10.15. This script pins the source, verifies its checksum, and passes an
# explicit -mmacosx-version-min so the installed dylib can be bundled.
set -euo pipefail

VERSION="1.13.3"
# Commit behind tag xkbcommon-1.13.3, used instead of the mutable tag archive.
COMMIT="0d62b9dd1598fae61c7432501ee038446a4f9cf8"
URL="https://github.com/xkbcommon/libxkbcommon/archive/${COMMIT}.tar.gz"
SHA256="8c9899a5652b7db5396d7bd7e522da9166e229a8a2c67ef4e6d2d03d3de28e6f"

usage() {
    cat >&2 <<'EOF'
usage: scripts/build-xkbcommon.sh --arch <arm64|x86_64> --prefix <dir> [options]

Options:
  --minimum <version>  macOS deployment target (default: 10.15)
  --cache <dir>        download/build cache (default: ~/.cache/cocoa-way/xkbcommon)
  --source <dir>       use an existing libxkbcommon source tree
  -h, --help           show this help

The result is installed under <prefix>/lib, with pkg-config metadata in
<prefix>/lib/pkgconfig. Set PKG_CONFIG_PATH to that directory before building.
EOF
}

arch=""
prefix=""
minimum="10.15"
cache="${XKBCOMMON_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/cocoa-way/xkbcommon}"
source_dir=""

while [[ $# -gt 0 ]]; do
    case "$1" in
        --arch)
            arch=${2:-}
            shift 2
            ;;
        --prefix)
            prefix=${2:-}
            shift 2
            ;;
        --minimum)
            minimum=${2:-}
            shift 2
            ;;
        --cache)
            cache=${2:-}
            shift 2
            ;;
        --source)
            source_dir=${2:-}
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "error: unknown argument: $1" >&2
            usage
            exit 2
            ;;
    esac
done

case "${arch}" in
    arm64) cross_cpu_family="aarch64" ;;
    x86_64) cross_cpu_family="x86_64" ;;
    *)
        echo "error: --arch must be arm64 or x86_64" >&2
        usage
        exit 2
        ;;
esac

if [[ -z "${prefix}" ]]; then
    echo "error: --prefix is required" >&2
    usage
    exit 2
fi

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "error: libxkbcommon must be built on macOS" >&2
    exit 1
fi

for tool in meson ninja clang pkg-config install_name_tool lipo shasum tar curl codesign; do
    if ! command -v "${tool}" >/dev/null 2>&1; then
        echo "error: missing build tool: ${tool}" >&2
        exit 1
    fi
done

# libxkbcommon generates its keymap parser with bison >= 3.6. macOS ships an
# ancient /usr/bin/bison and Homebrew's bison is keg-only, so prefer the
# Homebrew copy when the first bison on PATH is too old.
bison_is_recent() {
    local bin=$1
    [[ -n "${bin}" && -x "${bin}" ]] || return 1
    "${bin}" --version 2>/dev/null | head -1 |
        awk '{ split($NF, v, "."); exit !(v[1] > 3 || (v[1] == 3 && v[2] >= 6)) }'
}

if ! bison_is_recent "$(command -v bison || true)"; then
    brew_bison="$(brew --prefix bison 2>/dev/null || true)/bin/bison"
    if bison_is_recent "${brew_bison}"; then
        PATH="$(dirname "${brew_bison}"):${PATH}"
        export PATH
    fi
fi

if ! bison_is_recent "$(command -v bison || true)"; then
    echo "error: libxkbcommon requires bison >= 3.6 (run: brew install bison)" >&2
    exit 1
fi

mkdir -p "${prefix}"
prefix=$(cd "${prefix}" && pwd -P)

if [[ -z "${source_dir}" ]]; then
    mkdir -p "${cache}"
    cache=$(cd "${cache}" && pwd -P)
    archive="${cache}/libxkbcommon-${COMMIT}.tar.gz"

    if [[ ! -f "${archive}" ]]; then
        echo "Downloading libxkbcommon ${VERSION}..."
        curl --fail --location --silent --show-error "${URL}" -o "${archive}.part"
        mv "${archive}.part" "${archive}"
    fi

    echo "${SHA256}  ${archive}" | shasum -a 256 -c -

    source_dir="${cache}/source-${COMMIT}"
    if [[ ! -f "${source_dir}/meson.build" ]]; then
        rm -rf "${source_dir}"
        mkdir -p "${source_dir}"
        tar -xzf "${archive}" -C "${source_dir}" --strip-components=1
    fi
fi

if [[ ! -f "${source_dir}/meson.build" ]]; then
    echo "error: ${source_dir} is not a libxkbcommon source tree" >&2
    exit 1
fi

mkdir -p "${cache}"
cache=$(cd "${cache}" && pwd -P)

build_dir="${cache}/build-${arch}-${minimum}"
rm -rf "${build_dir}"

common_args=(
    "--prefix=${prefix}"
    "--default-library=shared"
    "-Denable-x11=false"
    "-Denable-wayland=false"
    "-Denable-xkbregistry=false"
    "-Denable-tools=false"
    "-Denable-docs=false"
    "-Denable-bash-completion=false"
    "-Dxkb-config-root=/usr/share/X11/xkb"
)

export MACOSX_DEPLOYMENT_TARGET="${minimum}"

if [[ "$(uname -m)" == "${arch}" ]]; then
    meson setup "${build_dir}" "${source_dir}" "${common_args[@]}" \
        "-Dc_args=-arch ${arch} -mmacosx-version-min=${minimum}" \
        "-Dc_link_args=-arch ${arch} -mmacosx-version-min=${minimum}"
else
    cross_file="${cache}/cross-${arch}.ini"
    if [[ "${arch}" == "x86_64" ]]; then
        exe_wrapper="['arch', '-x86_64']"
    else
        exe_wrapper="['arch', '-arm64']"
    fi
    cat >"${cross_file}" <<EOF
[binaries]
c = 'clang'
ar = 'ar'
strip = 'strip'
pkg-config = 'pkg-config'
pkgconfig = 'pkg-config'
exe_wrapper = ${exe_wrapper}

[host_machine]
system = 'darwin'
cpu_family = '${cross_cpu_family}'
cpu = '${arch}'
endian = 'little'

[properties]
needs_exe_wrapper = true

[built-in options]
c_args = ['-arch', '${arch}', '-mmacosx-version-min=${minimum}']
c_link_args = ['-arch', '${arch}', '-mmacosx-version-min=${minimum}']
EOF
    meson setup "${build_dir}" "${source_dir}" "${common_args[@]}" --cross-file "${cross_file}"
fi

ninja -C "${build_dir}" install

dylib="${prefix}/lib/libxkbcommon.0.dylib"
if [[ ! -e "${dylib}" ]]; then
    echo "error: expected ${dylib} after install" >&2
    exit 1
fi

# Cargo-linked test/bundle binaries should find the build-tree dylib directly;
# bundle-macos-app.sh later rewrites this to @rpath for the app bundle.
link_target=$(readlink "${dylib}" || true)
if [[ -n "${link_target}" ]]; then
    case "${link_target}" in
        /*) real_dylib="${link_target}" ;;
        *) real_dylib="${prefix}/lib/${link_target}" ;;
    esac
else
    real_dylib="${dylib}"
fi
install_name_tool -id "${dylib}" "${real_dylib}"
# install_name_tool invalidates the linker's ad-hoc signature; arm64 refuses
# to load unsigned code, including from cargo test binaries.
codesign --force --sign - --timestamp=none "${real_dylib}"

if ! lipo -archs "${dylib}" | tr ' ' '\n' | grep -qx "${arch}"; then
    echo "error: ${dylib} does not contain the ${arch} slice" >&2
    exit 1
fi

if [[ ! -f "${prefix}/lib/pkgconfig/xkbcommon.pc" ]]; then
    echo "error: missing pkg-config metadata under ${prefix}" >&2
    exit 1
fi

printf 'libxkbcommon %s (%s, macOS %s+) installed at %s\n' \
    "${VERSION}" "${arch}" "${minimum}" "${prefix}"

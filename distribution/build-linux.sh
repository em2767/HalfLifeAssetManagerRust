#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

if [ -z "${ARCH:-}" ]; then
    case "$(uname -m)" in
        x86_64|amd64) export ARCH=x86_64 ;;
        aarch64|arm64) export ARCH=aarch64 ;;
    esac
fi

if [ -n "${RUNE_BIN:-}" ]; then
    rune="$RUNE_BIN"
else
    rune="$(command -v rune || true)"
fi
if [ -z "$rune" ] || [ ! -x "$rune" ]; then
    echo "rune CLI not found. Set RUNE_BIN or put rune on PATH (see distribution/README.md)." >&2
    exit 1
fi

target_dir="${CARGO_TARGET_DIR:-$root/target}"
out_dir="${OUT_DIR:-dist/linux}"
formats="${FORMATS:-tar-gz,deb}"
has_format() {
    case ",$formats," in
        *,"$1",*) return 0 ;;
        *) return 1 ;;
    esac
}

if [ "${SKIP_BUILD:-0}" != "1" ]; then
    cargo build --release -p hlam -p hlam-cli
fi

bin="$target_dir/release/hlam"
cli="$target_dir/release/hlam-cli"
if [ ! -f "$bin" ]; then
    echo "Binary not found: $bin" >&2
    exit 1
fi
if [ ! -f "$cli" ]; then
    echo "CLI binary not found: $cli" >&2
    exit 1
fi

version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1 | tr -d '\r')"
deb_version="${version//-/\~}"
build_version="${version%%-*}"
case "$ARCH" in
    x86_64|amd64) deb_arch="amd64" ;;
    aarch64|arm64) deb_arch="arm64" ;;
    *) deb_arch="$ARCH" ;;
esac
linux_dir="$out_dir/hlam-linux-${ARCH}"
app_id="com.eme22.hlam"

# 1. Let the pinned Rune packager assemble the FHS tree (desktop file, icons, resources).
"$rune" bundle --manifest-path Cargo.toml --bin-path "$bin" \
    --format linux-dir --out-dir "$out_dir"

if [ ! -d "$linux_dir" ]; then
    echo "Expected Linux FHS directory missing: $linux_dir" >&2
    exit 1
fi

# 2. Add the headless console CLI beside the GUI binary. Rune resources live under usr/share,
#    so hlam-cli is installed explicitly as an executable in /usr/bin.
mkdir -p "$linux_dir/usr/bin"
install -m 755 "$cli" "$linux_dir/usr/bin/hlam-cli"

# 3. Stage a normalized copy on the Linux filesystem. NTFS/9p mounts (e.g. WSL /mnt/e) report
#    every file as 0777; archives and dpkg-deb need real Unix modes and permissions.
stage_parent="$(mktemp -d "${TMPDIR:-/tmp}/hlam-pack.XXXXXX")"
cleanup() { rm -rf "$stage_parent"; }
trap cleanup EXIT
stage_dir="$stage_parent/$(basename "$linux_dir")"
mkdir -p "$stage_dir"
cp -a "$linux_dir/." "$stage_dir/"
find "$stage_dir" -type d -exec chmod 755 {} +
find "$stage_dir" -type f -exec chmod 644 {} +
chmod 755 "$stage_dir/usr/bin/hlam" "$stage_dir/usr/bin/hlam-cli"

artifacts=()

# 4. Portable tar.gz with the same top-level directory prefix Rune uses.
if has_format tar-gz; then
    tar_gz="$out_dir/hlam-linux-${ARCH}.tar.gz"
    rm -f "$tar_gz"
    tar --sort=name --mtime='UTC 1970-01-01' --owner=0 --group=0 --numeric-owner \
        -C "$stage_parent" -czf "$tar_gz" "$(basename "$linux_dir")"
    artifacts+=("$tar_gz")
fi

# 5. Debian package built from the staged tree (includes /usr/bin/hlam-cli).
if has_format deb; then
    deb_path="$out_dir/hlam_${deb_version}_${deb_arch}.deb"
    deb_stage="$stage_parent/deb"
    mkdir -p "$deb_stage/DEBIAN"
    cp -a "$stage_dir/." "$deb_stage/"
    installed_kib="$(du -sk "$deb_stage/usr" | cut -f1)"
    cat > "$deb_stage/DEBIAN/control" <<EOF
Package: hlam
Version: ${deb_version}
Section: utils
Priority: optional
Architecture: ${deb_arch}
Installed-Size: ${installed_kib}
Maintainer: eme22
Description: Half-Life Asset Manager
EOF
    chmod 755 "$deb_stage" "$deb_stage/DEBIAN"
    chmod 644 "$deb_stage/DEBIAN/control"
    tmp_deb="$stage_parent/hlam.deb"
    if command -v dpkg-deb >/dev/null 2>&1; then
        dpkg-deb --root-owner-group --build "$deb_stage" "$tmp_deb" >/dev/null
    else
        echo "dpkg-deb is required to build the .deb package" >&2
        exit 1
    fi
    rm -f "$deb_path"
    cp "$tmp_deb" "$deb_path"
    artifacts+=("$deb_path")
fi

# 6. Optional AppImage staged from the same tree and packed with appimagetool.
if has_format appimage; then
    appimage_tool="${APPIMAGETOOL:-}"
    if [ -z "$appimage_tool" ]; then
        appimage_tool="$(command -v appimagetool || true)"
    fi
    if [ -z "$appimage_tool" ] || [ ! -x "$appimage_tool" ]; then
        echo "appimagetool not found. Set APPIMAGETOOL or put appimagetool on PATH." >&2
        exit 1
    fi
    appdir="$stage_parent/hlam-linux-${ARCH}.AppDir"
    cp -a "$stage_dir" "$appdir"
    cp "$stage_dir/usr/share/applications/${app_id}.desktop" "$appdir/${app_id}.desktop"
    cp "$stage_dir/usr/share/icons/hicolor/256x256/apps/${app_id}.png" "$appdir/${app_id}.png"
    cat > "$appdir/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/usr/bin/hlam" "$@"
EOF
    chmod 755 "$appdir/AppRun"
    chmod 644 "$appdir/${app_id}.desktop" "$appdir/${app_id}.png"
    appimage_path="$out_dir/hlam-linux-${ARCH}.AppImage"
    appimage_opts=()
    if [ -n "${APPIMAGE_RUNTIME_FILE:-}" ]; then
        appimage_opts+=(--runtime-file "$APPIMAGE_RUNTIME_FILE")
    fi
    if [ -n "${APPIMAGETOOL_ARGS:-}" ]; then
        # Intentional word splitting for optional extra appimagetool flags (matches Rune's env).
        # shellcheck disable=SC2206
        extra_appimage_args=($APPIMAGETOOL_ARGS)
        appimage_opts+=("${extra_appimage_args[@]}")
    fi
    tmp_appimage="$stage_parent/hlam.AppImage"
    "$appimage_tool" "${appimage_opts[@]}" "$appdir" "$tmp_appimage"
    rm -f "$appimage_path"
    cp "$tmp_appimage" "$appimage_path"
    artifacts+=("$appimage_path")
fi

# 7. Bundle receipt (SHA-256 + byte size for the repacked artifacts that include hlam-cli).
receipt="$out_dir/hlam.bundle.json"
{
    echo "{"
    echo "  \"app_id\": \"${app_id}\","
    echo "  \"artifacts\": ["
    first=1
    emit_artifact() {
        local path="$1" format="$2" target_key="$3"
        local sha bytes abs
        sha="$(sha256sum "$path" | cut -d' ' -f1)"
        bytes="$(stat -c %s "$path")"
        abs="$(cd "$(dirname "$path")" && pwd)/$(basename "$path")"
        if [ "$first" -eq 0 ]; then
            echo "    },"
        fi
        first=0
        echo "    {"
        echo "      \"bytes\": ${bytes},"
        echo "      \"format\": \"${format}\","
        echo "      \"path\": \"${abs}\","
        echo "      \"sha256\": \"${sha}\","
        echo "      \"target_key\": \"${target_key}\""
    }
    emitted=0
    for path in "${artifacts[@]}"; do
        base="$(basename "$path")"
        case "$base" in
            *.tar.gz) emit_artifact "$path" "tar-gz" "linux-${ARCH}-tar-gz"; emitted=1 ;;
            *.deb) emit_artifact "$path" "deb" "linux-${ARCH}-deb"; emitted=1 ;;
            *.AppImage) emit_artifact "$path" "appimage" "linux-${ARCH}-appimage"; emitted=1 ;;
        esac
    done
    if [ "$emitted" -eq 1 ]; then
        echo "    }"
    fi
    echo "  ],"
    echo "  \"build_version\": \"${build_version}\","
    echo "  \"executable\": \"hlam\","
    echo "  \"name\": \"Half-Life Asset Manager\","
    echo "  \"notarized\": false,"
    echo "  \"schema\": 1,"
    echo "  \"signed\": false,"
    echo "  \"target\": \"linux-${ARCH}\","
    echo "  \"version\": \"${version}\""
    echo "}"
} > "$receipt"

if ! has_format linux-dir; then
    rm -rf "$linux_dir"
fi

(cd "$out_dir" && sha256sum "${artifacts[@]##*/}" > SHA256SUMS.txt)
echo "Linux artifacts written to $out_dir"

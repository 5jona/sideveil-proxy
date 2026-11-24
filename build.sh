#!/usr/bin/env bash
#
# SideVeil Proxy KernelSU Module Builder
# Compiles Rust daemon, prepares Mihomo binary, builds WebUI, and packages out/sideveil-proxy.zip.
#

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DAEMON_DIR="${SCRIPT_DIR}/daemon"
WEBUI_DIR="${SCRIPT_DIR}/webui"
BIN_DIR="${SCRIPT_DIR}/bin"
OUTPUT_DIR="${SCRIPT_DIR}/out"
PACKAGE_NAME="sideveil-proxy.zip"

run_in_env() {
    if command -v mise >/dev/null 2>&1; then
        mise exec -- "$@"
    else
        "$@"
    fi
}

echo "[*] Checking Rust daemon workspace..."
if command -v mise >/dev/null 2>&1; then
    (
        cd "${SCRIPT_DIR}"
        mise run daemon:check
    )
else
    (
        cd "${DAEMON_DIR}"
        cargo fmt --check
        cargo clippy --workspace --all-targets -- -D warnings
        cargo test --workspace
    )
fi

echo "[*] Cross-compiling sideveil-proxy-daemon (aarch64-linux-android)..."
(
    cd "${DAEMON_DIR}"
    run_in_env cargo build --release --target aarch64-linux-android -p sideveil-proxy-daemon
)

mkdir -p "${BIN_DIR}"
cp "${DAEMON_DIR}/target/aarch64-linux-android/release/sideveil-proxy-daemon" "${BIN_DIR}/sideveil-proxy-daemon"
chmod 0755 "${BIN_DIR}/sideveil-proxy-daemon"

echo "[*] Ensuring Mihomo binary is ready..."
"${SCRIPT_DIR}/scripts/fetch-mihomo.sh"

echo "[*] Checking and building WebUI bundle..."
(
    cd "${WEBUI_DIR}"
    run_in_env pnpm check
)

# Validate essential artifacts before packaging
for required in \
    "${SCRIPT_DIR}/module.prop" \
    "${SCRIPT_DIR}/customize.sh" \
    "${SCRIPT_DIR}/service.sh" \
    "${SCRIPT_DIR}/uninstall.sh" \
    "${BIN_DIR}/sideveil-proxy-daemon" \
    "${BIN_DIR}/mihomo" \
    "${SCRIPT_DIR}/plugin/manifest.json" \
    "${SCRIPT_DIR}/plugin/web/index.html"; do
    if [ ! -f "${required}" ]; then
        echo "[!] Error: Required artifact missing at ${required}" >&2
        exit 1
    fi
done

mkdir -p "${OUTPUT_DIR}"
rm -f "${OUTPUT_DIR}/${PACKAGE_NAME}"

echo "[*] Packaging KernelSU archive -> ${OUTPUT_DIR}/${PACKAGE_NAME}..."

python3 - "${SCRIPT_DIR}" "${OUTPUT_DIR}/${PACKAGE_NAME}" <<'EOF'
import os
import stat
import sys
import zipfile

script_dir = sys.argv[1]
output_zip = sys.argv[2]

explicit_files = [
    ("module.prop", 0o644),
    ("customize.sh", 0o755),
    ("service.sh", 0o755),
    ("uninstall.sh", 0o755),
    ("bin/sideveil-proxy-daemon", 0o755),
    ("bin/mihomo", 0o755),
    ("plugin/manifest.json", 0o644),
]

def write_file(zf, src_path, arcname, mode):
    with open(src_path, "rb") as f:
        data = f.read()
    info = zipfile.ZipInfo(arcname)
    info.compress_type = zipfile.ZIP_DEFLATED
    info.external_attr = (stat.S_IFREG | mode) << 16
    zf.writestr(info, data)

with zipfile.ZipFile(output_zip, "w", zipfile.ZIP_DEFLATED) as zf:
    for rel_path, mode in explicit_files:
        full_path = os.path.join(script_dir, rel_path)
        if not os.path.isfile(full_path):
            raise FileNotFoundError(f"Missing file: {full_path}")
        write_file(zf, full_path, rel_path, mode)

    plugin_web = os.path.join(script_dir, "plugin", "web")
    if not os.path.isdir(plugin_web):
        raise FileNotFoundError(f"Missing WebUI directory: {plugin_web}")
    for root, dirs, files in os.walk(plugin_web):
        dirs[:] = sorted(d for d in dirs if not d.startswith("."))
        for fname in sorted(files):
            if fname.startswith(".") or fname.endswith((".tmp", ".swp", "~")):
                continue
            full_path = os.path.join(root, fname)
            arcname = os.path.relpath(full_path, script_dir).replace(os.sep, "/")
            write_file(zf, full_path, arcname, 0o644)

    geodata_dir = os.path.join(script_dir, "geodata")
    if os.path.isdir(geodata_dir):
        for fname in sorted(os.listdir(geodata_dir)):
            if fname.startswith(".") or fname.endswith((".tmp", ".swp", "~")):
                continue
            full_path = os.path.join(geodata_dir, fname)
            if os.path.isfile(full_path) and os.path.getsize(full_path) > 0:
                write_file(zf, full_path, f"geodata/{fname}", 0o644)

print("[+] Successfully packaged module archive:", output_zip)
EOF

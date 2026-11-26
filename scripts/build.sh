#!/usr/bin/env bash
#
# SideVeil Proxy KernelSU Module Builder
# Compiles Rust daemon, prepares Mihomo binary, builds WebUI, and packages out/sideveil-proxy.zip.
#

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
MODULE_DIR="${ROOT_DIR}/module"
STAGE_DIR="${ROOT_DIR}/out/stage"
DAEMON_DIR="${ROOT_DIR}/daemon"
WEBUI_DIR="${ROOT_DIR}/webui"
BIN_DIR="${STAGE_DIR}/bin"
GEODATA_DIR="${STAGE_DIR}/geodata"
PLUGIN_WEB_DIR="${STAGE_DIR}/plugin/web"
WEBROOT_DIR="${STAGE_DIR}/webroot"
OUTPUT_DIR="${ROOT_DIR}/out"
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
        cd "${ROOT_DIR}"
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
"${SCRIPT_DIR}/fetch-mihomo.sh"

echo "[*] Checking and building WebUI bundle..."
(
    cd "${WEBUI_DIR}"
    run_in_env pnpm check
)

# Validate essential artifacts before packaging
for required in \
    "${MODULE_DIR}/module.prop" \
    "${MODULE_DIR}/customize.sh" \
    "${MODULE_DIR}/service.sh" \
    "${MODULE_DIR}/uninstall.sh" \
    "${MODULE_DIR}/plugin/manifest.json" \
    "${BIN_DIR}/sideveil-proxy-daemon" \
    "${BIN_DIR}/mihomo" \
    "${PLUGIN_WEB_DIR}/index.html" \
    "${WEBROOT_DIR}/index.html"; do
    if [ ! -f "${required}" ]; then
        echo "[!] Error: Required artifact missing at ${required}" >&2
        exit 1
    fi
done

mkdir -p "${OUTPUT_DIR}"
rm -f "${OUTPUT_DIR}/${PACKAGE_NAME}"

echo "[*] Packaging KernelSU archive -> ${OUTPUT_DIR}/${PACKAGE_NAME}..."

python3 - "${MODULE_DIR}" "${STAGE_DIR}" "${OUTPUT_DIR}/${PACKAGE_NAME}" <<'EOF'
import os
import stat
import sys
import zipfile

module_dir = sys.argv[1]
stage_dir = sys.argv[2]
output_zip = sys.argv[3]

explicit_files = [
    (os.path.join(module_dir, "module.prop"), "module.prop", 0o644),
    (os.path.join(module_dir, "customize.sh"), "customize.sh", 0o755),
    (os.path.join(module_dir, "service.sh"), "service.sh", 0o755),
    (os.path.join(module_dir, "uninstall.sh"), "uninstall.sh", 0o755),
    (os.path.join(module_dir, "plugin/manifest.json"), "plugin/manifest.json", 0o644),
    (os.path.join(stage_dir, "bin/sideveil-proxy-daemon"), "bin/sideveil-proxy-daemon", 0o755),
    (os.path.join(stage_dir, "bin/mihomo"), "bin/mihomo", 0o755),
]

def write_file(zf, src_path, arcname, mode):
    with open(src_path, "rb") as f:
        data = f.read()
    info = zipfile.ZipInfo(arcname)
    info.compress_type = zipfile.ZIP_DEFLATED
    info.external_attr = (stat.S_IFREG | mode) << 16
    zf.writestr(info, data)

def write_stage_tree(zf, tree_dir, label):
    if not os.path.isdir(tree_dir):
        raise FileNotFoundError(f"Missing {label} directory: {tree_dir}")
    for root, dirs, files in os.walk(tree_dir):
        dirs[:] = sorted(d for d in dirs if not d.startswith("."))
        for fname in sorted(files):
            if fname.startswith(".") or fname.endswith((".tmp", ".swp", "~")):
                continue
            full_path = os.path.join(root, fname)
            rel = os.path.relpath(full_path, stage_dir).replace(os.sep, "/")
            write_file(zf, full_path, rel, 0o644)

with zipfile.ZipFile(output_zip, "w", zipfile.ZIP_DEFLATED) as zf:
    for src_path, arcname, mode in explicit_files:
        if not os.path.isfile(src_path):
            raise FileNotFoundError(f"Missing file: {src_path}")
        write_file(zf, src_path, arcname, mode)

    write_stage_tree(zf, os.path.join(stage_dir, "plugin", "web"), "WebUI")
    write_stage_tree(zf, os.path.join(stage_dir, "webroot"), "KernelSU webroot")

    geodata_dir = os.path.join(stage_dir, "geodata")
    if os.path.isdir(geodata_dir):
        for fname in sorted(os.listdir(geodata_dir)):
            if fname.startswith(".") or fname.endswith((".tmp", ".swp", "~")):
                continue
            full_path = os.path.join(geodata_dir, fname)
            if os.path.isfile(full_path) and os.path.getsize(full_path) > 0:
                write_file(zf, full_path, f"geodata/{fname}", 0o644)

print("[+] Successfully packaged module archive:", output_zip)
EOF

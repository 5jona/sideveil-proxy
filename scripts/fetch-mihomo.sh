#!/usr/bin/env bash
#
# Fetch and extract prebuilt Mihomo (ClashMeta) aarch64 binary.
#

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
CACHE_DIR="${ROOT_DIR}/cache"
BIN_DIR="${ROOT_DIR}/bin"
DEST_BIN="${BIN_DIR}/mihomo"

SKIP_DOWNLOAD="${SKIP_MIHOMO_DOWNLOAD:-0}"
DEFAULT_VERSION="v1.19.34"
VERSION="${MIHOMO_VERSION:-${DEFAULT_VERSION}}"

mkdir -p "${CACHE_DIR}" "${BIN_DIR}"

if [ "${VERSION}" = "latest" ] && [ "${SKIP_DOWNLOAD}" != "1" ] && [ "${SKIP_DOWNLOAD}" != "true" ]; then
    echo "[*] Querying GitHub API for latest Mihomo release tag..."
    LATEST_TAG=$(curl -sSL -H "Accept: application/vnd.github.v3+json" \
        https://api.github.com/repos/MetaCubeX/mihomo/releases/latest 2>/dev/null \
        | grep -m1 '"tag_name":' | sed -E 's/.*"tag_name": *"([^"]+)".*/\1/' || true)
    if [ -n "${LATEST_TAG}" ]; then
        VERSION="${LATEST_TAG}"
        echo "[*] Latest release resolved to: ${VERSION}"
    else
        echo "[!] Failed to query latest version, falling back to ${DEFAULT_VERSION}"
        VERSION="${DEFAULT_VERSION}"
    fi
fi

CACHE_GZ="${CACHE_DIR}/mihomo-${VERSION}-android-arm64-v8.gz"
CACHE_BIN="${CACHE_DIR}/mihomo-${VERSION}-android-arm64-v8"
LEGACY_CACHE_BIN="${CACHE_DIR}/mihomo-android-arm64-v8"

if [ "${SKIP_DOWNLOAD}" = "1" ] || [ "${SKIP_DOWNLOAD}" = "true" ]; then
    if [ -x "${DEST_BIN}" ]; then
        echo "[*] SKIP_MIHOMO_DOWNLOAD set and ${DEST_BIN} exists. Skipping fetch."
        exit 0
    elif [ -x "${CACHE_BIN}" ]; then
        echo "[*] Reusing versioned cached binary ${CACHE_BIN}"
        cp "${CACHE_BIN}" "${DEST_BIN}"
        chmod +x "${DEST_BIN}"
        exit 0
    elif [ -x "${LEGACY_CACHE_BIN}" ]; then
        echo "[*] Reusing legacy cached binary ${LEGACY_CACHE_BIN}"
        cp "${LEGACY_CACHE_BIN}" "${DEST_BIN}"
        chmod +x "${DEST_BIN}"
        exit 0
    else
        echo "[!] Error: SKIP_MIHOMO_DOWNLOAD=1 but neither ${DEST_BIN} nor cache exists." >&2
        exit 1
    fi
fi

# Decompress versioned archive if extracted binary is missing
if [ -f "${CACHE_GZ}" ] && [ ! -x "${CACHE_BIN}" ]; then
    echo "[*] Decompressing cached archive ${CACHE_GZ}..."
    TMP_BIN="${CACHE_BIN}.tmp.$$"
    gzip -dc "${CACHE_GZ}" > "${TMP_BIN}"
    chmod +x "${TMP_BIN}"
    mv -f "${TMP_BIN}" "${CACHE_BIN}"
fi

if [ -x "${CACHE_BIN}" ] && [ -f "${CACHE_GZ}" ]; then
    echo "[*] Reusing cached Mihomo binary (${VERSION})."
    cp "${CACHE_BIN}" "${DEST_BIN}"
    chmod +x "${DEST_BIN}"
    exit 0
fi

DOWNLOAD_URL="https://github.com/MetaCubeX/mihomo/releases/download/${VERSION}/mihomo-android-arm64-v8-${VERSION}.gz"
echo "[*] Downloading Mihomo binary from: ${DOWNLOAD_URL}..."

TMP_GZ="${CACHE_DIR}/mihomo-${VERSION}-download.tmp.$$.gz"
TMP_BIN="${CACHE_BIN}.tmp.$$"
rm -f "${TMP_GZ}" "${TMP_BIN}"

if command -v curl >/dev/null 2>&1; then
    curl -fL --progress-bar -o "${TMP_GZ}" "${DOWNLOAD_URL}"
elif command -v wget >/dev/null 2>&1; then
    wget -q --show-progress -O "${TMP_GZ}" "${DOWNLOAD_URL}"
else
    echo "[!] Error: curl or wget is required to download Mihomo binary." >&2
    exit 1
fi

mv -f "${TMP_GZ}" "${CACHE_GZ}"
echo "[*] Decompressing ${CACHE_GZ} -> ${CACHE_BIN}..."
gzip -dc "${CACHE_GZ}" > "${TMP_BIN}"
chmod +x "${TMP_BIN}"
mv -f "${TMP_BIN}" "${CACHE_BIN}"

cp "${CACHE_BIN}" "${DEST_BIN}"
chmod +x "${DEST_BIN}"

echo "[+] Successfully prepared Mihomo binary (${VERSION}) at ${DEST_BIN}"

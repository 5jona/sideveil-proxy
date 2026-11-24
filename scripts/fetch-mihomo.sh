#!/usr/bin/env bash
#
# Fetch and extract prebuilt Mihomo (ClashMeta) aarch64 binary and MetaCubeX GeoData
# (`country.mmdb`, `geosite.dat`) into `bin/` and `geodata/`.
#

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
CACHE_DIR="${ROOT_DIR}/cache"
BIN_DIR="${ROOT_DIR}/bin"
GEODATA_DIR="${ROOT_DIR}/geodata"
DEST_BIN="${BIN_DIR}/mihomo"

SKIP_DOWNLOAD="${SKIP_MIHOMO_DOWNLOAD:-0}"
SKIP_GEODATA="${SKIP_GEODATA_DOWNLOAD:-${SKIP_DOWNLOAD}}"
DEFAULT_VERSION="v1.19.34"
VERSION="${MIHOMO_VERSION:-${DEFAULT_VERSION}}"

GEODATA_COUNTRY_URL="${GEODATA_COUNTRY_URL:-https://github.com/MetaCubeX/meta-rules-dat/releases/latest/download/country.mmdb}"
GEODATA_SITE_URL="${GEODATA_SITE_URL:-https://github.com/MetaCubeX/meta-rules-dat/releases/latest/download/geosite.dat}"

mkdir -p "${CACHE_DIR}" "${BIN_DIR}" "${GEODATA_DIR}"

download_file() {
    local url="$1"
    local out="$2"
    if command -v curl >/dev/null 2>&1; then
        curl -fL --connect-timeout 15 --max-time 120 --progress-bar -o "${out}" "${url}"
    elif command -v wget >/dev/null 2>&1; then
        wget -q --timeout=30 --show-progress -O "${out}" "${url}"
    else
        echo "[!] Error: curl or wget is required to download ${url}." >&2
        return 1
    fi
}

prepare_mihomo_binary() {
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

    local cache_gz="${CACHE_DIR}/mihomo-${VERSION}-android-arm64-v8.gz"
    local cache_bin="${CACHE_DIR}/mihomo-${VERSION}-android-arm64-v8"
    local legacy_cache_bin="${CACHE_DIR}/mihomo-android-arm64-v8"

    if [ "${SKIP_DOWNLOAD}" = "1" ] || [ "${SKIP_DOWNLOAD}" = "true" ]; then
        if [ -x "${DEST_BIN}" ]; then
            echo "[*] SKIP_MIHOMO_DOWNLOAD set and ${DEST_BIN} exists. Skipping binary fetch."
            return 0
        elif [ -x "${cache_bin}" ]; then
            echo "[*] Reusing versioned cached binary ${cache_bin}"
            cp "${cache_bin}" "${DEST_BIN}"
            chmod +x "${DEST_BIN}"
            return 0
        elif [ -x "${legacy_cache_bin}" ]; then
            echo "[*] Reusing legacy cached binary ${legacy_cache_bin}"
            cp "${legacy_cache_bin}" "${DEST_BIN}"
            chmod +x "${DEST_BIN}"
            return 0
        else
            echo "[!] Error: SKIP_MIHOMO_DOWNLOAD=1 but neither ${DEST_BIN} nor cache exists." >&2
            return 1
        fi
    fi

    if [ -f "${cache_gz}" ] && [ ! -x "${cache_bin}" ]; then
        echo "[*] Decompressing cached archive ${cache_gz}..."
        local tmp_bin="${cache_bin}.tmp.$$"
        gzip -dc "${cache_gz}" > "${tmp_bin}"
        chmod +x "${tmp_bin}"
        mv -f "${tmp_bin}" "${cache_bin}"
    fi

    if [ -x "${cache_bin}" ] && [ -f "${cache_gz}" ]; then
        echo "[*] Reusing cached Mihomo binary (${VERSION})."
        cp "${cache_bin}" "${DEST_BIN}"
        chmod +x "${DEST_BIN}"
        return 0
    fi

    local download_url="https://github.com/MetaCubeX/mihomo/releases/download/${VERSION}/mihomo-android-arm64-v8-${VERSION}.gz"
    echo "[*] Downloading Mihomo binary from: ${download_url}..."

    local tmp_gz="${CACHE_DIR}/mihomo-${VERSION}-download.tmp.$$.gz"
    local tmp_bin="${cache_bin}.tmp.$$"
    rm -f "${tmp_gz}" "${tmp_bin}"

    download_file "${download_url}" "${tmp_gz}"
    mv -f "${tmp_gz}" "${cache_gz}"
    echo "[*] Decompressing ${cache_gz} -> ${cache_bin}..."
    gzip -dc "${cache_gz}" > "${tmp_bin}"
    chmod +x "${tmp_bin}"
    mv -f "${tmp_bin}" "${cache_bin}"

    cp "${cache_bin}" "${DEST_BIN}"
    chmod +x "${DEST_BIN}"
    echo "[+] Successfully prepared Mihomo binary (${VERSION}) at ${DEST_BIN}"
}

prepare_geodata_file() {
    local filename="$1"
    local url="$2"
    local cache_file="${CACHE_DIR}/${filename}"
    local dest_file="${GEODATA_DIR}/${filename}"

    if [ -s "${dest_file}" ]; then
        echo "[*] Reusing existing GeoData file ${dest_file}."
        return 0
    fi

    if [ -s "${cache_file}" ]; then
        echo "[*] Reusing cached GeoData file ${cache_file}."
        cp "${cache_file}" "${dest_file}"
        chmod 0644 "${dest_file}"
        return 0
    fi

    if [ "${SKIP_GEODATA}" = "1" ] || [ "${SKIP_GEODATA}" = "true" ]; then
        echo "[!] Warning: SKIP_GEODATA_DOWNLOAD set and ${filename} not cached; skipping." >&2
        return 0
    fi

    echo "[*] Downloading MetaCubeX ${filename} from: ${url}..."
    local tmp_file="${CACHE_DIR}/${filename}.tmp.$$"
    rm -f "${tmp_file}"
    if download_file "${url}" "${tmp_file}" && [ -s "${tmp_file}" ]; then
        mv -f "${tmp_file}" "${cache_file}"
        cp "${cache_file}" "${dest_file}"
        chmod 0644 "${dest_file}"
        echo "[+] Prepared GeoData file at ${dest_file}"
    else
        rm -f "${tmp_file}"
        echo "[!] Warning: Failed to download ${filename}; continuing without updated GeoData." >&2
    fi
}

prepare_mihomo_binary
prepare_geodata_file "country.mmdb" "${GEODATA_COUNTRY_URL}"
prepare_geodata_file "geosite.dat" "${GEODATA_SITE_URL}"

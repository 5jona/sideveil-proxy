#!/usr/bin/env bash
#
# Fetch and verify prebuilt Mihomo (ClashMeta) aarch64 binary and MetaCubeX GeoData
# (`country.mmdb`, `geosite.dat`) into `bin/` and `geodata/`.
#

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
CACHE_DIR="${ROOT_DIR}/out/cache"
BIN_DIR="${ROOT_DIR}/out/stage/bin"
GEODATA_DIR="${ROOT_DIR}/out/stage/geodata"
DEST_BIN="${BIN_DIR}/mihomo"

SKIP_DOWNLOAD="${SKIP_MIHOMO_DOWNLOAD:-0}"
SKIP_GEODATA="${SKIP_GEODATA_DOWNLOAD:-${SKIP_DOWNLOAD}}"
STRICT_GEODATA="${STRICT_GEODATA:-0}"
DEFAULT_VERSION="v1.19.34"
DEFAULT_MIHOMO_GZ_SHA256="48a71fc6a68e2909587176e0ab7185d8f2fac298fa96ccdacf30ea86ab2359b5"
DEFAULT_MIHOMO_BIN_SHA256="1369bebba2b7a6fe971fe6ece0cb5aa18c81e49c89dd8340f43e5e7583d3da36"
VERSION="${MIHOMO_VERSION:-${DEFAULT_VERSION}}"
EXPECTED_GZ_SHA256="${MIHOMO_SHA256:-}"
STRICT_MIHOMO_SHA256="${STRICT_MIHOMO_SHA256:-0}"

GEODATA_VERSION="${GEODATA_VERSION:-latest}"
if [ "${GEODATA_VERSION}" = "latest" ]; then
    GEODATA_BASE_URL="https://github.com/MetaCubeX/meta-rules-dat/releases/latest/download"
else
    GEODATA_BASE_URL="https://github.com/MetaCubeX/meta-rules-dat/releases/download/${GEODATA_VERSION}"
fi
GEODATA_COUNTRY_URL="${GEODATA_COUNTRY_URL:-${GEODATA_BASE_URL}/country.mmdb}"
GEODATA_SITE_URL="${GEODATA_SITE_URL:-${GEODATA_BASE_URL}/geosite.dat}"

mkdir -p "${CACHE_DIR}" "${BIN_DIR}" "${GEODATA_DIR}"

compute_sha256() {
    local file="$1"
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "${file}" | awk '{print $1}'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "${file}" | awk '{print $1}'
    else
        echo "[!] Error: sha256sum or shasum is required for integrity verification." >&2
        return 1
    fi
}

verify_sha256() {
    local file="$1"
    local expected="$2"
    local label="$3"
    local actual
    actual="$(compute_sha256 "${file}")"
    if [ -n "${expected}" ]; then
        if [ "${actual}" != "${expected}" ]; then
            echo "[!] Error: SHA256 mismatch for ${label}: expected ${expected}, got ${actual}" >&2
            return 1
        fi
        echo "[*] Verified SHA256 for ${label}: ${actual}"
    elif [ "${STRICT_MIHOMO_SHA256}" = "1" ] || [ "${STRICT_MIHOMO_SHA256}" = "true" ]; then
        echo "[!] Error: STRICT_MIHOMO_SHA256 is enabled, but no expected SHA256 was configured for ${label} (got ${actual})." >&2
        return 1
    else
        echo "[!] Warning: No pinned SHA256 for ${label}; computed ${actual}" >&2
    fi
}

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

    local expected_gz="${EXPECTED_GZ_SHA256}"
    local expected_bin=""
    if [ -z "${expected_gz}" ] && [ "${VERSION}" = "${DEFAULT_VERSION}" ]; then
        expected_gz="${DEFAULT_MIHOMO_GZ_SHA256}"
        expected_bin="${DEFAULT_MIHOMO_BIN_SHA256}"
    fi

    local cache_gz="${CACHE_DIR}/mihomo-${VERSION}-android-arm64-v8.gz"
    local cache_bin="${CACHE_DIR}/mihomo-${VERSION}-android-arm64-v8"
    local legacy_cache_bin="${CACHE_DIR}/mihomo-android-arm64-v8"

    if [ "${SKIP_DOWNLOAD}" = "1" ] || [ "${SKIP_DOWNLOAD}" = "true" ]; then
        if [ -x "${DEST_BIN}" ]; then
            echo "[*] SKIP_MIHOMO_DOWNLOAD set and ${DEST_BIN} exists. Verifying binary..."
            verify_sha256 "${DEST_BIN}" "${expected_bin}" "${DEST_BIN}"
            return 0
        elif [ -x "${cache_bin}" ]; then
            echo "[*] Reusing versioned cached binary ${cache_bin}"
            verify_sha256 "${cache_bin}" "${expected_bin}" "${cache_bin}"
            cp "${cache_bin}" "${DEST_BIN}"
            chmod +x "${DEST_BIN}"
            return 0
        elif [ -x "${legacy_cache_bin}" ]; then
            echo "[*] Reusing legacy cached binary ${legacy_cache_bin}"
            verify_sha256 "${legacy_cache_bin}" "${expected_bin}" "${legacy_cache_bin}"
            cp "${legacy_cache_bin}" "${DEST_BIN}"
            chmod +x "${DEST_BIN}"
            return 0
        else
            echo "[!] Error: SKIP_MIHOMO_DOWNLOAD=1 but neither ${DEST_BIN} nor cache exists." >&2
            return 1
        fi
    fi

    if [ -f "${cache_gz}" ]; then
        if ! verify_sha256 "${cache_gz}" "${expected_gz}" "${cache_gz}"; then
            echo "[!] Removing corrupted cached archive ${cache_gz}..." >&2
            rm -f "${cache_gz}" "${cache_bin}"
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
    if ! verify_sha256 "${tmp_gz}" "${expected_gz}" "mihomo-${VERSION}-android-arm64-v8.gz"; then
        rm -f "${tmp_gz}"
        return 1
    fi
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
    local cache_name="${filename}"
    if [ "${GEODATA_VERSION}" != "latest" ]; then
        cache_name="${filename%.*}-${GEODATA_VERSION}.${filename##*.}"
    fi
    local cache_file="${CACHE_DIR}/${cache_name}"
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
        if [ "${STRICT_GEODATA}" = "1" ] || [ "${STRICT_GEODATA}" = "true" ]; then
            echo "[!] Error: STRICT_GEODATA enabled and ${filename} is missing with SKIP_GEODATA_DOWNLOAD set." >&2
            return 1
        fi
        echo "[!] Warning: SKIP_GEODATA_DOWNLOAD set and ${filename} not cached; skipping." >&2
        return 0
    fi

    echo "[*] Downloading MetaCubeX ${filename} (${GEODATA_VERSION}) from: ${url}..."
    local tmp_file="${CACHE_DIR}/${cache_name}.tmp.$$"
    rm -f "${tmp_file}"
    if download_file "${url}" "${tmp_file}" && [ -s "${tmp_file}" ]; then
        mv -f "${tmp_file}" "${cache_file}"
        cp "${cache_file}" "${dest_file}"
        chmod 0644 "${dest_file}"
        echo "[+] Prepared GeoData file at ${dest_file}"
    else
        rm -f "${tmp_file}"
        if [ "${STRICT_GEODATA}" = "1" ] || [ "${STRICT_GEODATA}" = "true" ]; then
            echo "[!] Error: Failed to download required GeoData file ${filename} (STRICT_GEODATA=${STRICT_GEODATA})." >&2
            return 1
        fi
        echo "[!] Warning: Failed to download ${filename}; continuing without updated GeoData." >&2
    fi
}

prepare_mihomo_binary
prepare_geodata_file "country.mmdb" "${GEODATA_COUNTRY_URL}"
prepare_geodata_file "geosite.dat" "${GEODATA_SITE_URL}"

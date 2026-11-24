/**
 * Pure per-application split-tunneling helpers aligned with daemon `AppRoutingConfig` semantics.
 */

import type { AppRoutingConfig } from './types.ts';

const PACKAGE_NAME_RE = /^[a-zA-Z][a-zA-Z0-9_]*(\.[a-zA-Z0-9_]+)+$/;

/**
 * Validates whether `raw` is a well-formed Android application package name (e.g. `com.example.app`).
 */
export function isValidPackageName(raw: string): boolean {
  return PACKAGE_NAME_RE.test(raw.trim());
}

/**
 * Trims, deduplicates, and drops whitespace-containing entries from a package name list.
 */
export function sanitizePackageList(packages: readonly string[]): string[] {
  const seen = new Set<string>();
  const cleaned: string[] = [];
  for (const raw of packages) {
    const trimmed = String(raw).trim();
    if (!trimmed || /\s/.test(trimmed) || seen.has(trimmed)) continue;
    seen.add(trimmed);
    cleaned.push(trimmed);
  }
  return cleaned;
}

/**
 * Computes whether `packageName` is currently routed through the proxy under `appRouting`.
 */
export function isPackageRouted(appRouting: AppRoutingConfig, packageName: string): boolean {
  const pkg = packageName.trim();
  if (!pkg) return true;
  if (appRouting.mode === 'off') return true;
  if (appRouting.mode === 'bypass') {
    return !appRouting.packages.includes(pkg);
  }
  return appRouting.packages.includes(pkg);
}

/**
 * Applies daemon-equivalent `toggle_package` semantics immutably for preview mocks and tests.
 */
export function applyToggleAppPackage(
  appRouting: AppRoutingConfig,
  packageName: string,
  routed?: boolean,
): AppRoutingConfig {
  const pkg = packageName.trim();
  if (!pkg || /\s/.test(pkg)) {
    return { mode: appRouting.mode, packages: [...appRouting.packages] };
  }

  let mode = appRouting.mode;
  let packages = [...appRouting.packages];

  if (mode === 'off') {
    if (routed === true) {
      packages = packages.filter((item) => item !== pkg);
    } else {
      mode = 'bypass';
      if (!packages.includes(pkg)) packages.push(pkg);
    }
  } else if (mode === 'bypass') {
    const shouldBypass = routed !== undefined ? !routed : !packages.includes(pkg);
    if (shouldBypass) {
      if (!packages.includes(pkg)) packages.push(pkg);
    } else {
      packages = packages.filter((item) => item !== pkg);
    }
  } else {
    const shouldRoute = routed !== undefined ? routed : !packages.includes(pkg);
    if (shouldRoute) {
      if (!packages.includes(pkg)) packages.push(pkg);
    } else {
      packages = packages.filter((item) => item !== pkg);
    }
  }

  return { mode, packages: sanitizePackageList(packages) };
}

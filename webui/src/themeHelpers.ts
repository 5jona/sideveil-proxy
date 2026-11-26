/**
 * Pure host color-mode resolution helpers shared by `useSyncedTheme` and unit tests
 * without pulling React or JSX UI components into Node test runners.
 */

import type { ColorMode, ResolvedColorScheme } from '@gojona/ui';

/**
 * Resolves the effective `ThemeProvider` color mode from daemon config and the host's
 * authoritative `theme.paletteUpdated` dark/light flag.
 */
export function resolveHostColorMode(
  daemonColorMode: ColorMode,
  paletteScheme: ResolvedColorScheme | null,
  isNativeHost: boolean,
): ColorMode {
  if (daemonColorMode === 'light' || daemonColorMode === 'dark') {
    return daemonColorMode;
  }
  if (isNativeHost && paletteScheme) {
    return paletteScheme;
  }
  return 'system';
}

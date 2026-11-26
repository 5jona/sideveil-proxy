/**
 * Host theme synchronization hook binding SideVeil panel theme and color mode to `@gojona/ui`.
 *
 * Inside SideVeil's Service-hosted Android overlay WebView, `window.matchMedia('(prefers-color-scheme: dark)')`
 * can report `false` even when Android Dark Mode is active because `HostService` has no DayNight
 * Activity theme. When `panel.colorMode === 'system'`, this hook resolves the authoritative
 * light/dark scheme from `theme.paletteUpdated` (`palette.isDark`) so `light-dark(...)` CSS
 * tokens always match the native glass backdrop.
 */

import {
  useSyncedPluginTheme as useSdkSyncedPluginTheme,
  useSideVeilPlugin,
} from '@gojona/sideveil-sdk';
import {
  type ColorMode,
  isValidThemeId,
  type ResolvedColorScheme,
  type ThemeId,
  useTheme,
} from '@gojona/ui';
import { useEffect, useMemo, useRef } from 'react';
import { resolveHostColorMode } from './themeHelpers.ts';

export { resolveHostColorMode };

/** Synchronized theme state returned by {@link useSyncedTheme}. */
export interface SyncedThemeState {
  hydrated: boolean;
  isNativeHost: boolean;
  themeId: ThemeId;
  colorMode: ColorMode;
  resolvedScheme: ResolvedColorScheme;
  isDark: boolean;
}

/**
 * Synchronizes the plugin drawer's active theme and light/dark scheme with the SideVeil host container.
 */
export function useSyncedTheme(): SyncedThemeState {
  const theme = useTheme();
  const { bridge } = useSideVeilPlugin();
  const isNativeHost = bridge.env === 'host';

  const daemonColorModeRef = useRef<ColorMode>('system');
  const hostPaletteSchemeRef = useRef<ResolvedColorScheme | null>(null);

  const themeAdapter = useMemo(
    () => ({
      ...theme,
      setColorMode: (nextMode: ColorMode) => {
        daemonColorModeRef.current = nextMode;
        const effective = resolveHostColorMode(
          nextMode,
          hostPaletteSchemeRef.current,
          isNativeHost,
        );
        theme.setColorMode(effective);
      },
    }),
    [isNativeHost, theme],
  );

  const synced = useSdkSyncedPluginTheme<ThemeId, Record<string, unknown> | null>({
    theme: themeAdapter,
    isValidThemeId,
  });

  useEffect(() => {
    if (!isNativeHost) return;
    return bridge.onThemePalette((palette) => {
      if (typeof palette?.isDark !== 'boolean') return;
      const resolved: ResolvedColorScheme = palette.isDark ? 'dark' : 'light';
      hostPaletteSchemeRef.current = resolved;
      if (daemonColorModeRef.current === 'system') {
        theme.setColorMode(resolved);
      }
      if (typeof palette.themeId === 'string' && isValidThemeId(palette.themeId)) {
        theme.setThemeId(palette.themeId);
      }
    });
  }, [bridge, isNativeHost, theme.setColorMode, theme.setThemeId]);

  return {
    hydrated: synced.hydrated,
    isNativeHost,
    themeId: theme.themeId,
    colorMode: theme.colorMode,
    resolvedScheme: theme.resolvedScheme,
    isDark: theme.resolvedScheme === 'dark',
  };
}

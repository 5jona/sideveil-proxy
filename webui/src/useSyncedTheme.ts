/**
 * Host theme synchronization hook binding SideVeil panel theme and color mode to `@pochita/ui`.
 */

import { useSyncedPluginTheme as useSdkSyncedPluginTheme } from '@pochita/sideveil-sdk';
import {
  type ColorMode,
  isValidThemeId,
  type ResolvedColorScheme,
  type ThemeId,
  useTheme,
} from '@pochita/ui';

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
  const synced = useSdkSyncedPluginTheme<ThemeId, Record<string, unknown> | null>({
    theme,
    isValidThemeId,
  });

  return {
    hydrated: synced.hydrated,
    isNativeHost: synced.isNativeHost,
    themeId: theme.themeId,
    colorMode: theme.colorMode,
    resolvedScheme: theme.resolvedScheme,
    isDark: synced.isDark,
  };
}

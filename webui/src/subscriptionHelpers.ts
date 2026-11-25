/**
 * Pure helpers for subscription clipboard auto-detection and dynamic auto-update interval options.
 */

import type { SegmentedControlOption } from '@gojona/ui';

const PRESET_HOURS = [0, 12, 24, 72] as const;

const URI_SCHEME_PREFIX_RE =
  /^(?:ss|ssr|vmess|vless|trojan|hy2|hysteria2|tuic|wg|wireguard):\/\//im;
const YAML_MARKER_RE = /(?:^|\n)\s*(?:proxies|proxy-groups|proxy-providers)\s*:/;

/**
 * Classifies pasted clipboard content into remote URL vs raw YAML / Base64 URI list,
 * and derives a clean fallback profile name from URL hostname when unnamed.
 */
export function detectClipboardImportKind(rawText: string): {
  mode: 'url' | 'yaml';
  suggestedName?: string;
} {
  const trimmed = rawText.trim();
  if (!trimmed) {
    return { mode: 'url' };
  }

  if (/^https?:\/\/\S+$/i.test(trimmed) && !trimmed.includes('\n')) {
    try {
      const parsed = new URL(trimmed);
      const host = parsed.hostname.replace(/^www\./i, '').trim();
      return {
        mode: 'url',
        ...(host ? { suggestedName: host } : {}),
      };
    } catch {
      return { mode: 'url' };
    }
  }

  if (
    YAML_MARKER_RE.test(trimmed) ||
    URI_SCHEME_PREFIX_RE.test(trimmed) ||
    trimmed.includes('\n') ||
    /^[A-Za-z0-9+/=_-]{32,}$/.test(trimmed)
  ) {
    return { mode: 'yaml' };
  }

  return { mode: 'url' };
}

/**
 * Builds `SegmentedControl` options for subscription auto-update hours, dynamically preserving
 * non-preset hour values (such as `6h`) so the active segment never renders unselected.
 */
export function buildAutoUpdateOptions(
  autoUpdateHours: number,
): readonly SegmentedControlOption<string>[] {
  const normalized =
    Number.isFinite(autoUpdateHours) && autoUpdateHours > 0 ? Math.round(autoUpdateHours) : 0;
  const values = new Set<number>(PRESET_HOURS);
  values.add(normalized);

  return [...values]
    .sort((a, b) => a - b)
    .map((hours) => ({
      value: String(hours),
      label: hours === 0 ? '关闭' : `${hours}h`,
    }));
}

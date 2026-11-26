/**
 * Multi-site reachability matrix card (`proxy.testConnectivity`) laid out as a clean 2-column
 * mobile grid where each cell uses 2 stacked rows so site names never truncate on ~360dp screens.
 */

import { Badge, Button, Card, cn } from '@gojona/ui';
import { Globe, RefreshCw } from 'lucide-react';
import {
  formatSiteProbeName,
  localizeSiteCategory,
  localizeSiteDetail,
  siteLatencyTone,
  siteStatusSpec,
} from '../connectivityHelpers.ts';
import type { ConnectivityTestResponse, SiteProbeItem } from '../types.ts';

function SiteProbeCell({ item }: { item: SiteProbeItem }) {
  const spec = siteStatusSpec(item.status);
  const detail = localizeSiteDetail(item);
  const dotClass =
    spec.tone === 'success'
      ? 'bg-[var(--success)]'
      : spec.tone === 'warning'
        ? 'bg-[var(--warning)]'
        : 'bg-[var(--danger)]';

  const isOk = item.status === 'ok';
  const badgeText = isOk
    ? item.latencyMs != null
      ? `${item.latencyMs} ms`
      : spec.label
    : (detail ?? spec.label);
  const badgeTone = isOk ? siteLatencyTone(item.latencyMs) : spec.tone;
  const secondaryHint = isOk
    ? localizeSiteCategory(item.category)
    : item.latencyMs != null
      ? `${item.latencyMs} ms`
      : item.httpStatus != null
        ? `HTTP ${item.httpStatus}`
        : localizeSiteCategory(item.category);

  return (
    <li className="flex flex-col gap-1.5 rounded-[var(--radius-control)] border border-[var(--border-hairline)] bg-[var(--surface-elevated)] px-2.5 py-2">
      <div className="flex items-center gap-1.5">
        <span aria-hidden="true" className={cn('size-2 shrink-0 rounded-full', dotClass)} />
        <span className="text-xs font-medium leading-tight text-[var(--text-primary)]">
          {formatSiteProbeName(item)}
        </span>
      </div>
      <div className="flex flex-wrap items-center justify-between gap-1">
        <Badge variant={badgeTone} className="shrink-0 whitespace-nowrap tabular-nums">
          {badgeText}
        </Badge>
        <span className="truncate text-[10px] text-[var(--text-secondary)] tabular-nums">
          {secondaryHint}
        </span>
      </div>
    </li>
  );
}

/** Props for {@link ConnectivityMatrixCard}. */
export interface ConnectivityMatrixCardProps {
  connectivity: ConnectivityTestResponse | null;
  testing: boolean;
  onTest: () => Promise<unknown>;
}

/**
 * Renders the 2-column mobile grid of common website reachability checks.
 */
export function ConnectivityMatrixCard({
  connectivity,
  testing,
  onTest,
}: ConnectivityMatrixCardProps) {
  const sites = connectivity?.sites ?? [];
  const okCount = sites.filter((s) => s.status === 'ok').length;
  const restrictedCount = sites.filter((s) => s.status === 'restricted').length;

  return (
    <Card className="flex flex-col gap-2.5 p-3.5">
      <div className="flex items-center justify-between gap-2">
        <div className="flex min-w-0 flex-1 items-center gap-2">
          <Globe className="size-4 shrink-0 text-[var(--accent)]" aria-hidden="true" />
          <div className="min-w-0">
            <span className="block truncate text-xs font-semibold text-[var(--text-primary)]">
              常用网站连通性
            </span>
            <p className="truncate text-[11px] text-[var(--text-secondary)]">
              {sites.length > 0
                ? `${okCount} 正常${restrictedCount > 0 ? ` · ${restrictedCount} 受限` : ''} · 共 ${sites.length} 项`
                : '检测国内直连、Google、AI 与流媒体可达性'}
            </p>
          </div>
        </div>
        <Button
          size="sm"
          variant="secondary"
          className="shrink-0 whitespace-nowrap"
          disabled={testing}
          aria-label="重新测试常用网站连通性"
          onClick={() => void onTest()}
        >
          <RefreshCw className={cn('size-3', testing && 'animate-spin')} />
          <span>{testing ? '测试中...' : sites.length > 0 ? '重测' : '测试'}</span>
        </Button>
      </div>

      {sites.length > 0 ? (
        <ul className="grid grid-cols-2 gap-2" aria-label="常用网站连通性测试结果">
          {sites.map((site) => (
            <SiteProbeCell key={site.id} item={site} />
          ))}
        </ul>
      ) : (
        <p className="rounded-[var(--radius-control)] border border-[var(--border-hairline)] bg-[var(--surface-elevated)] px-3 py-2 text-[11px] leading-relaxed text-[var(--text-secondary)]">
          点击「测试」或上方「开始全面测试」，即可查看国内、Google、GitHub、AI
          与流媒体网站的实时连通状态。
        </p>
      )}
    </Card>
  );
}

/**
 * Proxy vs Direct egress IP & geolocation comparison card (`proxy.checkEgressIp`)
 * with privacy-safe IP masking by default and tap-to-reveal toggle.
 */

import { Badge, Button, Card, cn } from '@gojona/ui';
import { Eye, EyeOff, MapPin, RefreshCw } from 'lucide-react';
import { useState } from 'react';
import { formatEgressLocation, maskIpAddress } from '../connectivityHelpers.ts';
import type { EgressIpInfo, EgressIpResponse } from '../types.ts';

function EgressPathBox({
  label,
  accent,
  info,
  revealIp,
}: {
  label: string;
  accent: boolean;
  info: EgressIpInfo;
  revealIp: boolean;
}) {
  const displayIp = info.ok
    ? revealIp
      ? (info.ip ?? '未知')
      : maskIpAddress(info.ip)
    : '检测失败';

  return (
    <div
      className={cn(
        'flex flex-col gap-1.5 rounded-[var(--radius-control)] border p-2.5',
        accent
          ? 'border-[color-mix(in_oklab,var(--accent)_35%,transparent)] bg-[var(--accent-soft)]'
          : 'border-[var(--border-hairline)] bg-[var(--surface-elevated)]',
      )}
    >
      <div className="flex items-center justify-between gap-1.5">
        <span className="text-[11px] font-semibold text-[var(--text-primary)]">{label}</span>
        {info.ok && info.latencyMs != null ? (
          <Badge variant={accent ? 'accent' : 'neutral'} className="tabular-nums">
            {info.latencyMs} ms
          </Badge>
        ) : (
          <Badge variant={info.ok ? 'success' : 'danger'}>{info.ok ? '正常' : '失败'}</Badge>
        )}
      </div>

      {info.ok ? (
        <>
          <span className="truncate text-xs font-semibold text-[var(--text-primary)]">
            {formatEgressLocation(info)}
          </span>
          <span
            className="truncate font-mono text-[11px] text-[var(--text-primary)]"
            title={revealIp ? info.ip : '已隐藏 IP 末段'}
          >
            {displayIp}
          </span>
          <span className="truncate text-[10px] text-[var(--text-secondary)]">
            {[info.isp, info.asn].filter(Boolean).join(' · ') || '运营商信息未知'}
          </span>
        </>
      ) : (
        <p className="break-words text-[11px] leading-snug text-[var(--danger)]">
          {/not running|未运行|未启动/i.test(info.error ?? '')
            ? '代理未启动，无法获取代理出口 IP'
            : '未能获取出口信息，请检查网络或代理节点'}
        </p>
      )}
    </div>
  );
}

/** Props for {@link EgressIpCard}. */
export interface EgressIpCardProps {
  egressIp: EgressIpResponse | null;
  checking: boolean;
  onCheck: () => Promise<unknown>;
}

/**
 * Renders side-by-side / stacked Proxy vs Direct egress IP and geolocation comparison.
 */
export function EgressIpCard({ egressIp, checking, onCheck }: EgressIpCardProps) {
  const [revealIp, setRevealIp] = useState(false);

  return (
    <Card className="flex flex-col gap-2.5 p-3.5">
      <div className="flex items-center justify-between gap-2">
        <div className="flex min-w-0 flex-1 items-center gap-2">
          <MapPin className="size-4 shrink-0 text-[var(--accent)]" aria-hidden="true" />
          <div className="min-w-0">
            <span className="block truncate text-xs font-semibold text-[var(--text-primary)]">
              出口 IP 与归属地对比
            </span>
            <p className="truncate text-[11px] text-[var(--text-secondary)]">
              对比代理出口与直连出口地区及运营商
            </p>
          </div>
        </div>

        <div className="flex shrink-0 items-center gap-1">
          {egressIp ? (
            <Button
              size="icon-sm"
              variant="secondary"
              aria-pressed={revealIp}
              aria-label={revealIp ? '隐藏完整出口 IP' : '显示完整出口 IP'}
              title={revealIp ? '隐藏完整 IP' : '显示完整 IP'}
              onClick={() => setRevealIp((prev) => !prev)}
            >
              {revealIp ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />}
            </Button>
          ) : null}
          <Button
            size="sm"
            variant="secondary"
            disabled={checking}
            aria-label="重新检测出口 IP 与归属地"
            onClick={() => void onCheck()}
          >
            <RefreshCw className={cn('size-3', checking && 'animate-spin')} />
            <span>{checking ? '检测中...' : egressIp ? '重测' : '检测'}</span>
          </Button>
        </div>
      </div>

      {egressIp ? (
        <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
          <EgressPathBox label="代理出口" accent info={egressIp.proxy} revealIp={revealIp} />
          <EgressPathBox
            label="直连出口"
            accent={false}
            info={egressIp.direct}
            revealIp={revealIp}
          />
        </div>
      ) : (
        <p className="rounded-[var(--radius-control)] border border-[var(--border-hairline)] bg-[var(--surface-elevated)] px-3 py-2 text-[11px] leading-relaxed text-[var(--text-secondary)]">
          默认脱敏展示 IP 地址以保护隐私，可随时点击小眼睛按钮查看完整出口 IP。
        </p>
      )}
    </Card>
  );
}

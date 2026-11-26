/**
 * Expandable release diff, release notes, and download-and-apply action box for `CoreUpdateCard`.
 */

import { Button } from '@gojona/ui';
import { ChevronDown, ChevronUp, Download } from 'lucide-react';
import { useState } from 'react';
import { formatBytes } from '../formatters.ts';
import type { CoreUpdateInfo } from '../types.ts';

function formatReleaseDate(iso?: string): string | null {
  if (!iso) return null;
  const trimmed = iso.trim();
  return trimmed.length >= 10 ? trimmed.slice(0, 10) : trimmed;
}

/** Props for {@link CoreUpdateReleaseBox}. */
export interface CoreUpdateReleaseBoxProps {
  currentVersion: string;
  info: CoreUpdateInfo;
  busy: boolean;
  updating: boolean;
  onDownloadAndApply: () => void;
}

/**
 * Renders the available Mihomo update summary with collapsible release notes and CTA button.
 */
export function CoreUpdateReleaseBox({
  currentVersion,
  info,
  busy,
  updating,
  onDownloadAndApply,
}: CoreUpdateReleaseBoxProps) {
  const [notesOpen, setNotesOpen] = useState(false);
  const metaText = [
    formatReleaseDate(info.publishedAt),
    info.assetSize ? formatBytes(info.assetSize) : null,
  ]
    .filter(Boolean)
    .join(' · ');

  return (
    <div className="flex flex-col gap-2 rounded-[var(--radius-control)] border border-[color-mix(in_oklab,var(--accent)_35%,transparent)] bg-[var(--surface-elevated)] p-2.5">
      <div className="flex flex-wrap items-center justify-between gap-1.5 text-xs font-semibold text-[var(--text-primary)]">
        <span className="font-mono">
          {currentVersion} → {info.latestVersion}
        </span>
        {metaText ? (
          <span className="text-[11px] font-normal text-[var(--text-secondary)]">{metaText}</span>
        ) : null}
      </div>

      {info.releaseNotes ? (
        <div>
          <button
            type="button"
            aria-expanded={notesOpen}
            aria-label={notesOpen ? '收起更新日志' : '展开更新日志'}
            onClick={() => setNotesOpen((prev) => !prev)}
            className="inline-flex cursor-pointer items-center gap-1 text-[11px] font-medium text-[var(--accent)]"
          >
            <span>{notesOpen ? '收起更新说明' : '查看更新说明'}</span>
            {notesOpen ? <ChevronUp className="size-3" /> : <ChevronDown className="size-3" />}
          </button>
          {notesOpen ? (
            <p className="mt-1.5 max-h-28 overflow-y-auto whitespace-pre-wrap break-words text-[11px] leading-relaxed text-[var(--text-secondary)]">
              {info.releaseNotes}
            </p>
          ) : null}
        </div>
      ) : null}

      <Button
        size="md"
        variant="primary"
        className="w-full"
        disabled={busy}
        aria-label={`下载并更新 Mihomo 内核至 ${info.latestVersion}`}
        onClick={onDownloadAndApply}
      >
        <Download className="size-3.5" />
        <span>{updating ? '正在更新...' : `下载并更新至 ${info.latestVersion}`}</span>
      </Button>
    </div>
  );
}

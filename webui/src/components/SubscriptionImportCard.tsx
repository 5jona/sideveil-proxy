/**
 * Expandable subscription import card supporting remote ClashMeta URLs and raw YAML paste.
 */

import { Button, Card, Input, SegmentedControl, type SegmentedControlOption } from '@pochita/ui';
import { ChevronDown, ChevronUp, Plus } from 'lucide-react';
import { useEffect, useState } from 'react';
import { formatProxyError } from '../errors.ts';
import type { SubscriptionImportParams } from '../types.ts';

type ImportMode = 'url' | 'yaml';

const IMPORT_MODE_OPTIONS: readonly SegmentedControlOption<ImportMode>[] = [
  { value: 'url', label: '订阅链接' },
  { value: 'yaml', label: '粘贴 YAML' },
];

/** Props for {@link SubscriptionImportCard}. */
export interface SubscriptionImportCardProps {
  importing: boolean;
  openImportSignal?: number;
  onImportSubscription: (params: SubscriptionImportParams) => Promise<void> | void;
}

/**
 * Collapsible 340dp drawer card for importing a ClashMeta subscription by remote URL or raw YAML.
 */
export function SubscriptionImportCard({
  importing,
  openImportSignal,
  onImportSubscription,
}: SubscriptionImportCardProps) {
  const [panelOpen, setPanelOpen] = useState(false);
  const [importMode, setImportMode] = useState<ImportMode>('url');
  const [name, setName] = useState('');
  const [url, setUrl] = useState('');
  const [rawYaml, setRawYaml] = useState('');
  const [importError, setImportError] = useState<string | null>(null);

  useEffect(() => {
    if (openImportSignal && openImportSignal > 0) {
      setPanelOpen(true);
    }
  }, [openImportSignal]);

  const trimmedName = name.trim();
  const trimmedUrl = url.trim();
  const trimmedYaml = rawYaml.trim();
  const canImport =
    trimmedName.length > 0 &&
    (importMode === 'url' ? trimmedUrl.length > 0 : trimmedYaml.length > 0);

  const handleImportSubmit = async () => {
    if (!canImport || importing) return;
    setImportError(null);
    try {
      await onImportSubscription({
        name: trimmedName,
        ...(importMode === 'url' ? { url: trimmedUrl } : { rawYaml: trimmedYaml }),
      });
      setName('');
      setUrl('');
      setRawYaml('');
      setPanelOpen(false);
    } catch (err) {
      setImportError(formatProxyError(err));
    }
  };

  return (
    <Card className="flex flex-col gap-2.5 p-3">
      <div className="flex items-center justify-between gap-2">
        <div className="min-w-0">
          <span className="text-xs font-semibold text-[var(--text-primary)]">导入订阅</span>
          <p className="text-[11px] text-[var(--text-secondary)]">
            支持 ClashMeta 远程订阅或离线 YAML 配置
          </p>
        </div>
        <Button
          size="sm"
          variant={panelOpen ? 'secondary' : 'pill'}
          onClick={() => setPanelOpen((prev) => !prev)}
        >
          {panelOpen ? <ChevronUp className="size-3.5" /> : <Plus className="size-3.5" />}
          <span>{panelOpen ? '收起' : '新增'}</span>
        </Button>
      </div>

      {panelOpen ? (
        <div className="flex flex-col gap-2 pt-1">
          <SegmentedControl
            options={IMPORT_MODE_OPTIONS}
            value={importMode}
            onValueChange={(mode) => {
              setImportMode(mode);
              setImportError(null);
            }}
            size="sm"
            fullWidth
            ariaLabel="导入方式切换"
          />
          <Input
            placeholder="配置名称（如：主力线路）"
            value={name}
            onChange={(e) => {
              setName(e.target.value);
              if (importError) setImportError(null);
            }}
            aria-label="订阅名称"
          />
          {importMode === 'url' ? (
            <Input
              mono
              placeholder="https://sub.example.invalid/clash"
              value={url}
              onChange={(e) => {
                setUrl(e.target.value);
                if (importError) setImportError(null);
              }}
              aria-label="ClashMeta 订阅链接"
            />
          ) : (
            <textarea
              rows={4}
              placeholder="粘贴包含 proxies 与 proxy-groups 的 ClashMeta YAML..."
              value={rawYaml}
              onChange={(e) => {
                setRawYaml(e.target.value);
                if (importError) setImportError(null);
              }}
              aria-label="YAML 配置内容"
              className="min-w-0 w-full rounded-[var(--radius-control)] border border-[var(--border-hairline)] bg-[var(--surface-card)] p-2.5 font-mono text-xs text-[var(--text-primary)] placeholder:text-[var(--text-secondary)] focus:border-[var(--accent)] focus-visible:outline-2 focus-visible:outline-[var(--accent)]"
            />
          )}
          {importError ? (
            <p role="alert" className="text-[11px] leading-relaxed text-[var(--danger)]">
              {importError}
            </p>
          ) : null}
          <Button
            size="sm"
            variant="primary"
            disabled={!canImport || importing}
            onClick={() => void handleImportSubmit()}
          >
            <ChevronDown className="size-3.5" />
            <span>{importing ? '正在解析并导入...' : '一键导入并启用'}</span>
          </Button>
        </div>
      ) : null}
    </Card>
  );
}

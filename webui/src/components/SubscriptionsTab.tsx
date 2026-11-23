import {
  Badge,
  Button,
  Card,
  cn,
  EmptyState,
  Input,
  ProgressBar,
  SegmentedControl,
  type SegmentedControlOption,
} from '@pochita/ui';
import { Check, ChevronDown, ChevronUp, Plus, RefreshCw, Rss, Trash2 } from 'lucide-react';
import { useEffect, useState } from 'react';
import { formatProxyError } from '../nodeState.ts';
import {
  formatBytes,
  formatExpireDate,
  type SubscriptionImportParams,
  type SubscriptionSummary,
} from '../types.ts';

type ImportMode = 'url' | 'yaml';

const IMPORT_MODE_OPTIONS: readonly SegmentedControlOption<ImportMode>[] = [
  { value: 'url', label: '订阅链接' },
  { value: 'yaml', label: '粘贴 YAML' },
];

const AUTO_UPDATE_OPTIONS: readonly SegmentedControlOption<string>[] = [
  { value: '0', label: '关闭' },
  { value: '6', label: '每 6 小时' },
  { value: '12', label: '每 12 小时' },
  { value: '24', label: '每 24 小时' },
];

export interface SubscriptionsTabProps {
  subscriptions: SubscriptionSummary[];
  activeId: string | null;
  autoUpdateHours: number;
  refreshingId: string | null;
  importing: boolean;
  openImportSignal?: number;
  onImportSubscription: (params: SubscriptionImportParams) => Promise<void> | void;
  onSelectSubscription: (id: string) => void;
  onRefreshSubscription: (id: string) => void;
  onDeleteSubscription: (id: string) => void;
  onChangeAutoUpdate: (hours: number) => void;
}

export function SubscriptionsTab({
  subscriptions,
  activeId,
  autoUpdateHours,
  refreshingId,
  importing,
  openImportSignal,
  onImportSubscription,
  onSelectSubscription,
  onRefreshSubscription,
  onDeleteSubscription,
  onChangeAutoUpdate,
}: SubscriptionsTabProps) {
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
        url: importMode === 'url' ? trimmedUrl : null,
        rawYaml: importMode === 'yaml' ? trimmedYaml : null,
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
    <div className="flex flex-col gap-2.5">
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

      {subscriptions.length === 0 ? (
        <EmptyState
          icon={<Rss className="size-5" />}
          title="暂无订阅配置"
          description="点击上方「新增」导入 ClashMeta 订阅链接或离线 YAML。"
        />
      ) : (
        <ul className="flex flex-col gap-2" aria-label="订阅配置列表">
          {subscriptions.map((sub) => {
            const isActive = sub.id === activeId;
            const isRefreshing = refreshingId === sub.id;
            const usedBytes = sub.userInfo
              ? sub.userInfo.uploadBytes + sub.userInfo.downloadBytes
              : 0;
            const totalBytes = sub.userInfo?.totalBytes ?? 0;
            const usagePercent =
              totalBytes > 0 ? Math.min(100, Math.round((usedBytes / totalBytes) * 100)) : 0;
            const barTone =
              usagePercent >= 90 ? 'danger' : usagePercent >= 75 ? 'warning' : 'accent';

            return (
              <li key={sub.id}>
                <Card
                  className={cn(
                    'flex flex-col gap-2 p-3',
                    isActive && 'border-[color-mix(in_oklab,var(--accent)_45%,transparent)]',
                  )}
                >
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-1.5">
                        <span className="truncate text-xs font-semibold text-[var(--text-primary)]">
                          {sub.name}
                        </span>
                        <Badge variant={isActive ? 'success' : 'neutral'} dot={isActive}>
                          {isActive ? '当前使用' : '待命'}
                        </Badge>
                      </div>
                      <p className="mt-0.5 truncate text-[11px] text-[var(--text-secondary)]">
                        {sub.displayUrl ?? '离线 YAML 配置'} · {sub.nodeCount} 节点 /{' '}
                        {sub.groupCount} 分组
                      </p>
                    </div>

                    <div className="flex shrink-0 items-center gap-1">
                      {!isActive ? (
                        <Button
                          size="sm"
                          variant="pill"
                          onClick={() => onSelectSubscription(sub.id)}
                        >
                          <Check className="size-3.5" />
                          <span>启用</span>
                        </Button>
                      ) : null}
                      {sub.hasRemoteUrl ? (
                        <Button
                          size="icon-sm"
                          variant="secondary"
                          disabled={isRefreshing}
                          aria-label={`刷新订阅 ${sub.name}`}
                          onClick={() => onRefreshSubscription(sub.id)}
                        >
                          <RefreshCw className={cn('size-3.5', isRefreshing && 'animate-spin')} />
                        </Button>
                      ) : null}
                      <Button
                        size="icon-sm"
                        variant="danger"
                        aria-label={`删除订阅 ${sub.name}`}
                        onClick={() => onDeleteSubscription(sub.id)}
                      >
                        <Trash2 className="size-3.5" />
                      </Button>
                    </div>
                  </div>

                  {sub.userInfo && totalBytes > 0 ? (
                    <div className="flex flex-col gap-1">
                      <ProgressBar
                        size="sm"
                        value={usagePercent}
                        tone={barTone}
                        label={`流量 ${formatBytes(usedBytes)} / ${formatBytes(totalBytes)}`}
                        showValue
                      />
                      <span className="text-[11px] text-[var(--text-secondary)]">
                        到期时间：{formatExpireDate(sub.userInfo.expireEpochSecs)}
                      </span>
                    </div>
                  ) : null}

                  {sub.lastError ? (
                    <p className="text-[11px] text-[var(--danger)]">
                      上次更新异常：{sub.lastError}
                    </p>
                  ) : null}
                </Card>
              </li>
            );
          })}
        </ul>
      )}

      <Card className="flex flex-col gap-2 p-3">
        <div className="flex items-center justify-between gap-2">
          <span className="text-xs font-semibold text-[var(--text-primary)]">定时自动更新</span>
          <Badge variant={autoUpdateHours > 0 ? 'accent' : 'neutral'}>
            {autoUpdateHours > 0 ? `每 ${autoUpdateHours} 小时` : '已关闭'}
          </Badge>
        </div>
        <SegmentedControl
          options={AUTO_UPDATE_OPTIONS}
          value={String(autoUpdateHours)}
          onValueChange={(val) => onChangeAutoUpdate(Number(val))}
          size="sm"
          fullWidth
          ariaLabel="定时自动更新间隔"
        />
      </Card>
    </div>
  );
}

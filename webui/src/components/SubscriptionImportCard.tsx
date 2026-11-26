/**
 * Expandable subscription import card supporting remote URLs, raw Clash YAML,
 * Base64 node lists (`ss/vmess/vless/trojan/hy2`), and smart clipboard auto-detection.
 */

import { useClipboard } from '@gojona/sideveil-sdk';
import {
  Button,
  Card,
  Input,
  SegmentedControl,
  type SegmentedControlOption,
  useToast,
} from '@gojona/ui';
import { ChevronDown, ChevronUp, ClipboardPaste, Plus } from 'lucide-react';
import { useEffect, useState } from 'react';
import { formatProxyError } from '../errors.ts';
import { detectClipboardImportKind } from '../subscriptionHelpers.ts';
import type { SubscriptionImportParams } from '../types.ts';

type ImportMode = 'url' | 'yaml';

const IMPORT_MODE_OPTIONS: readonly SegmentedControlOption<ImportMode>[] = [
  { value: 'url', label: '订阅链接' },
  { value: 'yaml', label: '粘贴配置 / Base64' },
];

/** Props for {@link SubscriptionImportCard}. */
export interface SubscriptionImportCardProps {
  importing: boolean;
  openImportSignal?: number;
  onImportSubscription: (params: SubscriptionImportParams) => Promise<void> | void;
}

/**
 * Collapsible 344dp drawer card for importing a subscription by remote URL, raw Clash YAML,
 * or Base64 node URI list.
 */
export function SubscriptionImportCard({
  importing,
  openImportSignal,
  onImportSubscription,
}: SubscriptionImportCardProps) {
  const clipboard = useClipboard();
  const { pushToast } = useToast();
  const [panelOpen, setPanelOpen] = useState(false);
  const [importMode, setImportMode] = useState<ImportMode>('url');
  const [name, setName] = useState('');
  const [url, setUrl] = useState('');
  const [rawYaml, setRawYaml] = useState('');
  const [pasting, setPasting] = useState(false);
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

  const handlePasteClipboard = async () => {
    if (pasting) return;
    setPasting(true);
    setImportError(null);
    try {
      const text = await clipboard.readText();
      const cleaned = text?.trim() ?? '';
      if (!cleaned) {
        pushToast('剪贴板为空或无法读取', 'warning');
        return;
      }
      const detected = detectClipboardImportKind(cleaned);
      if (detected.mode === 'yaml') {
        setImportMode('yaml');
        setRawYaml(cleaned);
        if (!name.trim()) setName('粘贴订阅');
        pushToast('已自动识别为节点配置并粘贴', 'info');
      } else {
        setImportMode('url');
        setUrl(cleaned);
        if (!name.trim() && detected.suggestedName) {
          setName(detected.suggestedName);
        }
        pushToast('已从剪贴板粘贴订阅链接', 'info');
      }
    } catch {
      pushToast('读取剪贴板失败，请手动粘贴', 'warning');
    } finally {
      setPasting(false);
    }
  };

  const handleImportSubmit = async () => {
    if (!canImport || importing) return;
    setImportError(null);
    try {
      await onImportSubscription({
        name: trimmedName,
        activate: true,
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
            支持 Clash YAML 与 Base64 节点列表（ss / vmess / vless / trojan / hy2）
          </p>
        </div>
        <Button
          size="sm"
          variant={panelOpen ? 'secondary' : 'pill'}
          className="shrink-0 whitespace-nowrap"
          aria-expanded={panelOpen}
          aria-label={panelOpen ? '收起导入订阅面板' : '展开新增订阅面板'}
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

          <div className="flex items-center justify-between gap-2">
            <span className="text-[11px] text-[var(--text-secondary)]">
              {importMode === 'url'
                ? '订阅链接（支持 Clash / Base64）'
                : 'Clash YAML 或 Base64 节点列表'}
            </span>
            <Button
              size="sm"
              variant="secondary"
              disabled={pasting || importing}
              aria-label="从剪贴板一键粘贴订阅内容"
              onClick={() => void handlePasteClipboard()}
            >
              <ClipboardPaste className="size-3" />
              <span>{pasting ? '读取中...' : '一键粘贴'}</span>
            </Button>
          </div>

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
              placeholder="粘贴 Clash YAML 或 Base64 / 明文节点链接（ss:// vmess:// vless:// trojan:// hy2://）..."
              value={rawYaml}
              onChange={(e) => {
                setRawYaml(e.target.value);
                if (importError) setImportError(null);
              }}
              aria-label="YAML 或 Base64 节点列表内容"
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
            aria-label="导入并启用该订阅"
            onClick={() => void handleImportSubmit()}
          >
            <ChevronDown className="size-3.5" />
            <span>{importing ? '正在解析并导入...' : '导入并启用'}</span>
          </Button>
        </div>
      ) : null}
    </Card>
  );
}

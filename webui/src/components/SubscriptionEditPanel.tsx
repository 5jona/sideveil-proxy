/**
 * Inline rename / remote-URL edit form panel inside `SubscriptionCard`.
 */

import { Button, Input } from '@gojona/ui';
import { Save } from 'lucide-react';
import { useState } from 'react';
import { formatProxyError } from '../errors.ts';
import type { SubscriptionSummary, UpdateSubscriptionParams } from '../types.ts';

/** Props for {@link SubscriptionEditPanel}. */
export interface SubscriptionEditPanelProps {
  subscription: SubscriptionSummary;
  isUpdating: boolean;
  onSave: (params: UpdateSubscriptionParams) => Promise<void> | void;
  onCancel: () => void;
}

/**
 * Renders the inline profile name and remote URL editor with validation and error feedback.
 */
export function SubscriptionEditPanel({
  subscription: sub,
  isUpdating,
  onSave,
  onCancel,
}: SubscriptionEditPanelProps) {
  const [editName, setEditName] = useState(sub.name);
  const [editUrl, setEditUrl] = useState('');
  const [editError, setEditError] = useState<string | null>(null);

  const handleSave = async () => {
    const trimmedName = editName.trim();
    const trimmedUrl = editUrl.trim();
    if (!trimmedName) {
      setEditError('订阅名称不能为空');
      return;
    }
    const nameChanged = trimmedName !== sub.name;
    const urlProvided = trimmedUrl.length > 0;
    if (!nameChanged && !urlProvided) {
      onCancel();
      return;
    }
    setEditError(null);
    try {
      await onSave({
        id: sub.id,
        ...(nameChanged ? { name: trimmedName } : {}),
        ...(urlProvided ? { url: trimmedUrl } : {}),
      });
      onCancel();
    } catch (err) {
      setEditError(formatProxyError(err));
    }
  };

  return (
    <div className="flex flex-col gap-2 rounded-[var(--radius-control)] border border-[var(--border-hairline)] bg-[var(--surface-elevated)] p-2.5">
      <Input
        value={editName}
        disabled={isUpdating}
        placeholder="订阅名称"
        aria-label={`修改订阅 ${sub.name} 名称`}
        onChange={(e) => {
          setEditName(e.target.value);
          if (editError) setEditError(null);
        }}
      />
      <Input
        mono
        value={editUrl}
        disabled={isUpdating}
        placeholder={
          sub.hasRemoteUrl
            ? '新订阅链接（留空保持不变；填写后自动拉取最新节点）'
            : '可选：绑定远程订阅链接（https://...）'
        }
        aria-label={`修改订阅 ${sub.name} 远程链接`}
        onChange={(e) => {
          setEditUrl(e.target.value);
          if (editError) setEditError(null);
        }}
      />
      {editError ? (
        <p role="alert" className="text-[11px] text-[var(--danger)]">
          {editError}
        </p>
      ) : null}
      <div className="flex items-center justify-end gap-1.5">
        <Button
          size="sm"
          variant="secondary"
          disabled={isUpdating}
          aria-label={`放弃修改订阅 ${sub.name}`}
          onClick={onCancel}
        >
          取消
        </Button>
        <Button
          size="sm"
          variant="primary"
          disabled={isUpdating || editName.trim().length === 0}
          aria-label={`保存订阅 ${sub.name} 修改`}
          onClick={() => void handleSave()}
        >
          <Save className="size-3" />
          <span>{isUpdating ? '保存中...' : '保存修改'}</span>
        </Button>
      </div>
    </div>
  );
}

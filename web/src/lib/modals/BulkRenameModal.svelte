<script lang="ts">
  import { api, type TrackDto } from '../api';
  import ModalShell from './ModalShell.svelte';

  type RenameMethod = 'split' | 'trim' | 'replace' | 'regex';

  interface PreviewRow {
    id: number;
    before: string;
    after: string;
    checked: boolean;
  }

  let {
    tracks,
    onDone,
    onClose,
  }: {
    tracks: TrackDto[];
    onDone: (renamedCount: number) => Promise<void> | void;
    onClose: () => void;
  } = $props();

  let method = $state<RenameMethod>('split');

  // Split options
  let splitSub = $state(' - ');
  let maxSplits = $state<string | number | null>('');
  let takePart = $state<string | number | null>('');
  let dropPart = $state<string | number | null>('');

  // Trim options
  let trimStart = $state<string | number | null>(0);
  let trimEnd = $state<string | number | null>(0);

  // Replace options
  let searchStr = $state('');
  let replaceWith = $state('');

  // Regex options
  let regexPattern = $state('');
  let regexReplace = $state('');

  let previewRows = $state<PreviewRow[] | null>(null);
  let saving = $state(false);
  let errorMsg = $state<string | null>(null);

  function parseOptionalInt(val: string | number | null | undefined): number | null {
    if (val === null || val === undefined) return null;
    if (typeof val === 'number') return Number.isFinite(val) ? Math.trunc(val) : null;
    const s = String(val).trim();
    if (!s) return null;
    const n = Number.parseInt(s, 10);
    return Number.isFinite(n) ? n : null;
  }

  function computeNewTitle(title: string): string {
    if (method === 'split') {
      if (!splitSub) return title;
      const rawMax = parseOptionalInt(maxSplits);
      let parts: string[];
      if (rawMax !== null && rawMax > 0) {
        parts = [];
        let rest = title;
        for (let i = 0; i < rawMax; i++) {
          const idx = rest.indexOf(splitSub);
          if (idx === -1) break;
          parts.push(rest.slice(0, idx));
          rest = rest.slice(idx + splitSub.length);
        }
        parts.push(rest);
      } else {
        parts = title.split(splitSub);
      }

      const rawTake = parseOptionalInt(takePart);
      if (rawTake !== null && rawTake >= 1) {
        const idx = rawTake - 1;
        return parts[idx] !== undefined ? parts[idx].trim() : title;
      }

      const rawDrop = parseOptionalInt(dropPart);
      if (rawDrop !== null && rawDrop >= 1 && parts.length > 1 && rawDrop <= parts.length) {
        parts.splice(rawDrop - 1, 1);
      }

      return parts.join(splitSub).trim();
    }

    if (method === 'trim') {
      const start = Math.max(0, parseOptionalInt(trimStart) ?? 0);
      const end = Math.max(0, parseOptionalInt(trimEnd) ?? 0);
      const chars = Array.from(title);
      const endIdx = end > 0 ? Math.max(start, chars.length - end) : chars.length;
      return chars.slice(start, endIdx).join('');
    }

    if (method === 'replace') {
      if (!searchStr) return title;
      return title.split(searchStr).join(replaceWith);
    }

    // regex
    if (!regexPattern) return title;
    const re = new RegExp(regexPattern, 'g');
    return title.replace(re, regexReplace);
  }

  function isRowChanged(r: PreviewRow): boolean {
    const trimmed = r.after.trim();
    return trimmed !== '' && trimmed !== r.before;
  }

  function buildPreview() {
    errorMsg = null;
    if (method === 'regex' && regexPattern) {
      try {
        new RegExp(regexPattern, 'g');
      } catch (err) {
        previewRows = null;
        errorMsg = err instanceof Error ? `Invalid regex: ${err.message}` : 'Invalid regular expression.';
        return;
      }
    }
    previewRows = tracks.map((t) => ({
      id: t.id,
      before: t.title,
      after: computeNewTitle(t.title),
      checked: true,
    }));
  }

  const checkedCount = $derived(
    previewRows ? previewRows.filter((r) => r.checked && isRowChanged(r)).length : 0,
  );

  async function applyRename() {
    if (!previewRows || saving) return;
    const toUpdate = previewRows.filter((r) => r.checked && isRowChanged(r));
    if (!toUpdate.length) {
      onClose();
      return;
    }
    saving = true;
    errorMsg = null;
    try {
      for (const row of toUpdate) {
        await api.editTrack(row.id, { title: row.after.trim() });
      }
      await onDone(toUpdate.length);
    } catch {
      errorMsg = 'Failed to rename one or more tracks.';
      saving = false;
    }
  }
</script>

<ModalShell
  title={`Rename (${tracks.length})`}
  wide={true}
  isDirty={previewRows !== null || saving}
  disableClose={saving}
  {onClose}
>
  <label class="rename-field">
    <span class="field-label">Method</span>
    <select bind:value={method} disabled={saving}>
      <option value="split">Split</option>
      <option value="trim">Trim</option>
      <option value="replace">Replace</option>
      <option value="regex">Regex</option>
    </select>
  </label>

  {#if method === 'split'}
    <div class="modal-row">
      <label class="rename-field">
        <span class="field-label">Substring</span>
        <input type="text" placeholder="e.g. - " bind:value={splitSub} disabled={saving} />
      </label>
      <label class="rename-field">
        <span class="field-label">Max splits (optional)</span>
        <input type="number" min="1" placeholder="Unlimited" bind:value={maxSplits} disabled={saving} />
      </label>
    </div>
    <div class="modal-row">
      <label class="rename-field">
        <span class="field-label">Take part N (1-based, optional)</span>
        <input type="number" min="1" placeholder="e.g. 2" bind:value={takePart} disabled={saving} />
      </label>
      <label class="rename-field">
        <span class="field-label">Drop part N (1-based, optional)</span>
        <input type="number" min="1" placeholder="e.g. 1" bind:value={dropPart} disabled={saving} />
      </label>
    </div>
  {:else if method === 'trim'}
    <div class="modal-row">
      <label class="rename-field">
        <span class="field-label">Length from start</span>
        <input type="number" min="0" bind:value={trimStart} disabled={saving} />
      </label>
      <label class="rename-field">
        <span class="field-label">Length at end</span>
        <input type="number" min="0" bind:value={trimEnd} disabled={saving} />
      </label>
    </div>
  {:else if method === 'replace'}
    <div class="modal-row">
      <label class="rename-field">
        <span class="field-label">Search string</span>
        <input type="text" placeholder="Text to find" bind:value={searchStr} disabled={saving} />
      </label>
      <label class="rename-field">
        <span class="field-label">Replace with</span>
        <input type="text" placeholder="Replacement" bind:value={replaceWith} disabled={saving} />
      </label>
    </div>
  {:else}
    <div class="regex-help-row">
      <a
        class="plugin-link"
        href="https://developer.mozilla.org/en-US/docs/Web/JavaScript/Guide/Regular_expressions/Cheatsheet"
        target="_blank"
        rel="noopener noreferrer"
      >
        Regex syntax documentation ↗
      </a>
    </div>
    <div class="modal-row">
      <label class="rename-field">
        <span class="field-label">Regex</span>
        <input type="text" placeholder="e.g. ^\d+\s*-\s*" bind:value={regexPattern} disabled={saving} />
      </label>
      <label class="rename-field">
        <span class="field-label">Replace with</span>
        <input type="text" placeholder="e.g. $1" bind:value={regexReplace} disabled={saving} />
      </label>
    </div>
  {/if}

  <div class="preview-trigger-row">
    <button type="button" class="pill-btn" disabled={saving} onclick={buildPreview}>
      Preview
    </button>
  </div>

  {#if errorMsg}
    <div class="modal-error">{errorMsg}</div>
  {/if}

  {#if previewRows}
    <div class="rename-preview-list">
      {#each previewRows as row (row.id)}
        <label class="rename-preview-row" class:changed={isRowChanged(row)}>
          <input type="checkbox" bind:checked={row.checked} disabled={saving} />
          <div class="rename-diff">
            <span class="rename-before">{row.before}</span>
            <span class="rename-arrow">→</span>
            <span class="rename-after">{row.after || '(empty)'}</span>
          </div>
        </label>
      {/each}
    </div>
  {/if}

  <div class="modal-actions">
    <button type="button" class="pill-btn" disabled={saving} onclick={onClose}>Cancel</button>
    {#if previewRows}
      <button
        type="button"
        class="pill-btn primary"
        disabled={saving || checkedCount === 0}
        onclick={applyRename}
      >
        {saving ? 'Renaming…' : `Rename${checkedCount ? ` (${checkedCount})` : ''}`}
      </button>
    {/if}
  </div>
</ModalShell>

<style>
  .rename-field {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .field-label {
    font-size: 0.78rem;
    color: var(--text-secondary);
  }
  .preview-trigger-row {
    display: flex;
    justify-content: flex-start;
  }
  .rename-preview-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 44vh;
    overflow-y: auto;
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    padding: 8px;
    background: var(--bg-canvas);
  }
  .rename-preview-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 8px;
    border-radius: 8px;
    font-size: 0.85rem;
    cursor: pointer;
  }
  .rename-preview-row:hover {
    background: var(--bg-hover);
  }
  .rename-preview-row input[type='checkbox'] {
    width: 16px;
    height: 16px;
    flex: 0 0 16px;
    margin: 0;
    accent-color: var(--accent);
  }
  .rename-diff {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex: 1;
  }
  .rename-before {
    color: var(--text-secondary);
    word-break: break-word;
  }
  .rename-arrow {
    color: var(--text-secondary);
    flex-shrink: 0;
  }
  .rename-after {
    font-weight: 600;
    color: var(--text-primary);
    word-break: break-word;
  }
  .rename-preview-row:not(.changed) .rename-after {
    font-weight: 400;
    color: var(--text-secondary);
  }
</style>

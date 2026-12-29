<script lang="ts">
  import { api, type PluginTrackAlbumPreviewDto } from '../api';
  import ModalShell from './ModalShell.svelte';

  let {
    pluginLabel,
    actionLabel,
    loading = false,
    error = null,
    preview = null,
    onDone,
    onClose,
  }: {
    pluginLabel: string;
    actionLabel: string;
    loading?: boolean;
    error?: string | null;
    preview?: PluginTrackAlbumPreviewDto | null;
    onDone: (updatedCount: number) => Promise<void> | void;
    onClose: () => void;
  } = $props();

  let selectedIds = $state<Set<number>>(new Set());
  let applying = $state(false);
  let applyError = $state<string | null>(null);

  $effect(() => {
    if (preview) {
      selectedIds = new Set(
        preview.matches.filter((m) => m.matched && m.changed).map((m) => m.track_id),
      );
      applyError = null;
    } else {
      selectedIds = new Set();
    }
  });

  function toggleTrack(id: number) {
    const next = new Set(selectedIds);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    selectedIds = next;
  }

  async function applySelected() {
    if (!preview || applying) return;
    const toApply = preview.matches.filter(
      (m) => selectedIds.has(m.track_id) && m.matched && m.proposed_album,
    );
    if (!toApply.length) {
      onClose();
      return;
    }
    applying = true;
    applyError = null;
    try {
      for (const m of toApply) {
        const body: Record<string, unknown> = { album: m.proposed_album };
        if (m.proposed_year != null) {
          body.year = m.proposed_year;
        }
        await api.editTrack(m.track_id, body);
      }
      await onDone(toApply.length);
    } catch {
      applyError = 'Failed to update one or more tracks.';
      applying = false;
    }
  }
</script>

<ModalShell
  title={actionLabel}
  wide={true}
  isDirty={applying || selectedIds.size > 0}
  disableClose={applying}
  {onClose}
>
  {#snippet subtitle()}
    External plugin: {pluginLabel}
  {/snippet}

  {#if loading}
    <p class="modal-desc">Searching {pluginLabel} for selected tracks…</p>
  {:else if error}
    <p class="modal-error">{error}</p>
  {:else if preview}
    {#if applyError}
      <p class="modal-error">{applyError}</p>
    {/if}

    {#if preview.matches.length === 0}
      <p class="modal-desc">No tracks to update.</p>
    {:else}
      <div class="album-sync-list">
        {#each preview.matches as m (m.track_id)}
          <label
            class="album-sync-row"
            class:changed={m.matched && m.changed}
            class:unmatched={!m.matched}
          >
            <input
              type="checkbox"
              checked={selectedIds.has(m.track_id)}
              disabled={applying || !m.matched || !m.proposed_album}
              onchange={() => toggleTrack(m.track_id)}
            />
            <div class="album-sync-body">
              <div class="album-sync-title">
                <span>{m.track_title}</span>
                {#if m.permalink}
                  <a
                    class="plugin-link"
                    href={m.permalink}
                    target="_blank"
                    rel="noopener noreferrer"
                    onclick={(e) => e.stopPropagation()}
                  >
                    ↗
                  </a>
                {/if}
              </div>
              <div class="album-sync-diff">
                <span class="album-before">{m.current_album || '(no album)'}</span>
                <span class="album-arrow">→</span>
                {#if m.matched && m.proposed_album}
                  <span class="album-after">
                    {m.proposed_album}{m.proposed_year ? ` (${m.proposed_year})` : ''}
                  </span>
                {:else}
                  <span class="album-none">No match found</span>
                {/if}
              </div>
            </div>
          </label>
        {/each}
      </div>
    {/if}
  {/if}

  <div class="modal-actions">
    <button type="button" class="pill-btn" disabled={applying} onclick={onClose}>Cancel</button>
    {#if preview && !loading}
      <button
        type="button"
        class="pill-btn primary"
        disabled={applying || selectedIds.size === 0}
        onclick={applySelected}
      >
        {applying ? 'Applying…' : `Apply${selectedIds.size ? ` (${selectedIds.size})` : ''}`}
      </button>
    {/if}
  </div>
</ModalShell>

<style>
  .album-sync-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 52vh;
    overflow-y: auto;
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    padding: 8px;
    background: var(--bg-canvas);
  }
  .album-sync-row {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 8px;
    border-radius: 8px;
    cursor: pointer;
  }
  .album-sync-row:hover {
    background: var(--bg-hover);
  }
  .album-sync-row.unmatched {
    opacity: 0.65;
    cursor: default;
  }
  .album-sync-row input[type='checkbox'] {
    width: 16px;
    height: 16px;
    flex: 0 0 16px;
    margin: 2px 0 0;
    accent-color: var(--accent);
  }
  .album-sync-body {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    flex: 1;
  }
  .album-sync-title {
    display: flex;
    align-items: center;
    gap: 6px;
    font-weight: 600;
    font-size: 0.9rem;
    word-break: break-word;
  }
  .album-sync-diff {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    font-size: 0.82rem;
  }
  .album-before {
    color: var(--text-secondary);
    word-break: break-word;
  }
  .album-arrow {
    color: var(--text-secondary);
    flex-shrink: 0;
  }
  .album-after {
    font-weight: 600;
    color: var(--text-primary);
    word-break: break-word;
  }
  .album-sync-row:not(.changed) .album-after {
    font-weight: 400;
    color: var(--text-secondary);
  }
  .album-none {
    font-style: italic;
    color: var(--text-secondary);
  }
</style>

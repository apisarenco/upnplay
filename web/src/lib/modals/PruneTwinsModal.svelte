<script lang="ts">
  import { api, formatDuration, type PreviewTwinsResp } from '../api';
  import ModalShell from './ModalShell.svelte';

  let {
    selectedCount,
    loading = false,
    error = null,
    preview = null,
    onDone,
    onClose,
  }: {
    selectedCount: number;
    loading?: boolean;
    error?: string | null;
    preview?: PreviewTwinsResp | null;
    onDone: (deletedTracks: number) => Promise<void> | void;
    onClose: () => void;
  } = $props();

  let keepIds = $state<Set<number>>(new Set());
  let pruning = $state(false);
  let pruneError = $state<string | null>(null);

  $effect(() => {
    if (preview) {
      const next = new Set<number>();
      for (const g of preview.groups) {
        // Always keep any twin outside the user's current selection by default
        let keptAny = false;
        for (const m of g.members) {
          if (!m.in_selection) {
            next.add(m.track_id);
            keptAny = true;
          }
        }
        // Keep the physical file (or first member) by default
        const primary = g.members.find((m) => !m.is_placeholder) ?? g.members[0];
        if (primary && !keptAny) {
          next.add(primary.track_id);
        } else if (primary && !next.has(primary.track_id) && g.members.every((m) => m.in_selection)) {
          next.add(primary.track_id);
        }
      }
      keepIds = next;
      pruneError = null;
    } else {
      keepIds = new Set();
    }
  });

  function toggleKeep(trackId: number) {
    const next = new Set(keepIds);
    if (next.has(trackId)) next.delete(trackId);
    else next.add(trackId);
    keepIds = next;
  }

  const invalidGroups = $derived(
    preview
      ? new Set(
          preview.groups
            .filter((g) => g.members.every((m) => !keepIds.has(m.track_id)))
            .map((g) => g.effective_file_id),
        )
      : new Set<number>(),
  );

  const toDeleteIds = $derived(
    preview
      ? preview.groups.flatMap((g) =>
          g.members.filter((m) => !keepIds.has(m.track_id)).map((m) => m.track_id),
        )
      : [],
  );

  async function applyPrune() {
    if (!preview || pruning || invalidGroups.size > 0 || toDeleteIds.length === 0) return;
    pruning = true;
    pruneError = null;
    try {
      const res = await api.pruneTrackTwins(toDeleteIds);
      await onDone(res.deleted_tracks);
    } catch {
      pruneError =
        'Could not prune selected twins. Ensure at least one reference remains for every file.';
      pruning = false;
    }
  }
</script>

<ModalShell
  title={`Prune Digital Twins (${selectedCount})`}
  wide={true}
  isDirty={pruning || toDeleteIds.length > 0}
  disableClose={pruning}
  {onClose}
>
  {#snippet subtitle()}
    Check the twin instances you want to keep. Unchecked instances will be removed (at least one copy per file must remain).
  {/snippet}

  {#if loading}
    <p class="modal-desc">Inspecting selected tracks for shared file references…</p>
  {:else if error}
    <p class="modal-error">{error}</p>
  {:else if preview}
    {#if pruneError}
      <p class="modal-error">{pruneError}</p>
    {/if}

    {#if preview.groups.length === 0}
      <p class="modal-desc">
        No digital twins found among the selected tracks. Every selected track is the only reference to its file — use Delete with typed confirmation to remove files permanently.
      </p>
    {:else}
      {#if preview.skipped_unique_count > 0}
        <p class="modal-desc">
          {preview.skipped_unique_count} selected track{preview.skipped_unique_count === 1 ? ' is' : 's are'} unique (only 1 reference to their file) and cannot be pruned here.
        </p>
      {/if}

      <div class="twins-list">
        {#each preview.groups as grp (grp.effective_file_id)}
          {@const isInvalid = invalidGroups.has(grp.effective_file_id)}
          <div class="twin-group" class:invalid={isInvalid}>
            <div class="twin-group-header">
              <span class="twin-file-path" title={grp.canonical_path}>{grp.canonical_path}</span>
              <span class="twin-tech tabular">
                {grp.codec.toUpperCase()}{grp.bitrate_kbps ? ` · ${grp.bitrate_kbps} kbps` : ''} · {formatDuration(grp.duration_ms)}
              </span>
            </div>

            {#if isInvalid}
              <div class="twin-warn">
                At least one copy must be kept. Deleting all references to a file requires typed-name Delete confirmation.
              </div>
            {/if}

            {#each grp.members as m (m.track_id)}
              {@const kept = keepIds.has(m.track_id)}
              <label class="twin-row" class:pruning={!kept}>
                <input
                  type="checkbox"
                  checked={kept}
                  disabled={pruning}
                  onchange={() => toggleKeep(m.track_id)}
                />
                <div class="twin-body">
                  <div class="twin-title-line">
                    <span class="twin-title">{m.title}</span>
                    <span class="twin-badge" class:primary={!m.is_placeholder}>
                      {m.is_placeholder ? 'Link' : 'Primary file'}
                    </span>
                    {#if !m.in_selection}
                      <span class="twin-badge">Outside selection</span>
                    {/if}
                    <span class="twin-status" class:keep={kept}>
                      {kept ? 'Keep' : 'Remove'}
                    </span>
                  </div>
                  <div class="twin-sub">
                    {m.artist} · {m.album}
                    {#if m.disc_number != null || m.track_number != null}
                      · {m.disc_number != null ? `Disc ${m.disc_number} ` : ''}{m.track_number != null ? `#${m.track_number}` : ''}
                    {/if}
                  </div>
                  <div class="twin-path">{m.relative_path}</div>
                </div>
              </label>
            {/each}
          </div>
        {/each}
      </div>
    {/if}
  {/if}

  <div class="modal-actions">
    <button type="button" class="pill-btn" disabled={pruning} onclick={onClose}>Cancel</button>
    {#if preview && preview.groups.length > 0 && !loading}
      <button
        type="button"
        class="pill-btn primary"
        disabled={pruning || invalidGroups.size > 0 || toDeleteIds.length === 0}
        onclick={applyPrune}
      >
        {pruning ? 'Pruning…' : `Prune (${toDeleteIds.length})`}
      </button>
    {/if}
  </div>
</ModalShell>

<style>
  .twins-list {
    display: flex;
    flex-direction: column;
    gap: 12px;
    max-height: 56vh;
    overflow-y: auto;
    padding-right: 2px;
  }
  .twin-group {
    border: 1px solid var(--border-subtle);
    border-radius: 12px;
    background: var(--bg-canvas);
    padding: 10px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .twin-group.invalid {
    border-color: var(--danger);
  }
  .twin-group-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding-bottom: 6px;
    border-bottom: 1px solid var(--border-subtle);
    font-size: 0.78rem;
    color: var(--text-secondary);
  }
  .twin-file-path {
    font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  .twin-tech {
    flex-shrink: 0;
  }
  .twin-warn {
    font-size: 0.8rem;
    color: var(--danger);
    font-weight: 600;
  }
  .twin-row {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 7px 8px;
    border-radius: 8px;
    cursor: pointer;
  }
  .twin-row:hover {
    background: var(--bg-hover);
  }
  .twin-row.pruning {
    opacity: 0.78;
  }
  .twin-row input[type='checkbox'] {
    width: 16px;
    height: 16px;
    flex: 0 0 16px;
    margin: 2px 0 0;
    accent-color: var(--accent);
  }
  .twin-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .twin-title-line {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }
  .twin-title {
    font-weight: 600;
    font-size: 0.88rem;
  }
  .twin-badge {
    font-size: 0.7rem;
    padding: 1px 6px;
    border-radius: 9999px;
    background: var(--bg-surface-alt);
    color: var(--text-secondary);
  }
  .twin-badge.primary {
    background: var(--accent-soft);
    color: var(--accent);
  }
  .twin-status {
    margin-left: auto;
    font-size: 0.72rem;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.03em;
    color: var(--danger);
  }
  .twin-status.keep {
    color: var(--accent);
  }
  .twin-sub {
    font-size: 0.8rem;
    color: var(--text-secondary);
  }
  .twin-path {
    font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
    font-size: 0.74rem;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>

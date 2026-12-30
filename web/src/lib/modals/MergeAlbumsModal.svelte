<script lang="ts">
  import { artUrl, formatAlbumRowSub, type AlbumDto } from '../api';
  import Icon from '../Icon.svelte';
  import ModalShell from './ModalShell.svelte';

  let {
    albumTitle,
    initialAlbumId,
    candidates,
    loading,
    error,
    merging,
    onSubmit,
    onClose,
  }: {
    albumTitle: string;
    initialAlbumId: number;
    candidates: AlbumDto[];
    loading: boolean;
    error: string | null;
    merging: boolean;
    onSubmit: (targetAlbumId: number, sourceAlbumIds: number[], markAsCompilation: boolean) => void;
    onClose: () => void;
  } = $props();

  let selectedIds = $state<Set<number>>(new Set());
  let targetId = $state<number>(0);
  let markAsCompilation = $state<boolean>(false);
  let userToggledCompilation = $state<boolean>(false);

  $effect(() => {
    const _init = initialAlbumId;
    const list = candidates;
    if (list.length > 0) {
      selectedIds = new Set(list.map((a) => a.id));
      targetId = list.some((a) => a.id === _init) ? _init : list[0].id;
      userToggledCompilation = false;
    } else {
      selectedIds = new Set();
      targetId = _init;
    }
  });

  const selectedAlbums = $derived(candidates.filter((a) => selectedIds.has(a.id)));
  const hasMultipleArtists = $derived.by(() => {
    if (selectedAlbums.some((a) => a.is_compilation)) return true;
    const keys = new Set(
      selectedAlbums.map((a) =>
        a.artist_id != null ? `id:${a.artist_id}` : `name:${a.artist_name.trim().toLowerCase()}`,
      ),
    );
    return keys.size > 1;
  });

  $effect(() => {
    if (!userToggledCompilation) {
      markAsCompilation = hasMultipleArtists;
    }
  });

  function toggleAlbum(id: number) {
    const next = new Set(selectedIds);
    if (next.has(id)) {
      next.delete(id);
      if (targetId === id) {
        const first = candidates.find((a) => next.has(a.id));
        if (first) targetId = first.id;
      }
    } else {
      next.add(id);
      if (!next.has(targetId)) {
        targetId = id;
      }
    }
    selectedIds = next;
  }

  function selectAll(checked: boolean) {
    if (checked) {
      selectedIds = new Set(candidates.map((a) => a.id));
      if (!selectedIds.has(targetId) && candidates.length > 0) {
        targetId = candidates[0].id;
      }
    } else {
      selectedIds = new Set();
    }
  }

  const sourceIds = $derived(
    selectedAlbums.map((a) => a.id).filter((id) => id !== targetId),
  );
  const canSubmit = $derived(
    !loading &&
      !merging &&
      selectedIds.has(targetId) &&
      (sourceIds.length > 0 || (markAsCompilation && !selectedAlbums.find((a) => a.id === targetId)?.is_compilation)),
  );
  const totalSelectedTracks = $derived(
    selectedAlbums.reduce((sum, a) => sum + a.track_count, 0),
  );

  function handleSubmit(e: Event) {
    e.preventDefault();
    if (!canSubmit) return;
    onSubmit(targetId, sourceIds, markAsCompilation);
  }
</script>

<ModalShell
  title="Merge Albums"
  wide={true}
  asForm={true}
  isDirty={merging}
  disableClose={merging}
  onSubmit={handleSubmit}
  {onClose}
>
  {#if loading}
    <p class="modal-desc">Finding albums matching "{albumTitle}"…</p>
  {:else if error}
    <p class="modal-error">{error}</p>
  {:else if candidates.length <= 1}
    <p class="modal-desc">
      No other albums share the title "{albumTitle}".
    </p>
    {#if candidates.length === 1 && !candidates[0].is_compilation}
      <label class="comp-toggle">
        <input
          type="checkbox"
          checked={markAsCompilation}
          onchange={(e) => {
            userToggledCompilation = true;
            markAsCompilation = (e.currentTarget as HTMLInputElement).checked;
          }}
        />
        <span>Mark this album as a compilation (Various Artists)</span>
      </label>
    {/if}
  {:else}
    <div class="merge-summary">
      <p class="modal-desc">
        {candidates.length} albums share the title <strong>{albumTitle}</strong>. Select which ones to merge into the target album ({totalSelectedTracks} {totalSelectedTracks === 1 ? 'track' : 'tracks'} total).
      </p>
      <div class="merge-bulk-actions">
        <button type="button" class="pill-btn sm" disabled={merging} onclick={() => selectAll(true)}>
          Select all
        </button>
        <button type="button" class="pill-btn sm" disabled={merging} onclick={() => selectAll(false)}>
          Deselect all
        </button>
      </div>
    </div>

    <div class="merge-album-list">
      {#each candidates as al (al.id)}
        {@const checked = selectedIds.has(al.id)}
        {@const isTarget = checked && targetId === al.id}
        <div class="merge-album-row" class:unchecked={!checked} class:is-target={isTarget}>
          <input
            type="checkbox"
            class="merge-cb"
            {checked}
            disabled={merging}
            aria-label={`Include ${al.title} by ${al.artist_name}`}
            onchange={() => toggleAlbum(al.id)}
          />
          <div class="art thumb">
            {#if al.art_id}
              <img src={artUrl(al.art_id, 'tiny')} alt="" loading="lazy" />
            {:else}
              <div class="art-ph"><Icon name="music" size={18} /></div>
            {/if}
          </div>
          <div class="row-meta" onclick={() => !merging && toggleAlbum(al.id)}>
            <div class="row-title">{al.title}</div>
            <div class="row-sub">{al.artist_name}</div>
            <div class="row-sub tabular">{formatAlbumRowSub(al)}</div>
          </div>
          <label class="target-pick" title="Keep this album's ID and primary metadata as the merge target">
            <input
              type="radio"
              name="merge-target-album"
              checked={isTarget}
              disabled={!checked || merging}
              onchange={() => (targetId = al.id)}
            />
            <span>{isTarget ? 'Target' : 'Set target'}</span>
          </label>
        </div>
      {/each}
    </div>

    <label class="comp-toggle">
      <input
        type="checkbox"
        checked={markAsCompilation}
        disabled={merging}
        onchange={(e) => {
          userToggledCompilation = true;
          markAsCompilation = (e.currentTarget as HTMLInputElement).checked;
        }}
      />
      <span>Mark as compilation (Various Artists — keeps each track's individual artist)</span>
    </label>
  {/if}

  <div class="modal-actions">
    <button type="button" class="pill-btn" disabled={merging} onclick={onClose}>Cancel</button>
    <button type="submit" class="pill-btn primary" disabled={!canSubmit}>
      {#if merging}
        Merging…
      {:else if sourceIds.length > 0}
        Merge ({selectedAlbums.length})
      {:else}
        Mark as Compilation
      {/if}
    </button>
  </div>
</ModalShell>

<style>
  .merge-summary {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }
  .merge-summary .modal-desc {
    margin: 0;
    flex: 1;
    min-width: 220px;
  }
  .merge-bulk-actions {
    display: flex;
    gap: 6px;
    flex-shrink: 0;
  }
  .merge-album-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 46vh;
    overflow-y: auto;
    padding: 4px;
    border-radius: 12px;
    background: var(--bg-surface-alt);
    border: 1px solid var(--border-subtle);
  }
  .merge-album-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 10px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid transparent;
    transition: opacity 150ms ease, border-color 150ms ease;
  }
  .merge-album-row.is-target {
    border-color: var(--accent);
  }
  .merge-album-row.unchecked {
    opacity: 0.5;
  }
  .merge-cb {
    width: 16px;
    height: 16px;
    flex-shrink: 0;
    accent-color: var(--accent);
    cursor: pointer;
  }
  .art.thumb {
    width: 44px;
    height: 44px;
    border-radius: 8px;
    flex-shrink: 0;
    background: var(--bg-surface-alt);
    border: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
  }
  .art.thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  .art-ph {
    display: inline-flex;
    color: var(--text-secondary);
  }
  .row-meta {
    flex: 1;
    min-width: 0;
    cursor: pointer;
  }
  .row-title {
    font-size: 0.94rem;
    font-weight: 700;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .row-sub {
    font-size: 0.8rem;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .target-pick {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 0.78rem;
    font-weight: 600;
    color: var(--text-secondary);
    flex-shrink: 0;
    cursor: pointer;
  }
  .merge-album-row.is-target .target-pick {
    color: var(--accent);
  }
  .target-pick input {
    width: auto;
    margin: 0;
    accent-color: var(--accent);
  }
  .comp-toggle {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 0.84rem;
    color: var(--text-primary);
    cursor: pointer;
    padding: 4px 2px;
  }
  .comp-toggle input {
    width: 16px;
    height: 16px;
    flex-shrink: 0;
    accent-color: var(--accent);
  }
</style>

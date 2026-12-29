<script lang="ts">
  import type { PluginAlbumMetadataPreviewDto, PluginTrackSyncPreviewDto } from '../api';
  import ModalShell from './ModalShell.svelte';

  let {
    actionLabel,
    pluginDisplayName,
    loading,
    applying,
    error,
    preview,
    applyAlbumMetadata,
    selectedTrackIds,
    onToggleAlbumMetadata,
    onToggleTrack,
    onApply,
    onClose,
  }: {
    actionLabel: string;
    pluginDisplayName: string;
    loading: boolean;
    applying: boolean;
    error: string | null;
    preview: PluginTrackSyncPreviewDto | null;
    applyAlbumMetadata: boolean;
    selectedTrackIds: Set<number>;
    onToggleAlbumMetadata: () => void;
    onToggleTrack: (trackId: number) => void;
    onApply: () => void;
    onClose: () => void;
  } = $props();

  function albumFieldChanges(a: PluginAlbumMetadataPreviewDto): Array<{
    label: string;
    from: string;
    to: string;
  }> {
    const changes: Array<{ label: string; from: string; to: string }> = [];
    if (a.proposed_title && a.proposed_title !== a.current_title) {
      changes.push({ label: 'Title', from: a.current_title, to: a.proposed_title });
    }
    if (a.proposed_year && a.proposed_year !== a.current_year) {
      changes.push({
        label: 'Year',
        from: a.current_year ? String(a.current_year) : '—',
        to: String(a.proposed_year),
      });
    }
    if (a.proposed_label && a.proposed_label !== a.current_label) {
      changes.push({ label: 'Label', from: a.current_label || '—', to: a.proposed_label });
    }
    if (a.proposed_release_date && a.proposed_release_date !== a.current_release_date) {
      changes.push({
        label: 'Release date',
        from: a.current_release_date || '—',
        to: a.proposed_release_date,
      });
    }
    if (a.proposed_release_country && a.proposed_release_country !== a.current_release_country) {
      changes.push({
        label: 'Country',
        from: a.current_release_country || '—',
        to: a.proposed_release_country,
      });
    }
    if (a.proposed_catalog_number && a.proposed_catalog_number !== a.current_catalog_number) {
      changes.push({
        label: 'Catalog #',
        from: a.current_catalog_number || '—',
        to: a.proposed_catalog_number,
      });
    }
    if (a.proposed_release_format && a.proposed_release_format !== a.current_release_format) {
      changes.push({
        label: 'Format',
        from: a.current_release_format || '—',
        to: a.proposed_release_format,
      });
    }
    const curGenres = a.current_genres.join(', ');
    const propGenres = a.proposed_genres.join(', ');
    if (propGenres && propGenres !== curGenres) {
      changes.push({ label: 'Genres', from: curGenres || '—', to: propGenres });
    }
    if (a.proposed_description && a.proposed_description !== a.current_description) {
      changes.push({
        label: 'Description',
        from: a.current_description ? 'Current notes' : '—',
        to: `${a.proposed_description.slice(0, 72)}${a.proposed_description.length > 72 ? '…' : ''}`,
      });
    }
    return changes;
  }
</script>

<ModalShell
  title={actionLabel}
  wide={true}
  isDirty={applying}
  disableClose={applying}
  {onClose}
>
  {#snippet subtitle()}
    External plugin: {pluginDisplayName}
    {#if preview?.permalink}
      · <a
          class="plugin-link"
          href={preview.permalink}
          target="_blank"
          rel="noopener noreferrer"
        >View source ↗</a>
    {/if}
  {/snippet}

  {#if loading}
    <p class="modal-desc">Fetching album details from {pluginDisplayName}…</p>
  {:else if error}
    <p class="modal-desc error-text">{error}</p>
  {:else if preview}
    {@const albumChanges = preview.album ? albumFieldChanges(preview.album) : []}
    {@const matchedCount = preview.matches.filter((m) => m.matched).length}
    {@const hasSelection = (applyAlbumMetadata && Boolean(preview.album)) || selectedTrackIds.size > 0}
    {#if !preview.matched && preview.remote_track_count === 0}
      <p class="modal-desc">No matching album was found on {pluginDisplayName}.</p>
    {:else}
      {#if preview.album}
        <label class="sync-album-card" class:unchanged={!preview.album.changed}>
          <input
            type="checkbox"
            disabled={applying}
            checked={applyAlbumMetadata}
            onchange={onToggleAlbumMetadata}
          />
          <div class="sync-album-body">
            <div class="sync-album-header">
              <span>Album title & metadata</span>
              <span class="sync-score" class:unchanged={!preview.album.changed}>
                {preview.album.changed ? `${albumChanges.length} update${albumChanges.length === 1 ? '' : 's'}` : 'Same'}
              </span>
            </div>
            {#if albumChanges.length > 0}
              <div class="sync-album-fields">
                {#each albumChanges as ch}
                  <div class="sync-album-field">
                    <span class="sync-field-label">{ch.label}</span>
                    <span class="sync-field-from">{ch.from}</span>
                    <span class="sync-field-arrow">→</span>
                    <span class="sync-field-to">{ch.to}</span>
                  </div>
                {/each}
              </div>
            {:else}
              <div class="sync-match-line unmatched-label">All album metadata already matches</div>
            {/if}
          </div>
        </label>
      {/if}

      {#if preview.remote_track_count === 0}
        <p class="modal-desc">No tracklist was found on {pluginDisplayName} for this release.</p>
      {:else}
        <p class="modal-desc">
          Matched <strong>{matchedCount}</strong> of <strong>{preview.matches.length}</strong> local tracks
          against {preview.remote_track_count} tracks from {pluginDisplayName}.
        </p>
        <div class="sync-match-list">
          {#each preview.matches as m (m.track_id)}
            <label class="sync-match-row" class:unmatched={!m.matched}>
              <input
                type="checkbox"
                disabled={!m.matched || applying}
                checked={selectedTrackIds.has(m.track_id)}
                onchange={() => onToggleTrack(m.track_id)}
              />
              <div class="sync-match-body">
                <div class="sync-match-line current">
                  <span class="sync-pos tabular">D{m.current_disc_number ?? '–'}·#{m.current_track_number ?? '–'}</span>
                  <span class="sync-title">{m.current_title}</span>
                </div>
                {#if m.matched}
                  <div class="sync-match-line proposed" class:changed={m.changed}>
                    <span class="sync-pos tabular">→ D{m.proposed_disc_number ?? '–'}·#{m.proposed_track_number ?? '–'}</span>
                    <span class="sync-title">{m.proposed_title}</span>
                  </div>
                {:else}
                  <div class="sync-match-line unmatched-label">No match found</div>
                {/if}
              </div>
              <div class="sync-match-right tabular">
                {#if m.matched}
                  <span class="sync-score" class:unchanged={!m.changed}>
                    {m.changed ? `${Math.round(m.similarity * 100)}%` : 'Same'}
                  </span>
                {:else}
                  <span class="sync-score unchanged">—</span>
                {/if}
              </div>
            </label>
          {/each}
        </div>
      {/if}
    {/if}

    <div class="modal-actions">
      <button type="button" class="pill-btn" disabled={applying} onclick={onClose}>Cancel</button>
      {#if preview.matched || preview.remote_track_count > 0}
        <button
          type="button"
          class="pill-btn primary"
          disabled={applying || !hasSelection}
          onclick={onApply}
        >
          {#if applying}
            Applying…
          {:else}
            Apply ({(applyAlbumMetadata && preview.album ? 'album' : '')}{applyAlbumMetadata && preview.album && selectedTrackIds.size > 0 ? ' + ' : ''}{selectedTrackIds.size > 0 ? `${selectedTrackIds.size} track${selectedTrackIds.size === 1 ? '' : 's'}` : ''})
          {/if}
        </button>
      {/if}
    </div>
  {:else}
    <div class="modal-actions">
      <button type="button" class="pill-btn" disabled={applying} onclick={onClose}>Cancel</button>
    </div>
  {/if}
</ModalShell>

<style>
  .sync-album-card {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 10px 12px;
    margin-bottom: 12px;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface-alt);
    cursor: pointer;
  }
  .sync-album-card.unchanged {
    opacity: 0.78;
  }
  .sync-album-card input[type='checkbox'] {
    width: 18px;
    height: 18px;
    flex: 0 0 18px;
    margin: 2px 0 0;
    accent-color: var(--accent);
    cursor: pointer;
  }
  .sync-album-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .sync-album-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 0.88rem;
    font-weight: 600;
  }
  .sync-album-fields {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .sync-album-field {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 6px;
    font-size: 0.8rem;
  }
  .sync-field-label {
    font-weight: 600;
    color: var(--text-secondary);
    min-width: 84px;
  }
  .sync-field-from {
    color: var(--text-secondary);
    overflow-wrap: anywhere;
  }
  .sync-field-arrow {
    color: var(--text-secondary);
  }
  .sync-field-to {
    color: var(--text-primary);
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .sync-match-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-height: 46vh;
    overflow-y: auto;
    padding-right: 2px;
  }
  .sync-match-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface-alt);
    cursor: pointer;
  }
  .sync-match-row input[type='checkbox'] {
    width: 18px;
    height: 18px;
    flex: 0 0 18px;
    margin: 0;
    accent-color: var(--accent);
    cursor: pointer;
  }
  .sync-match-row.unmatched {
    opacity: 0.6;
    cursor: default;
  }
  .sync-match-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .sync-match-line {
    display: flex;
    align-items: baseline;
    gap: 6px;
    font-size: 0.84rem;
    min-width: 0;
  }
  .sync-match-line.current {
    color: var(--text-secondary);
  }
  .sync-match-line.proposed.changed {
    color: var(--text-primary);
    font-weight: 600;
  }
  .sync-match-line.unmatched-label {
    font-size: 0.78rem;
    color: var(--text-secondary);
    font-style: italic;
  }
  .sync-pos {
    font-size: 0.76rem;
    color: var(--text-secondary);
    flex-shrink: 0;
  }
  .sync-title {
    overflow-wrap: anywhere;
  }
  .sync-match-right {
    flex-shrink: 0;
  }
  .sync-score {
    font-size: 0.74rem;
    font-weight: 600;
    padding: 2px 7px;
    border-radius: 9999px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .sync-score.unchanged {
    background: transparent;
    color: var(--text-secondary);
  }
</style>

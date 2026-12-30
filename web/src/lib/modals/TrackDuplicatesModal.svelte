<script lang="ts">
  import {
    artUrl,
    formatDuration,
    type DuplicateGroupDto,
    type DuplicateMemberDto,
  } from '../api';
  import Icon from '../Icon.svelte';
  import ModalShell from './ModalShell.svelte';

  let {
    trackTitle,
    groups,
    loading,
    busyKey,
    currentTrackId,
    isPlaying,
    onTogglePreview,
    onOpenArtist,
    onOpenAlbum,
    onKeep,
    onRestore,
    onDuplicate,
    onClose,
  }: {
    trackTitle: string;
    groups: DuplicateGroupDto[];
    loading: boolean;
    busyKey: string | null;
    currentTrackId: number | null;
    isPlaying: boolean;
    onTogglePreview: (m: DuplicateMemberDto, groupMemberIds: number[]) => void;
    onOpenArtist: (artistId: number) => void;
    onOpenAlbum: (albumId: number) => void;
    onKeep: (groupId: number, trackId: number, excludeTrackIds: number[]) => void;
    onRestore: (groupId: number, trackId: number) => void;
    onDuplicate: (groupId: number, trackId: number) => void;
    onClose: () => void;
  } = $props();

  // Purely ephemeral per-modal exclusion state (never persisted anywhere)
  let excludedByGroup = $state<Record<number, number[]>>({});

  function isExcluded(groupId: number, trackId: number): boolean {
    return (excludedByGroup[groupId] ?? []).includes(trackId);
  }

  function excludeTrack(groupId: number, trackId: number) {
    const cur = excludedByGroup[groupId] ?? [];
    if (cur.includes(trackId)) return;
    excludedByGroup = { ...excludedByGroup, [groupId]: [...cur, trackId] };
  }

  function includeTrack(groupId: number, trackId: number) {
    const cur = excludedByGroup[groupId] ?? [];
    excludedByGroup = {
      ...excludedByGroup,
      [groupId]: cur.filter((id) => id !== trackId),
    };
  }
</script>

<ModalShell
  title={`Duplicates — ${trackTitle}`}
  wide={true}
  isDirty={Boolean(busyKey)}
  disableClose={Boolean(busyKey)}
  {onClose}
>
  {#if loading}
    <p class="modal-desc">Loading duplicate copies…</p>
  {:else if !groups.length}
    <p class="modal-desc">No duplicate groups found for this track.</p>
  {:else}
    {#each groups as grp (grp.id)}
      {@const isCleared = grp.status === 'pruned' || grp.status === 'dismissed'}
      {@const groupIds = grp.members.map((x) => x.track_id)}
      {@const excludedIds = excludedByGroup[grp.id] ?? []}
      {@const visibleMembers = grp.members.filter((x) => !isExcluded(grp.id, x.track_id))}
      {@const excludedMembers = grp.members.filter((x) => isExcluded(grp.id, x.track_id))}
      {@const activeCount = visibleMembers.filter((x) => !x.is_placeholder).length}
      <div class="dup-modal-group">
        <div class="dup-modal-group-head">
          <span class="dup-modal-group-title">
            Group #{grp.id} · {isCleared ? `Cleared (${grp.status})` : `${(grp.similarity_score * 100).toFixed(0)}% match`}
          </span>
        </div>
        {#each visibleMembers as m (m.track_id)}
          {@const isThisPlaying = currentTrackId === m.track_id && isPlaying}
          {@const qualityDetail = m.bitrate_kbps
            ? `${m.bitrate_kbps} kbps`
            : m.sample_rate && m.bit_depth
              ? `${(m.sample_rate / 1000).toFixed(1)}kHz/${m.bit_depth}b`
              : '—'}
          <div class="dup-modal-row" class:placeholder={m.is_placeholder}>
            <div class="art thumb">
              {#if m.art_id}
                <img src={artUrl(m.art_id, 'tiny')} alt="" loading="lazy" />
              {:else}
                <div class="art-ph"><Icon name="music" size={20} /></div>
              {/if}
            </div>
            <button
              type="button"
              class="circle-btn sm dup-play-btn"
              class:active={isThisPlaying}
              aria-label={isThisPlaying ? `Pause ${m.title}` : `Play ${m.title}`}
              title={isThisPlaying
                ? 'Pause'
                : m.is_placeholder && m.trash_exists
                  ? 'Play trashed original (matches current position)'
                  : 'Play (matches current position)'}
              onclick={() => onTogglePreview(m, groupIds)}
            >
              <Icon name={isThisPlaying ? 'pause' : 'play'} size={14} />
            </button>
            <div class="dup-member-info">
              <div class="dup-member-title">
                <strong>{m.title}</strong>
                {#if m.is_placeholder}
                  <span class="dup-link-tag">Link</span>
                {/if}
              </div>
              <div class="row-sub dup-member-path">
                {#if m.artist_id != null}
                  <a
                    class="artist-link"
                    href={`/artists/${m.artist_id}`}
                    onclick={(e) => {
                      e.preventDefault();
                      e.stopPropagation();
                      onOpenArtist(m.artist_id!);
                    }}
                  >{m.artist}</a>
                {:else}
                  {m.artist}
                {/if}
                ·
                {#if m.album_id != null}
                  <a
                    class="artist-link"
                    href={`/albums/${m.album_id}`}
                    onclick={(e) => {
                      e.preventDefault();
                      e.stopPropagation();
                      onOpenAlbum(m.album_id!);
                    }}
                  >{m.album}</a>
                {:else}
                  {m.album}
                {/if}
              </div>
              <div class="row-sub tabular dup-member-path">
                {m.codec.toUpperCase()} · {qualityDetail} · {formatDuration(m.duration_ms)} · Tier {m.quality_tier} · Meta {m.metadata_score}
              </div>
              <div class="row-sub dup-member-path">{m.media_folder_id}/{m.relative_path}</div>
            </div>
            <div class="dup-modal-action">
              {#if m.is_placeholder}
                {#if m.trash_exists}
                  <button
                    type="button"
                    class="pill-btn sm"
                    disabled={Boolean(busyKey)}
                    onclick={() => onRestore(grp.id, m.track_id)}
                  >
                    {busyKey === `restore-${grp.id}-${m.track_id}` ? 'Restoring…' : 'Restore'}
                  </button>
                {:else}
                  <button
                    type="button"
                    class="pill-btn sm"
                    disabled={Boolean(busyKey)}
                    onclick={() => onDuplicate(grp.id, m.track_id)}
                  >
                    {busyKey === `dup-${grp.id}-${m.track_id}` ? 'Copying…' : 'Duplicate'}
                  </button>
                {/if}
              {:else if activeCount > 1}
                <button
                  type="button"
                  class="pill-btn sm"
                  disabled={Boolean(busyKey)}
                  title="Temporarily exclude this track from the current prune (not saved)"
                  onclick={() => excludeTrack(grp.id, m.track_id)}
                >
                  Exclude
                </button>
                <button
                  type="button"
                  class="pill-btn primary sm"
                  disabled={Boolean(busyKey)}
                  onclick={() => onKeep(grp.id, m.track_id, excludedIds)}
                >
                  {busyKey === `keep-${grp.id}-${m.track_id}` ? 'Saving…' : 'Keep'}
                </button>
              {:else}
                <span class="dup-status-badge keep">Active</span>
              {/if}
            </div>
          </div>
        {/each}

        {#if excludedMembers.length > 0}
          <div class="dup-excluded-bar">
            <span class="dup-excluded-label">Excluded for now:</span>
            {#each excludedMembers as em (em.track_id)}
              <button
                type="button"
                class="dup-excluded-chip"
                title="Click to include back in this duplicate group"
                onclick={() => includeTrack(grp.id, em.track_id)}
              >
                <span>{em.title} ({em.album})</span>
                <span class="dup-excluded-undo">↩</span>
              </button>
            {/each}
          </div>
        {/if}
      </div>
    {/each}
  {/if}

  <div class="modal-actions">
    <button type="button" class="pill-btn" disabled={Boolean(busyKey)} onclick={onClose}>Close</button>
  </div>
</ModalShell>

<style>
  .dup-modal-group {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .dup-modal-group-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .dup-modal-group-title {
    font-size: 0.78rem;
    font-weight: 600;
    color: var(--text-secondary);
  }
  .dup-modal-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface-alt);
  }
  .dup-modal-row.placeholder {
    opacity: 0.78;
  }
  .art {
    position: relative;
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .art.thumb {
    width: 44px;
    height: 44px;
    border-radius: 8px;
    flex-shrink: 0;
  }
  .art img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    border-radius: inherit;
  }
  .art-ph {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
  }
  .dup-play-btn {
    flex-shrink: 0;
  }
  .dup-member-info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .dup-member-title {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 0.9rem;
  }
  .dup-link-tag {
    font-size: 0.68rem;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 9999px;
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }
  .row-sub {
    font-size: 0.8rem;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .dup-modal-action {
    flex-shrink: 0;
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .dup-status-badge {
    font-size: 0.74rem;
    font-weight: 600;
    padding: 2px 8px;
    border-radius: 9999px;
  }
  .dup-status-badge.keep {
    background: var(--accent-soft);
    color: var(--accent);
  }
  .dup-excluded-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding: 6px 8px;
    border-radius: 8px;
    background: var(--bg-canvas);
    border: 1px dashed var(--border-subtle);
    font-size: 0.78rem;
  }
  .dup-excluded-label {
    color: var(--text-secondary);
    font-weight: 600;
  }
  .dup-excluded-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 8px;
    border-radius: 9999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 0.76rem;
    cursor: pointer;
  }
  .dup-excluded-chip:hover {
    border-color: var(--accent);
    color: var(--accent);
  }
  .dup-excluded-undo {
    font-weight: 700;
  }
</style>

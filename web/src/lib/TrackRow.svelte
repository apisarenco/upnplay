<script lang="ts">
  import { artUrl, formatTech, trackDisplayTitle, type TrackDto } from './api';
  import Icon from './Icon.svelte';

  let {
    track,
    isPlayingTrack = false,
    isPlaying = false,
    compact = false,
    trackNumber = null,
    subLine = null,
    showArtists = false,
    subSuffix = null,
    showTech = true,
    showFavorite = true,
    showCheckbox = true,
    selected = false,
    onPlay,
    onPause = null,
    onToggleFavorite,
    onToggleSelect = null,
    onOpenArtist = null,
    onOpenAlbum = null,
    onOpenMenu,
    onOpenDuplicates = null,
    onRemove = null,
  }: {
    track: TrackDto;
    isPlayingTrack?: boolean;
    isPlaying?: boolean;
    compact?: boolean;
    trackNumber?: number | null;
    subLine?: string | null;
    showArtists?: boolean;
    subSuffix?: string | null;
    showTech?: boolean;
    showFavorite?: boolean;
    showCheckbox?: boolean;
    selected?: boolean;
    onPlay: () => void;
    onPause?: (() => void) | null;
    onToggleFavorite: (e: MouseEvent) => void;
    onToggleSelect?: ((e?: MouseEvent) => void) | null;
    onOpenArtist?: ((artistId: number) => void) | null;
    onOpenAlbum?: ((albumId: number) => void) | null;
    onOpenMenu: (e: MouseEvent) => void;
    onOpenDuplicates?: ((e: MouseEvent) => void) | null;
    onRemove?: ((e: MouseEvent) => void) | null;
  } = $props();

  const isCurrentlyPlaying = $derived(isPlayingTrack && isPlaying);
  let imgFailed = $state(false);
  let longPressTimer: number | null = null;
  let longPressTriggered = false;
  let pressStartX = 0;
  let pressStartY = 0;
  let lastPointerType = 'mouse';

  $effect(() => {
    const _id = track.art_id;
    imgFailed = false;
  });

  function isTouchInteraction(): boolean {
    if (lastPointerType === 'touch' || lastPointerType === 'pen') return true;
    return typeof window !== 'undefined' && window.matchMedia('(pointer: coarse)').matches;
  }

  function clearLongPress() {
    if (longPressTimer !== null) {
      window.clearTimeout(longPressTimer);
      longPressTimer = null;
    }
  }

  function handleRowPointerDown(e: PointerEvent) {
    lastPointerType = e.pointerType || 'mouse';
    longPressTriggered = false;
    if (e.pointerType !== 'touch' || !onToggleSelect) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest('button, a, input')) return;
    pressStartX = e.clientX;
    pressStartY = e.clientY;
    clearLongPress();
    longPressTimer = window.setTimeout(() => {
      longPressTimer = null;
      longPressTriggered = true;
      onToggleSelect?.();
    }, 450);
  }

  function handleRowPointerMove(e: PointerEvent) {
    if (longPressTimer === null) return;
    if (Math.abs(e.clientX - pressStartX) > 8 || Math.abs(e.clientY - pressStartY) > 8) {
      clearLongPress();
    }
  }

  function handleRowClick(e: MouseEvent) {
    if (longPressTriggered) {
      longPressTriggered = false;
      return;
    }
    const target = e.target as HTMLElement | null;
    if (target?.closest('button, a, input')) return;

    if (isTouchInteraction()) {
      // Mobile: one-tap plays/pauses; if already in multi-select mode, tap toggles selection
      if (showCheckbox && onToggleSelect) {
        onToggleSelect(e);
      } else if (isPlayingTrack && onPause) {
        onPause();
      } else {
        onPlay();
      }
      return;
    }

    // Desktop: click selects (with Shift+Click range support)
    if (onToggleSelect) {
      if (e.shiftKey) {
        window.getSelection()?.removeAllRanges();
      }
      onToggleSelect(e);
    } else {
      onPlay();
    }
  }

  function handleRowDblClick(e: MouseEvent) {
    if (isTouchInteraction()) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest('button, a, input')) return;
    onPlay();
  }
</script>

<div
  class="row"
  class:compact
  class:playing={isPlayingTrack}
  class:selected
  onpointerdown={handleRowPointerDown}
  onpointermove={handleRowPointerMove}
  onpointerup={clearLongPress}
  onpointercancel={clearLongPress}
  onclick={handleRowClick}
  ondblclick={handleRowDblClick}
  oncontextmenu={(e) => {
    e.preventDefault();
    onOpenMenu(e);
  }}
>
  {#if trackNumber !== null}
    <button
      type="button"
      class="track-num-btn tabular"
      class:is-playing={isCurrentlyPlaying}
      aria-label={isCurrentlyPlaying ? `Pause ${trackDisplayTitle(track)}` : `Play ${trackDisplayTitle(track)}`}
      title={isCurrentlyPlaying ? 'Pause' : 'Play'}
      onclick={(e) => {
        e.stopPropagation();
        if (isPlayingTrack && onPause) onPause();
        else onPlay();
      }}
    >
      {#if isCurrentlyPlaying}
        <span class="tn-pause"><Icon name="pause" size={14} filled={true} /></span>
      {:else}
        <span class="tn-label">{trackNumber}</span>
        <span class="tn-play"><Icon name="play" size={14} filled={true} /></span>
      {/if}
    </button>
  {:else}
    <div class="art thumb">
      {#if track.art_id && !imgFailed}
        <img src={artUrl(track.art_id, 'tiny')} alt="" loading="lazy" onerror={() => (imgFailed = true)} />
      {:else}
        <div class="art-ph"><Icon name="music" size={20} /></div>
      {/if}
      <button
        type="button"
        class="thumb-play-overlay"
        class:always-visible={isCurrentlyPlaying}
        aria-label={isCurrentlyPlaying ? `Pause ${trackDisplayTitle(track)}` : `Play ${trackDisplayTitle(track)}`}
        title={isCurrentlyPlaying ? 'Pause' : 'Play'}
        onclick={(e) => {
          e.stopPropagation();
          if (isPlayingTrack && onPause) onPause();
          else onPlay();
        }}
      >
        <Icon name={isCurrentlyPlaying ? 'pause' : 'play'} size={16} filled={true} />
      </button>
    </div>
  {/if}

  <div class="row-meta">
    <div class="row-title">
      <span class="playing-title-wrap">
        {#if isPlayingTrack && isPlaying}
          <span class="eq-bars-bg">
            {#each [1, 2, 3, 4, 5, 6] as _}<span class="eq-bar"></span>{/each}
          </span>
        {/if}
        <span class="title-text">{trackDisplayTitle(track)}</span>
      </span>
      {#if track.has_duplicates || track.has_cleared_duplicates}
        {@const isCleared = !track.has_duplicates && track.has_cleared_duplicates}
        {#if onOpenDuplicates}
          <button
            type="button"
            class="dup-badge clickable"
            class:cleared={isCleared}
            aria-label={isCleared ? 'View cleared duplicates' : 'Manage duplicates'}
            title={isCleared ? 'Duplicate cleared — click to review or restore' : 'Duplicate detected — click to manage'}
            onclick={(e) => {
              e.stopPropagation();
              onOpenDuplicates(e);
            }}
          >
            <Icon name="copy" size={12} />
          </button>
        {:else}
          <span
            class="dup-badge"
            class:cleared={isCleared}
            title={isCleared ? 'Duplicate cleared' : 'Duplicate detected'}
          >
            <Icon name="copy" size={12} />
          </span>
        {/if}
      {/if}
    </div>
    {#if showArtists}
      <div class="row-sub">
        {#if onOpenArtist && track.artist_id != null}
          <a
            class="row-artist-link"
            href={`/artists/${track.artist_id}`}
            onclick={(e) => {
              e.preventDefault();
              e.stopPropagation();
              onOpenArtist(track.artist_id!);
            }}
          >{track.artist_name}</a>
        {:else}
          {track.artist_name}
        {/if}
        {#each track.additional_artists ?? [] as extra (extra.id)}
          <span>, </span>
          {#if onOpenArtist}
            <a
              class="row-artist-link"
              href={`/artists/${extra.id}`}
              onclick={(e) => {
                e.preventDefault();
                e.stopPropagation();
                onOpenArtist(extra.id);
              }}
            >{extra.name}</a>
          {:else}
            {extra.name}
          {/if}
        {/each}
        {#if subSuffix}
          <span> | </span>
          {#if onOpenAlbum && track.album_id != null && (subSuffix === track.album_title || subSuffix.startsWith(`${track.album_title} | `))}
            <a
              class="row-artist-link"
              href={`/albums/${track.album_id}`}
              onclick={(e) => {
                e.preventDefault();
                e.stopPropagation();
                onOpenAlbum(track.album_id!);
              }}
            >{track.album_title}</a>{#if subSuffix.length > track.album_title.length}<span>{subSuffix.slice(track.album_title.length)}</span>{/if}
          {:else}
            <span>{subSuffix}</span>
          {/if}
        {/if}
      </div>
    {:else if subLine}
      <div class="row-sub">
        {#if onOpenAlbum && track.album_id != null && subLine === track.album_title}
          <a
            class="row-artist-link"
            href={`/albums/${track.album_id}`}
            onclick={(e) => {
              e.preventDefault();
              e.stopPropagation();
              onOpenAlbum(track.album_id!);
            }}
          >{subLine}</a>
        {:else}
          {subLine}
        {/if}
      </div>
    {/if}
    {#if showTech}
      <div class="row-sub tabular">{formatTech(track)}</div>
    {/if}
  </div>

  <div class="row-actions">
    {#if showFavorite}
      <button
        class="circle-btn sm fav-btn"
        class:favorited={track.is_favorite}
        aria-label={track.is_favorite ? 'Remove from favorites' : 'Add to favorites'}
        title={track.is_favorite ? 'Remove from favorites' : 'Add to favorites'}
        onclick={(e) => {
          e.stopPropagation();
          onToggleFavorite(e);
        }}
      >
        <Icon name="heart" size={15} filled={track.is_favorite} />
      </button>
    {/if}
    {#if onToggleSelect && showCheckbox}
      <input
        type="checkbox"
        class="track-select-cb"
        checked={selected}
        aria-label={`Select ${trackDisplayTitle(track)}`}
        title={selected ? 'Deselect track' : 'Select track'}
        onclick={(e) => e.stopPropagation()}
        onchange={() => onToggleSelect?.()}
      />
    {/if}
    <button
      class="circle-btn sm"
      aria-label="Track options"
      title="More options"
      onclick={onOpenMenu}
    >
      <Icon name="more" size={16} />
    </button>
    {#if onRemove}
      <button
        class="circle-btn sm"
        aria-label="Remove from playlist"
        title="Remove from playlist"
        onclick={(e) => {
          e.stopPropagation();
          onRemove(e);
        }}
      >
        <Icon name="close" size={15} />
      </button>
    {/if}
  </div>
</div>

<style>
  .row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 10px;
    border-radius: 12px;
    cursor: pointer;
    -webkit-tap-highlight-color: transparent;
    transition: background-color 150ms ease;
  }
  .row:hover {
    background: var(--bg-hover);
  }
  .row.playing {
    background: var(--accent-soft);
    box-shadow: inset 3px 0 0 var(--accent);
  }
  .row.playing .title-text {
    color: var(--accent);
  }
  .row.selected:not(.playing) {
    background: var(--bg-hover);
  }
  .art {
    position: relative;
    background: var(--bg-surface-alt);
    border: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .art.thumb {
    width: 50px;
    height: 50px;
    border-radius: 10px;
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
  .track-num-btn {
    width: 28px;
    height: 28px;
    padding: 0;
    border: none;
    border-radius: 50%;
    background: transparent;
    color: var(--text-secondary);
    font-weight: 600;
    font-size: 0.9rem;
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background-color 140ms ease, color 140ms ease;
  }
  .track-num-btn:hover {
    background: var(--accent-soft);
    color: var(--accent);
  }
  .track-num-btn .tn-play {
    display: none;
  }
  .row:hover .track-num-btn:not(.is-playing) .tn-label,
  .track-num-btn:focus-visible .tn-label {
    display: none;
  }
  .row:hover .track-num-btn:not(.is-playing) .tn-play,
  .track-num-btn:focus-visible .tn-play {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--accent);
  }
  .track-num-btn.is-playing {
    color: var(--accent);
  }
  .thumb-play-overlay {
    position: absolute;
    inset: 0;
    padding: 0;
    border: none;
    border-radius: inherit;
    background: rgba(0, 0, 0, 0.45);
    color: #fff;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    opacity: 0;
    transition: opacity 140ms ease;
  }
  .row:hover .thumb-play-overlay,
  .thumb-play-overlay:focus-visible,
  .thumb-play-overlay.always-visible {
    opacity: 1;
  }
  .row-meta {
    flex: 1;
    min-width: 0;
  }
  .row-title {
    font-size: 1.05rem;
    font-weight: 700;
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .title-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .row-sub {
    font-size: 0.85rem;
    font-weight: 400;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .row-artist-link {
    color: inherit;
    text-decoration: none;
  }
  .row-artist-link:hover {
    color: var(--accent);
    text-decoration: underline;
  }
  .dup-badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 3px 6px;
    border: none;
    border-radius: 9999px;
    background: var(--accent-soft);
    color: var(--accent);
    flex-shrink: 0;
  }
  .dup-badge.cleared {
    background: var(--bg-surface-alt);
    color: var(--text-secondary);
  }
  .dup-badge.clickable {
    cursor: pointer;
    transition: transform 120ms ease, background-color 150ms ease;
  }
  .dup-badge.clickable:hover {
    transform: scale(1.08);
    background: var(--accent);
    color: var(--accent-fg);
  }
  .dup-badge.cleared.clickable:hover {
    background: var(--text-secondary);
    color: var(--bg-canvas);
  }
  .row-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }
  .fav-btn {
    border-color: transparent;
    background: transparent;
    color: var(--text-secondary);
  }
  .fav-btn:hover {
    background: var(--bg-hover);
    border-color: transparent;
    color: #dc2626;
  }
  .fav-btn.favorited {
    color: #dc2626;
  }
</style>

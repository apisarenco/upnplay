<script lang="ts">
  import { fly } from 'svelte/transition';
  import Icon from './Icon.svelte';
  import {
    artUrl,
    formatDuration,
    type MediaRenderer,
    type TrackDto,
  } from './api';

  let {
    track,
    isPlaying = false,
    displayedTime = 0,
    effectiveDuration = 0,
    volume = 85,
    upnpEnabled = false,
    renderers = [],
    activeRendererId = null,
    showCastPicker = false,
    showQueueDrawer = false,
    onTogglePlayPause,
    onPrev,
    onNext,
    onSeek,
    onVolume,
    onOpenAlbum,
    onOpenArtist,
    onToggleCastPicker,
    onSelectRenderer,
    onToggleQueueDrawer,
  }: {
    track: TrackDto;
    isPlaying?: boolean;
    displayedTime?: number;
    effectiveDuration?: number;
    volume?: number;
    upnpEnabled?: boolean;
    renderers?: MediaRenderer[];
    activeRendererId?: string | null;
    showCastPicker?: boolean;
    showQueueDrawer?: boolean;
    onTogglePlayPause: () => void;
    onPrev: () => void;
    onNext: () => void;
    onSeek: (targetSeconds: number) => void;
    onVolume: (e: Event) => void;
    onOpenAlbum: (albumId: number) => void;
    onOpenArtist: (artistId: number) => void;
    onToggleCastPicker: () => void;
    onSelectRenderer: (renderer: MediaRenderer | null) => void;
    onToggleQueueDrawer: () => void;
  } = $props();

  let playerBarEl: HTMLElement | undefined = $state();
  let isSeeking = $state(false);
  let seekPreviewTime = $state(0);

  const shownTime = $derived(isSeeking ? seekPreviewTime : displayedTime);
  const progressPct = $derived(
    effectiveDuration > 0
      ? Math.min(100, Math.max(0, (shownTime / effectiveDuration) * 100))
      : 0,
  );

  function seekTimeFromPointer(clientX: number): number {
    if (!playerBarEl || effectiveDuration <= 0) return 0;
    const rect = playerBarEl.getBoundingClientRect();
    const ratio = Math.min(1, Math.max(0, (clientX - rect.left) / rect.width));
    return ratio * effectiveDuration;
  }

  function onPointerDown(e: PointerEvent) {
    if (e.button !== 0 || effectiveDuration <= 0) return;
    const el = e.target as HTMLElement | null;
    if (el?.closest('button, a, input, .player-vol-wrap, .popover, .menu-anchor')) return;
    isSeeking = true;
    seekPreviewTime = seekTimeFromPointer(e.clientX);
    playerBarEl?.setPointerCapture(e.pointerId);
  }

  function onPointerMove(e: PointerEvent) {
    if (!isSeeking) return;
    seekPreviewTime = seekTimeFromPointer(e.clientX);
  }

  function onPointerUp(e: PointerEvent) {
    if (!isSeeking) return;
    const target = seekTimeFromPointer(e.clientX);
    isSeeking = false;
    if (playerBarEl?.hasPointerCapture(e.pointerId)) {
      playerBarEl.releasePointerCapture(e.pointerId);
    }
    onSeek(target);
  }

  function onPointerCancel() {
    isSeeking = false;
  }
</script>

<footer
  class="player-bar"
  class:seeking={isSeeking}
  bind:this={playerBarEl}
  onpointerdown={onPointerDown}
  onpointermove={onPointerMove}
  onpointerup={onPointerUp}
  onpointercancel={onPointerCancel}
  transition:fly={{ y: 40, duration: 220 }}
>
  <div class="player-progress-bg" style={`width: ${progressPct}%`} aria-hidden="true"></div>

  <div class="player-info">
    {#if track.album_id != null}
      <a
        class="art thumb player-art-link"
        href={`/albums/${track.album_id}`}
        aria-label={`Open album ${track.album_title}`}
        title={track.album_title}
        onclick={(e) => {
          e.preventDefault();
          e.stopPropagation();
          onOpenAlbum(track.album_id!);
        }}
      >
        {#if track.art_id}
          <img src={artUrl(track.art_id, 'tiny')} alt="" />
        {:else}
          <div class="art-ph"><Icon name="music" size={24} /></div>
        {/if}
      </a>
    {:else}
      <div class="art thumb">
        {#if track.art_id}
          <img src={artUrl(track.art_id, 'tiny')} alt="" />
        {:else}
          <div class="art-ph"><Icon name="music" size={24} /></div>
        {/if}
      </div>
    {/if}

    <div class="row-meta">
      <div class="player-title-row">
        <span class="player-title">{track.title}</span>
        <span class="player-timer tabular">
          {formatDuration(shownTime * 1000)} / {formatDuration(effectiveDuration * 1000)}
        </span>
      </div>
      <div class="row-sub player-sub">
        {#if track.artist_id != null}
          <a
            class="player-meta-link"
            href={`/artists/${track.artist_id}`}
            onclick={(e) => {
              e.preventDefault();
              e.stopPropagation();
              onOpenArtist(track.artist_id!);
            }}
          >{track.artist_name}</a>
        {:else}
          <span>{track.artist_name}</span>
        {/if}
        {#each track.additional_artists ?? [] as extra (extra.id)}
          <span class="player-sub-sep">, </span>
          <a
            class="player-meta-link"
            href={`/artists/${extra.id}`}
            onclick={(e) => {
              e.preventDefault();
              e.stopPropagation();
              onOpenArtist(extra.id);
            }}
          >{extra.name}</a>
        {/each}
        {#if track.album_title}
          <span class="player-sub-sep"> · </span>
          {#if track.album_id != null}
            <a
              class="player-meta-link"
              href={`/albums/${track.album_id}`}
              onclick={(e) => {
                e.preventDefault();
                e.stopPropagation();
                onOpenAlbum(track.album_id!);
              }}
            >{track.album_title}</a>
          {:else}
            <span>{track.album_title}</span>
          {/if}
        {/if}
      </div>
    </div>
  </div>

  <div class="player-controls">
    <button class="circle-btn sm" aria-label="Previous" onclick={onPrev}>
      <Icon name="prev" size={15} />
    </button>
    <button class="circle-btn primary" aria-label={isPlaying ? 'Pause' : 'Play'} onclick={onTogglePlayPause}>
      <Icon name={isPlaying ? 'pause' : 'play'} size={18} />
    </button>
    <button class="circle-btn sm" aria-label="Next" onclick={onNext}>
      <Icon name="next" size={15} />
    </button>
  </div>

  <div class="player-extra">
    <div class="player-vol-wrap">
      <Icon name="volume" size={14} />
      <input
        class="player-vol"
        type="range"
        min="0"
        max="100"
        value={volume}
        aria-label="Volume"
        oninput={onVolume}
      />
    </div>
    <div class="player-extra-btns">
      {#if upnpEnabled}
        <div class="menu-anchor">
          <button
            class="circle-btn sm"
            class:active={activeRendererId !== null}
            aria-label="Cast"
            title={activeRendererId
              ? (renderers.find((r) => r.id === activeRendererId)?.friendly_name ?? 'Casting')
              : 'Cast to UPnP Renderer'}
            onclick={(e) => {
              e.stopPropagation();
              onToggleCastPicker();
            }}
          >
            <Icon name="cast" size={15} />
          </button>
          {#if showCastPicker}
            <div class="popover up" onclick={(e) => e.stopPropagation()}>
              <div class="popover-label">Playback Target</div>
              <button
                class:active={activeRendererId === null}
                onclick={() => onSelectRenderer(null)}
              >
                This Browser
              </button>
              {#each renderers as r}
                <button
                  class:active={activeRendererId === r.id}
                  onclick={() => onSelectRenderer(r)}
                >
                  {r.friendly_name}
                </button>
              {/each}
            </div>
          {/if}
        </div>
      {/if}
      <button
        class="circle-btn sm"
        class:active={showQueueDrawer}
        aria-label="Queue"
        title="Queue"
        onclick={onToggleQueueDrawer}
      >
        <Icon name="queue" size={15} />
      </button>
    </div>
  </div>
</footer>

<style>
  .player-bar {
    position: fixed;
    left: 0;
    right: 0;
    bottom: 0;
    z-index: 60;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
    align-items: center;
    gap: 12px;
    padding: 10px 16px;
    background: var(--bg-surface);
    border-top: 1px solid var(--border-subtle);
    box-shadow: var(--shadow-soft);
    cursor: pointer;
    user-select: none;
    touch-action: none;
    -webkit-tap-highlight-color: transparent;
  }
  .player-bar.seeking {
    cursor: grabbing;
  }
  .player-progress-bg {
    position: absolute;
    left: 0;
    top: 0;
    bottom: 0;
    background: var(--accent-soft);
    pointer-events: none;
    z-index: 0;
    transition: width 120ms linear;
  }
  .player-bar.seeking .player-progress-bg {
    transition: none;
  }
  .player-info,
  .player-controls,
  .player-extra {
    position: relative;
    z-index: 1;
  }
  .player-info {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }
  .art {
    position: relative;
    background: var(--bg-surface-alt);
    border: 1px solid var(--border-subtle);
    overflow: hidden;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }
  .art.thumb {
    width: 50px;
    height: 50px;
    border-radius: 10px;
  }
  .art img {
    position: absolute;
    inset: 0;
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
  .player-art-link {
    cursor: pointer;
    text-decoration: none;
    transition: transform 140ms ease;
  }
  .player-art-link:hover {
    transform: scale(1.04);
  }
  .row-meta {
    min-width: 0;
    flex: 1;
  }
  .player-title-row {
    display: flex;
    align-items: baseline;
    gap: 10px;
    min-width: 0;
  }
  .player-title {
    font-size: 1rem;
    font-weight: 700;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  .player-timer {
    font-size: 0.78rem;
    font-weight: 500;
    color: var(--text-secondary);
    white-space: nowrap;
    flex-shrink: 0;
  }
  .player-sub {
    font-size: 0.82rem;
    font-weight: 300;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .player-meta-link {
    color: inherit;
    text-decoration: none;
  }
  .player-meta-link:hover {
    color: var(--text-primary);
    text-decoration: underline;
  }
  .player-controls {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
  }
  .player-extra {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    justify-content: center;
    gap: 5px;
  }
  .player-vol-wrap {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--text-secondary);
  }
  .player-vol {
    width: 84px;
    height: 4px;
    margin: 0;
    accent-color: var(--accent);
    cursor: pointer;
  }
  .player-extra-btns {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .menu-anchor {
    position: relative;
  }
  .popover {
    position: absolute;
    top: auto;
    right: 0;
    bottom: calc(100% + 10px);
    min-width: 210px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 14px;
    box-shadow: var(--shadow-soft);
    padding: 6px;
    z-index: 80;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .popover button {
    display: flex;
    align-items: center;
    gap: 9px;
    background: none;
    border: none;
    text-align: left;
    padding: 8px 10px;
    border-radius: 9px;
    cursor: pointer;
    font-size: 0.9rem;
  }
  .popover button:hover,
  .popover button.active {
    background: var(--bg-hover);
    color: var(--accent);
  }
  .popover-label {
    font-size: 0.72rem;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-secondary);
    padding: 6px 10px 4px;
  }
  @media (max-width: 680px) {
    .player-bar {
      grid-template-columns: minmax(0, 1fr) auto;
      grid-template-rows: auto auto;
      row-gap: 8px;
      column-gap: 10px;
      padding: 10px 12px calc(10px + env(safe-area-inset-bottom, 0px));
    }
    .player-controls {
      grid-column: 1 / -1;
      grid-row: 1;
      justify-content: center;
    }
    .player-info {
      grid-column: 1;
      grid-row: 2;
    }
    .player-extra {
      grid-column: 2;
      grid-row: 2;
      display: flex;
      justify-content: flex-end;
    }
    .player-vol-wrap {
      display: none;
    }
  }
</style>

<script lang="ts">
  import { fly } from 'svelte/transition';
  import Icon from './Icon.svelte';
  import {
    artUrl,
    formatDuration,
    type MediaRenderer,
    trackDisplayTitle,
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
    track: TrackDto | null;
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

  let scrubberEl: HTMLElement | undefined = $state();
  let isSeeking = $state(false);
  let seekPreviewTime = $state(0);
  let showRemaining = $state(true);

  const activeRendererName = $derived(
    activeRendererId
      ? (renderers.find((r) => r.id === activeRendererId)?.friendly_name ?? 'Cast device')
      : null,
  );
  const shownTime = $derived(isSeeking ? seekPreviewTime : displayedTime);
  const remainingTime = $derived(Math.max(0, effectiveDuration - shownTime));
  const progressPct = $derived(
    effectiveDuration > 0
      ? Math.min(100, Math.max(0, (shownTime / effectiveDuration) * 100))
      : 0,
  );

  function seekTimeFromPointer(clientX: number): number {
    if (!scrubberEl || effectiveDuration <= 0) return 0;
    const rect = scrubberEl.getBoundingClientRect();
    const ratio = Math.min(1, Math.max(0, (clientX - rect.left) / rect.width));
    return ratio * effectiveDuration;
  }

  function onScrubDown(e: PointerEvent) {
    if (e.button !== 0 || effectiveDuration <= 0) return;
    e.stopPropagation();
    isSeeking = true;
    seekPreviewTime = seekTimeFromPointer(e.clientX);
    scrubberEl?.setPointerCapture(e.pointerId);
  }

  function onScrubMove(e: PointerEvent) {
    if (!isSeeking) return;
    seekPreviewTime = seekTimeFromPointer(e.clientX);
  }

  function onScrubUp(e: PointerEvent) {
    if (!isSeeking) return;
    const target = seekTimeFromPointer(e.clientX);
    isSeeking = false;
    if (scrubberEl?.hasPointerCapture(e.pointerId)) {
      scrubberEl.releasePointerCapture(e.pointerId);
    }
    onSeek(target);
  }

  function onScrubCancel() {
    isSeeking = false;
  }
</script>

<footer
  class="player-bar"
  class:seeking={isSeeking}
  transition:fly={{ y: 40, duration: 220 }}
>
  <!-- Dedicated top interactive seek bar -->
  <div
    class="scrubber"
    role="slider"
    tabindex="0"
    aria-label="Seek playback position"
    aria-valuemin={0}
    aria-valuemax={Math.round(effectiveDuration)}
    aria-valuenow={Math.round(shownTime)}
    bind:this={scrubberEl}
    onpointerdown={onScrubDown}
    onpointermove={onScrubMove}
    onpointerup={onScrubUp}
    onpointercancel={onScrubCancel}
  >
    <div class="scrubber-track">
      <div class="scrubber-fill" style={`width: ${progressPct}%`}></div>
      <div class="scrubber-thumb" style={`left: ${progressPct}%`}></div>
    </div>
  </div>

  <!-- Mobile compact time row directly under the scrubber -->
  <div class="mobile-time-row tabular">
    <span>{formatDuration(shownTime * 1000)}</span>
    <button
      type="button"
      class="time-toggle-btn tabular"
      title={showRemaining ? 'Showing time left — click for total duration' : 'Showing total duration — click for time left'}
      onclick={() => (showRemaining = !showRemaining)}
    >
      {showRemaining ? `-${formatDuration(remainingTime * 1000)}` : formatDuration(effectiveDuration * 1000)}
    </button>
  </div>

  <div class="player-info">
    {#if track}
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
            <div class="art-ph"><Icon name="music" size={22} /></div>
          {/if}
        </a>
      {:else}
        <div class="art thumb">
          {#if track.art_id}
            <img src={artUrl(track.art_id, 'tiny')} alt="" />
          {:else}
            <div class="art-ph"><Icon name="music" size={22} /></div>
          {/if}
        </div>
      {/if}

      <div class="row-meta">
        <div class="player-title-row">
          <span class="player-title">{trackDisplayTitle(track)}</span>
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
    {:else}
      <div class="art thumb">
        <div class="art-ph"><Icon name="music" size={22} /></div>
      </div>
      <div class="row-meta">
        <div class="player-title-row">
          <span class="player-title idle">Not playing</span>
        </div>
        <div class="row-sub player-sub">
          {activeRendererName ? `Connected to ${activeRendererName}` : 'Ready to play'}
        </div>
      </div>
    {/if}
  </div>

  <div class="player-center">
    <div class="player-controls">
      <button type="button" class="circle-btn sm" aria-label="Previous" disabled={!track} onclick={onPrev}>
        <Icon name="prev" size={15} />
      </button>
      <button type="button" class="circle-btn primary" aria-label={isPlaying ? 'Pause' : 'Play'} disabled={!track} onclick={onTogglePlayPause}>
        <Icon name={isPlaying ? 'pause' : 'play'} size={18} />
      </button>
      <button type="button" class="circle-btn sm" aria-label="Next" disabled={!track} onclick={onNext}>
        <Icon name="next" size={15} />
      </button>
    </div>
    <div class="desktop-time-row tabular">
      <span>{formatDuration(shownTime * 1000)}</span>
      <span class="time-sep">/</span>
      <button
        type="button"
        class="time-toggle-btn tabular"
        title={showRemaining ? 'Showing time left — click for total duration' : 'Showing total duration — click for time left'}
        onclick={() => (showRemaining = !showRemaining)}
      >
        {showRemaining ? `-${formatDuration(remainingTime * 1000)}` : formatDuration(effectiveDuration * 1000)}
      </button>
    </div>
  </div>

  <div class="player-right">
    <div class="player-cast-slot">
      {#if upnpEnabled}
        <div class="menu-anchor">
          <button
            type="button"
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
            <Icon name="cast" size={16} />
          </button>
          {#if showCastPicker}
            <div class="popover up cast-popover" onclick={(e) => e.stopPropagation()}>
              <div class="popover-label">Playback Target</div>
              <button
                type="button"
                class:active={activeRendererId === null}
                onclick={() => onSelectRenderer(null)}
              >
                This Browser
              </button>
              {#each renderers as r}
                <button
                  type="button"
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
      <button
        type="button"
        class="circle-btn sm"
        class:active={showQueueDrawer}
        aria-label="Queue"
        title="Queue"
        onclick={onToggleQueueDrawer}
      >
        <Icon name="queue" size={16} />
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
    padding: 12px 16px 10px;
    background: var(--bg-surface);
    border-top: 1px solid var(--border-subtle);
    box-shadow: var(--shadow-soft);
    user-select: none;
    -webkit-tap-highlight-color: transparent;
  }

  /* Dedicated interactive top seek bar */
  .scrubber {
    position: absolute;
    left: 0;
    right: 0;
    top: -12px;
    height: 24px;
    display: flex;
    align-items: center;
    cursor: pointer;
    touch-action: none;
    z-index: 5;
  }
  .player-bar.seeking .scrubber {
    cursor: grabbing;
  }
  .scrubber-track {
    position: relative;
    width: 100%;
    height: 6px;
    background: var(--border-subtle);
    transition: height 120ms ease;
  }
  .scrubber:hover .scrubber-track,
  .player-bar.seeking .scrubber-track {
    height: 9px;
  }
  .scrubber-fill {
    position: absolute;
    left: 0;
    top: 0;
    bottom: 0;
    background: var(--accent);
    transition: width 120ms linear;
  }
  .player-bar.seeking .scrubber-fill {
    transition: none;
  }
  .scrubber-thumb {
    position: absolute;
    top: 50%;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--accent);
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.35);
    transform: translate(-50%, -50%) scale(0);
    transition: transform 120ms ease;
    pointer-events: none;
  }
  .scrubber:hover .scrubber-thumb,
  .player-bar.seeking .scrubber-thumb {
    transform: translate(-50%, -50%) scale(1);
  }

  .mobile-time-row {
    display: none;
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
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .art.thumb {
    width: 46px;
    height: 46px;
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
  .player-art-link {
    cursor: pointer;
    text-decoration: none;
    transition: transform 140ms ease;
  }
  .player-art-link:hover {
    transform: scale(1.04);
  }
  .row-meta {
    flex: 1;
    min-width: 0;
  }
  .player-title-row {
    display: flex;
    align-items: baseline;
    gap: 8px;
    min-width: 0;
  }
  .player-title {
    font-weight: 700;
    font-size: 0.94rem;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .row-sub {
    font-size: 0.84rem;
    font-weight: 400;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .player-sub {
    min-width: 0;
  }
  .player-meta-link {
    color: inherit;
    text-decoration: none;
  }
  .player-meta-link:hover {
    color: var(--text-primary);
    text-decoration: underline;
  }
  .player-sub-sep {
    opacity: 0.7;
  }

  .player-center {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
  }
  .player-controls {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .desktop-time-row {
    display: flex;
    align-items: center;
    gap: 4px;
    font-size: 0.72rem;
    color: var(--text-secondary);
  }
  .time-sep {
    opacity: 0.6;
  }
  .time-toggle-btn {
    background: none;
    border: none;
    padding: 0;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  .time-toggle-btn:hover {
    color: var(--text-primary);
  }

  .player-right {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
    min-width: 0;
  }
  .player-cast-slot {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    order: 2;
  }
  .player-extra {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
    order: 1;
  }
  .player-extra > button {
    order: 3;
  }
  .player-vol-wrap {
    display: inline-flex;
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
      grid-template-columns: auto minmax(0, 1fr) auto;
      grid-template-rows: auto auto auto;
      row-gap: 6px;
      column-gap: 10px;
      padding: 8px 14px calc(10px + env(safe-area-inset-bottom, 0px));
    }
    .scrubber-thumb {
      transform: translate(-50%, -50%) scale(0.9);
    }
    .mobile-time-row {
      grid-column: 1 / -1;
      grid-row: 1;
      display: flex;
      justify-content: space-between;
      align-items: center;
      font-size: 0.72rem;
      color: var(--text-secondary);
      line-height: 1;
    }
    .desktop-time-row {
      display: none;
    }
    .player-info {
      grid-column: 1 / -1;
      grid-row: 2;
    }
    .art.thumb {
      width: 40px;
      height: 40px;
    }
    .player-right {
      display: contents;
    }
    .player-cast-slot {
      grid-column: 1;
      grid-row: 3;
      justify-content: flex-start;
      order: unset;
    }
    .cast-popover {
      left: 0;
      right: auto;
    }
    .player-center {
      grid-column: 2;
      grid-row: 3;
      justify-self: center;
    }
    .player-extra {
      grid-column: 3;
      grid-row: 3;
      justify-content: flex-end;
      order: unset;
    }
    .player-vol-wrap {
      display: none;
    }
  }
</style>

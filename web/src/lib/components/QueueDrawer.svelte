<script lang="ts">
  import { fly } from 'svelte/transition';
  import { formatTrackArtists, trackDisplayTitle, type TrackDto } from '../api';
  import Icon from '../Icon.svelte';

  let {
    queue,
    queueIndex,
    volume,
    onPlayIndex,
    onVolume,
    onClose,
  }: {
    queue: TrackDto[];
    queueIndex: number;
    volume: number;
    onPlayIndex: (idx: number) => void;
    onVolume: (e: Event) => void;
    onClose: () => void;
  } = $props();
</script>

<div class="modal-backdrop" onclick={onClose}>
  <div class="drawer" transition:fly={{ y: 60, duration: 220 }} onclick={(e) => e.stopPropagation()}>
    <div class="section-row">
      <h3>Queue ({queue.length})</h3>
      <div class="vol-wrap">
        <Icon name="volume" size={16} />
        <input type="range" min="0" max="100" value={volume} oninput={onVolume} />
      </div>
      <button class="circle-btn sm" aria-label="Close queue" onclick={onClose}>
        <Icon name="close" size={15} />
      </button>
    </div>
    {#each queue as t, i}
      <div class="row compact" class:playing={i === queueIndex} onclick={() => onPlayIndex(i)}>
        <div class="track-num tabular">{i + 1}</div>
        <div class="row-meta">
          <div class="row-title">{trackDisplayTitle(t)}</div>
          <div class="row-sub">{formatTrackArtists(t)}</div>
        </div>
      </div>
    {/each}
  </div>
</div>

<style>
  .section-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .section-row h3 {
    margin: 0;
    font-size: 1rem;
  }
  .vol-wrap {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 6px 10px;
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
  }
  .track-num {
    width: 28px;
    text-align: center;
    color: var(--text-secondary);
    font-weight: 600;
    flex-shrink: 0;
  }
  .row-meta {
    flex: 1;
    min-width: 0;
  }
  .row-title {
    font-size: 0.96rem;
    font-weight: 700;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .row-sub {
    font-size: 0.82rem;
    font-weight: 400;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>

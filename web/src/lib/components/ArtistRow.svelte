<script lang="ts">
  import { artUrl, type ArtistDto } from '../api';
  import Icon from '../Icon.svelte';

  let {
    artist,
    showMenu = false,
    onOpenArtist,
    onOpenMenu = null,
  }: {
    artist: ArtistDto;
    showMenu?: boolean;
    onOpenArtist: () => void;
    onOpenMenu?: ((e: MouseEvent) => void) | null;
  } = $props();
  let imgFailed = $state(false);
  $effect(() => {
    const _id = artist.art_id;
    imgFailed = false;
  });
</script>

<div
  class="row"
  onclick={onOpenArtist}
  oncontextmenu={(e) => {
    if (!showMenu || !onOpenMenu) return;
    e.preventDefault();
    onOpenMenu(e);
  }}
>
  <div class="art thumb circle">
    {#if artist.art_id && !imgFailed}
      <img src={artUrl(artist.art_id, 'tiny')} alt="" loading="lazy" onerror={() => (imgFailed = true)} />
    {:else}
      <div class="art-ph"><Icon name="artist" size={24} /></div>
    {/if}
  </div>
  <div class="row-meta">
    <div class="row-title">{artist.name}</div>
    <div class="row-sub tabular">{artist.album_count} albums</div>
    <div class="row-sub tabular">{artist.track_count} tracks</div>
  </div>
  {#if showMenu && onOpenMenu}
    <button class="circle-btn sm" aria-label="Artist options" onclick={onOpenMenu}>
      <Icon name="more" size={16} />
    </button>
  {/if}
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
  .art.thumb.circle {
    border-radius: 9999px;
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
  .row-meta {
    flex: 1;
    min-width: 0;
  }
  .row-title {
    font-size: 1.05rem;
    font-weight: 700;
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
</style>

<script lang="ts">
  import { artUrl, type ArtistDto } from '../api';
  import Icon from '../Icon.svelte';

  let {
    artist,
    showCounts = true,
    showMenu = false,
    onOpenArtist,
    onOpenMenu = null,
  }: {
    artist: ArtistDto;
    showCounts?: boolean;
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
  class="tile centered"
  onclick={onOpenArtist}
  oncontextmenu={(e) => {
    if (!showMenu || !onOpenMenu) return;
    e.preventDefault();
    onOpenMenu(e);
  }}
>
  <div class="art-wrap">
    <div class="art circle">
      {#if artist.art_id && !imgFailed}
        <img src={artUrl(artist.art_id)} alt={artist.name} loading="lazy" onerror={() => (imgFailed = true)} />
      {:else}
        <div class="art-ph"><Icon name="artist" size={24} /></div>
      {/if}
    </div>
    {#if showMenu && onOpenMenu}
      <button class="tile-menu-btn" aria-label="Artist options" onclick={onOpenMenu}>
        <Icon name="more" size={16} />
      </button>
    {/if}
  </div>
  <div class="tile-title">{artist.name}</div>
  {#if showCounts}
    <div class="tile-sub tabular">{artist.album_count} albums</div>
    <div class="tile-sub tabular">{artist.track_count} tracks</div>
  {/if}
</div>

<style>
  .tile {
    cursor: pointer;
    display: flex;
    flex-direction: column;
    gap: 5px;
    min-width: 0;
    transition: transform 200ms ease;
    -webkit-tap-highlight-color: transparent;
    user-select: none;
    -webkit-user-select: none;
  }
  .tile:hover {
    transform: translateY(-2px);
  }
  .tile.centered {
    text-align: center;
  }
  .art-wrap {
    position: relative;
    width: 100%;
    aspect-ratio: 1 / 1;
  }
  .art {
    position: relative;
    background: var(--bg-surface-alt);
    border: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
  }
  .art.circle {
    width: 100%;
    height: 100%;
    border-radius: 9999px;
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
  .tile-menu-btn {
    position: absolute;
    top: 4px;
    right: 4px;
    z-index: 1;
    width: 30px;
    height: 30px;
    border-radius: 9999px;
    border: none;
    background: rgba(24, 21, 18, 0.58);
    color: #fff;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    -webkit-tap-highlight-color: transparent;
    user-select: none;
    -webkit-user-select: none;
  }
  .tile-title {
    font-size: 1rem;
    font-weight: 700;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tile-sub {
    font-size: 0.85rem;
    font-weight: 400;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>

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
</script>

<div class="tile centered" onclick={onOpenArtist}>
  <div class="art circle">
    {#if artist.art_id}
      <img src={artUrl(artist.art_id)} alt={artist.name} loading="lazy" />
    {:else}
      <div class="art-ph"><Icon name="artist" size={24} /></div>
    {/if}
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
  .art {
    position: relative;
    background: var(--bg-surface-alt);
    border: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .art.circle {
    width: 100%;
    aspect-ratio: 1;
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
  .tile-menu-btn {
    position: absolute;
    top: 4px;
    right: 4px;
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
    font-size: 0.82rem;
    font-weight: 300;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>

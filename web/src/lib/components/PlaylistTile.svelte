<script lang="ts">
  import { artUrl, formatDuration, type PlaylistDto } from '../api';
  import Icon from '../Icon.svelte';

  let {
    playlist,
    showMenu = false,
    onOpenPlaylist,
    onOpenMenu = null,
  }: {
    playlist: PlaylistDto;
    showMenu?: boolean;
    onOpenPlaylist: () => void;
    onOpenMenu?: ((e: MouseEvent) => void) | null;
  } = $props();
</script>

<div class="tile" onclick={onOpenPlaylist}>
  <div class="art square">
    {#if playlist.art_id}
      <img src={artUrl(playlist.art_id)} alt={playlist.title} loading="lazy" />
    {:else}
      <div class="art-ph"><Icon name="playlist" size={24} /></div>
    {/if}
    {#if showMenu && onOpenMenu}
      <button class="tile-menu-btn" aria-label="Playlist options" onclick={onOpenMenu}>
        <Icon name="more" size={16} />
      </button>
    {/if}
  </div>
  <div class="tile-title">{playlist.title}</div>
  <div class="tile-sub tabular">{playlist.track_count} tracks | {formatDuration(playlist.total_duration_ms)}</div>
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
  .art {
    position: relative;
    background: var(--bg-surface-alt);
    border: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .art.square {
    width: 100%;
    aspect-ratio: 1;
    border-radius: 14px;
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
    top: 8px;
    right: 8px;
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

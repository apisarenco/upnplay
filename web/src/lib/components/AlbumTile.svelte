<script lang="ts">
  import { artUrl, formatAlbumSub, type AlbumDto } from '../api';
  import Icon from '../Icon.svelte';

  let {
    album,
    showArtist = true,
    showMenu = false,
    hideEmptySub = false,
    onOpenAlbum,
    onOpenArtist = null,
    onOpenMenu = null,
  }: {
    album: AlbumDto;
    showArtist?: boolean;
    showMenu?: boolean;
    hideEmptySub?: boolean;
    onOpenAlbum: () => void;
    onOpenArtist?: ((artistId: number) => void) | null;
    onOpenMenu?: ((e: MouseEvent) => void) | null;
  } = $props();

  const sub = $derived(formatAlbumSub(album));
  let imgFailed = $state(false);
  $effect(() => {
    const _id = album.art_id;
    imgFailed = false;
  });
</script>

<div
  class="tile"
  onclick={onOpenAlbum}
  oncontextmenu={(e) => {
    if (!showMenu || !onOpenMenu) return;
    e.preventDefault();
    onOpenMenu(e);
  }}
>
  <div class="art square">
    {#if album.art_id && !imgFailed}
      <img src={artUrl(album.art_id)} alt={album.title} loading="lazy" onerror={() => (imgFailed = true)} />
    {:else}
      <div class="art-ph"><Icon name="music" size={24} /></div>
    {/if}
    <span
      class="tile-count-badge tabular"
      title={`${album.track_count} ${album.track_count === 1 ? 'track' : 'tracks'}`}
    >
      {album.track_count}
    </span>
    {#if showMenu && onOpenMenu}
      <button class="tile-menu-btn" aria-label="Album options" onclick={onOpenMenu}>
        <Icon name="more" size={16} />
      </button>
    {/if}
  </div>
  <div class="tile-title">{album.title}</div>
  {#if showArtist}
    <div class="tile-sub">
      {#if album.artist_id != null && onOpenArtist}
        <a
          class="artist-link"
          href={`/artists/${album.artist_id}`}
          onclick={(e) => {
            e.preventDefault();
            e.stopPropagation();
            onOpenArtist(album.artist_id!);
          }}
        >
          {album.artist_name}
        </a>
      {:else}
        {album.artist_name}
      {/if}
    </div>
  {/if}
  {#if !hideEmptySub || sub}
    <div class="tile-sub tabular">{sub}</div>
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
  .tile-count-badge {
    position: absolute;
    top: 8px;
    left: 8px;
    width: 30px;
    height: 30px;
    border-radius: 9999px;
    background: rgba(24, 21, 18, 0.58);
    color: #fff;
    font-size: 0.78rem;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    pointer-events: none;
    user-select: none;
    -webkit-user-select: none;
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
    font-size: 0.85rem;
    font-weight: 400;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>

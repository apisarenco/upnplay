<script lang="ts">
  import type { PluginActionDef, PluginInfo, UiConfig } from '../api';
  import Icon from '../Icon.svelte';

  let {
    x,
    y,
    kind,
    item,
    uiConfig,
    albumPluginActions,
    bulkPluginActions = [],
    onClose,
    onTrackPlayNext,
    onTrackPlayLast,
    onToggleFavorite,
    onTrackAddToPlaylist,
    onOpenArtist,
    onOpenAlbum,
    onPlaylistShare,
    onOpenArt,
    onOpenLogo = null,
    onTrackInfo = null,
    onAlbumPlayNext,
    onAlbumPlayLast,
    onAlbumAddToPlaylist,
    onMergeAlbums = null,
    onBulkPlayNext = null,
    onBulkPlayLast = null,
    onBulkAddToPlaylist = null,
    onBulkEdit = null,
    onBulkRename = null,
    onBulkPruneTwins = null,
    onRecognizeTracks = null,
    onRunTrackPluginAction = null,
    onEdit,
    onRescan,
    onRescanEncoding,
    onWriteTags,
    onRunAlbumPluginAction,
    onDelete,
  }: {
    x: number;
    y: number;
    kind: 'track' | 'album' | 'artist' | 'playlist' | 'bulk';
    item: any;
    uiConfig: UiConfig | null;
    albumPluginActions: Array<{ plugin: PluginInfo; action: PluginActionDef }>;
    bulkPluginActions?: Array<{ plugin: PluginInfo; action: PluginActionDef }>;
    onClose: () => void;
    onTrackPlayNext: () => void;
    onTrackPlayLast: () => void;
    onToggleFavorite: () => void;
    onTrackAddToPlaylist: () => void;
    onOpenArtist: (artistId: number) => void;
    onOpenAlbum: (albumId: number) => void;
    onPlaylistShare: () => void;
    onOpenArt: () => void;
    onOpenLogo?: (() => void) | null;
    onTrackInfo?: (() => void) | null;
    onAlbumPlayNext: () => void;
    onAlbumPlayLast: () => void;
    onAlbumAddToPlaylist: () => void;
    onMergeAlbums?: (() => void) | null;
    onBulkPlayNext?: (() => void) | null;
    onBulkPlayLast?: (() => void) | null;
    onBulkAddToPlaylist?: (() => void) | null;
    onBulkEdit?: (() => void) | null;
    onBulkRename?: (() => void) | null;
    onBulkPruneTwins?: (() => void) | null;
    onRecognizeTracks?: (() => void) | null;
    onRunTrackPluginAction?: ((plugin: PluginInfo, action: PluginActionDef) => void) | null;
    onEdit: () => void;
    onRescan: () => void;
    onRescanEncoding: () => void;
    onWriteTags: () => void;
    onRunAlbumPluginAction: (plugin: PluginInfo, action: PluginActionDef) => void;
    onDelete: () => void;
  } = $props();
  let menuEl = $state<HTMLDivElement | null>(null);
  let adjustedX = $state(0);
  let adjustedY = $state(0);

  $effect(() => {
    // Re-run whenever anchor coordinates, kind, or item change.
    const anchorX = x;
    const anchorY = y;
    const _k = kind;
    const _id = item?.id;
    adjustedX = anchorX;
    adjustedY = anchorY;
    if (!menuEl) return;
    const margin = 8;
    const rect = menuEl.getBoundingClientRect();
    const vw = window.innerWidth;
    const playerBar = document.querySelector('.player-bar');
    const bottomLimit = playerBar
      ? Math.min(window.innerHeight, playerBar.getBoundingClientRect().top) - margin
      : window.innerHeight - margin;
    let nextX = anchorX;
    let nextY = anchorY;
    if (nextX + rect.width > vw - margin) {
      nextX = Math.max(margin, vw - rect.width - margin);
    }
    if (nextY + rect.height > bottomLimit) {
      nextY = Math.max(margin, bottomLimit - rect.height);
    }
    adjustedX = Math.max(margin, nextX);
    adjustedY = Math.max(margin, nextY);
  });

  $effect(() => {
    const onScroll = (ev: Event) => {
      if (menuEl && ev.target instanceof Node && menuEl.contains(ev.target)) return;
      onClose();
    };
    const onBlur = () => onClose();
    const onResize = () => onClose();
    const onVisibility = () => {
      if (document.hidden) onClose();
    };
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape') onClose();
    };
    document.addEventListener('scroll', onScroll, { capture: true, passive: true });
    window.addEventListener('blur', onBlur);
    window.addEventListener('resize', onResize);
    document.addEventListener('visibilitychange', onVisibility);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('scroll', onScroll, { capture: true } as any);
      window.removeEventListener('blur', onBlur);
      window.removeEventListener('resize', onResize);
      document.removeEventListener('visibilitychange', onVisibility);
      window.removeEventListener('keydown', onKeyDown);
    };
  });
</script>

<div
  bind:this={menuEl}
  class="popover floating context-menu-popover"
  style={`left:${adjustedX}px;top:${adjustedY}px`}
  onclick={(e) => e.stopPropagation()}
>
  {#if kind === 'bulk'}
    <div class="popover-label">{item.length} selected</div>
    {#if onBulkPlayNext}
      <button onclick={() => { onBulkPlayNext(); onClose(); }}>
        <Icon name="queue-next" size={15} />
        <span>Play next</span>
      </button>
    {/if}
    {#if onBulkPlayLast}
      <button onclick={() => { onBulkPlayLast(); onClose(); }}>
        <Icon name="queue-add" size={15} />
        <span>Play last</span>
      </button>
    {/if}
    {#if uiConfig?.features.playlists && onBulkAddToPlaylist}
      <button onclick={() => { onBulkAddToPlaylist(); onClose(); }}>
        <Icon name="playlist-add" size={15} />
        <span>Add to playlist</span>
      </button>
    {/if}
    {#if uiConfig?.is_admin}
      <hr />
      {#if onBulkEdit}
        <button onclick={() => { onBulkEdit(); onClose(); }}>
          <Icon name="edit" size={15} />
          <span>Edit Metadata ({item.length})</span>
        </button>
      {/if}
      {#if onBulkRename}
        <button onclick={() => { onBulkRename(); onClose(); }}>
          <Icon name="edit" size={15} />
          <span>Rename ({item.length})</span>
        </button>
      {/if}
      {#if onBulkPruneTwins}
        <button onclick={() => { onBulkPruneTwins(); onClose(); }}>
          <Icon name="copy" size={15} />
          <span>Prune Twins ({item.length})</span>
        </button>
      {/if}
      {#if onRecognizeTracks}
        <button onclick={() => { onRecognizeTracks(); onClose(); }}>
          <Icon name="search" size={15} />
          <span>Identify Tracks ({item.length})</span>
        </button>
      {/if}
      {#if onRunTrackPluginAction}
        {#each bulkPluginActions as pa (`${pa.plugin.name}:${pa.action.id}`)}
          <button
            class="ext-menu-item"
            title={`External plugin: ${pa.plugin.display_name || pa.plugin.name}`}
            onclick={() => { onRunTrackPluginAction(pa.plugin, pa.action); onClose(); }}
          >
            <Icon name="external" size={15} />
            <span>{pa.action.label}</span>
          </button>
        {/each}
      {/if}
    {/if}
  {/if}

  {#if kind === 'track'}
    <button onclick={() => { onTrackPlayNext(); onClose(); }}>
      <Icon name="queue-next" size={15} />
      <span>Play next</span>
    </button>
    <button onclick={() => { onTrackPlayLast(); onClose(); }}>
      <Icon name="queue-add" size={15} />
      <span>Play last</span>
    </button>
    {#if uiConfig?.features.favorites}
      <button onclick={() => { onToggleFavorite(); onClose(); }}>
        <Icon name="heart" size={15} filled={Boolean(item.is_favorite)} />
        <span>{item.is_favorite ? 'Remove favorite' : 'Add to favorites'}</span>
      </button>
    {/if}
    {#if uiConfig?.features.playlists}
      <button onclick={() => { onTrackAddToPlaylist(); onClose(); }}>
        <Icon name="playlist-add" size={15} />
        <span>Add to playlist</span>
      </button>
    {/if}
    {#if item.artist_id}
      <button onclick={() => { onOpenArtist(item.artist_id); }}>
        <Icon name="artist" size={15} />
        <span>{(item.additional_artists?.length ?? 0) > 0 ? `View ${item.artist_name}` : 'View Artist'}</span>
      </button>
    {/if}
    {#each item.additional_artists ?? [] as extra (extra.id)}
      <button onclick={() => { onOpenArtist(extra.id); }}>
        <Icon name="artist" size={15} />
        <span>View {extra.name}</span>
      </button>
    {/each}
    {#if item.album_id}
      <button onclick={() => { onOpenAlbum(item.album_id); }}>
        <Icon name="album" size={15} />
        <span>View Album</span>
      </button>
    {/if}
    {#if onTrackInfo}
      <button onclick={() => { onTrackInfo(); onClose(); }}>
        <Icon name="info" size={15} />
        <span>Info</span>
      </button>
    {/if}
  {/if}

  {#if kind === 'playlist' && item.is_owner}
    <button onclick={() => { onPlaylistShare(); onClose(); }}>
      <Icon name="share" size={15} />
      <span>Share</span>
    </button>
    <button onclick={() => { onOpenArt(); onClose(); }}>
      <Icon name="image" size={15} />
      <span>Modify Art</span>
    </button>
  {/if}

  {#if kind === 'album'}
    <button onclick={() => { onAlbumPlayNext(); onClose(); }}>
      <Icon name="queue-next" size={15} />
      <span>Play next</span>
    </button>
    <button onclick={() => { onAlbumPlayLast(); onClose(); }}>
      <Icon name="queue-add" size={15} />
      <span>Play last</span>
    </button>
    {#if uiConfig?.features.playlists}
      <button onclick={() => { onAlbumAddToPlaylist(); onClose(); }}>
        <Icon name="playlist-add" size={15} />
        <span>Add to playlist</span>
      </button>
    {/if}
  {/if}

  {#if uiConfig?.is_admin && kind !== 'playlist' && kind !== 'bulk'}
    {#if kind === 'track' || kind === 'album'}<hr />{/if}
    <button onclick={() => { onEdit(); onClose(); }}>
      <Icon name="edit" size={15} />
      <span>Edit metadata</span>
    </button>
    <button onclick={() => { onOpenArt(); onClose(); }}>
      <Icon name="image" size={15} />
      <span>Modify Art</span>
    </button>
    {#if kind === 'artist' && onOpenLogo}
      <button onclick={() => { onOpenLogo(); onClose(); }}>
        <Icon name="image" size={15} />
        <span>Modify Logo</span>
      </button>
    {/if}
    {#if kind === 'album' && onMergeAlbums}
      <button onclick={() => { onMergeAlbums(); onClose(); }}>
        <Icon name="copy" size={15} />
        <span>Merge Albums</span>
      </button>
    {/if}
    {#if kind === 'album' || kind === 'artist'}
      <button onclick={() => { onRescan(); onClose(); }}>
        <Icon name="refresh" size={15} />
        <span>Re-scan</span>
      </button>
    {/if}
    {#if kind === 'track' && onRecognizeTracks}
      <button onclick={() => { onRecognizeTracks(); onClose(); }}>
        <Icon name="search" size={15} />
        <span>Identify Track</span>
      </button>
    {/if}
    {#if kind === 'track' || kind === 'album'}
      <button onclick={() => { onRescanEncoding(); onClose(); }}>
        <Icon name="charset" size={15} />
        <span>Re-scan encoding</span>
      </button>
    {/if}
    {#if uiConfig.features.tag_writeback}
      <button onclick={() => { onWriteTags(); onClose(); }}>
        <Icon name="save" size={15} />
        <span>Write tags to file</span>
      </button>
    {/if}
    {#if kind === 'album' && albumPluginActions.length}
      <hr />
      {#each albumPluginActions as { plugin, action } (`${plugin.name}:${action.id}`)}
        <button
          class="ext-menu-item"
          title={`External plugin: ${plugin.display_name || plugin.name}`}
          onclick={() => { onRunAlbumPluginAction(plugin, action); onClose(); }}
        >
          <Icon name="external" size={15} />
          <span class="ext-menu-label">{action.label}</span>
          <span class="ext-badge">Ext</span>
        </button>
      {/each}
    {/if}
    {#if kind === 'track' || kind === 'album'}
      <hr />
      <button class="danger" onclick={() => { onDelete(); onClose(); }}>
        <Icon name="trash" size={15} />
        <span>Delete</span>
      </button>
    {/if}
  {/if}
</div>

<style>
  .context-menu-popover {
    max-height: calc(100vh - 16px);
    overflow-y: auto;
    overscroll-behavior: contain;
  }
</style>

<script lang="ts">
  import type { PlaylistDto } from '../api';
  import ModalShell from './ModalShell.svelte';

  let {
    playlists,
    newPlaylistTitle = $bindable(''),
    onSelectPlaylist,
    onCreatePlaylist,
    onClose,
  }: {
    playlists: PlaylistDto[];
    newPlaylistTitle: string;
    onSelectPlaylist: (pl: PlaylistDto) => void;
    onCreatePlaylist: (e: Event) => void;
    onClose: () => void;
  } = $props();
</script>

<ModalShell title="Add to Playlist" isDirty={newPlaylistTitle.trim() !== ''} {onClose}>
  {#if playlists.length}
    <div class="playlist-picker-list">
      {#each playlists as pl (pl.id)}
        <button type="button" class="pill-btn full" onclick={() => onSelectPlaylist(pl)}>
          {pl.title}
        </button>
      {/each}
    </div>
    <hr class="modal-sep" />
  {/if}
  <form class="modal-form" onsubmit={onCreatePlaylist}>
    <input placeholder="New playlist title..." bind:value={newPlaylistTitle} />
    <button type="submit" class="pill-btn primary full">Create &amp; Add</button>
  </form>
</ModalShell>

<style>
  .playlist-picker-list,
  .modal-form {
    display: flex;
    flex-direction: column;
    gap: 10px;
    width: 100%;
  }
</style>

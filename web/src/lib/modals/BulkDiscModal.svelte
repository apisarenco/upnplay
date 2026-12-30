<script lang="ts">
  import type { ArtistDto } from '../api';
  import ModalShell from './ModalShell.svelte';

  let {
    trackCount,
    artists = [],
    titleSource = $bindable(''),
    displayTitleSource = $bindable(''),
    artist = $bindable(''),
    album = $bindable(''),
    discNumber = $bindable(''),
    discTotal = $bindable(''),
    saving,
    onSubmit,
    onClose,
  }: {
    trackCount: number;
    artists?: ArtistDto[];
    titleSource: string;
    displayTitleSource: string;
    artist: string;
    album: string;
    discNumber: string | number;
    discTotal: string | number;
    saving: boolean;
    onSubmit: (e: Event) => void;
    onClose: () => void;
  } = $props();

  const hasAnyValue = $derived(
    Boolean(
      String(titleSource ?? '').trim() ||
        String(displayTitleSource ?? '').trim() ||
        String(artist ?? '').trim() ||
        String(album ?? '').trim() ||
        String(discNumber ?? '').trim() ||
        String(discTotal ?? '').trim(),
    ),
  );
</script>

<ModalShell
  title={`Edit Metadata (${trackCount})`}
  asForm={true}
  isDirty={hasAnyValue || saving}
  disableClose={saving}
  onSubmit={onSubmit}
  {onClose}
>
  <p class="modal-desc">
    Apply changes to {trackCount} selected {trackCount === 1 ? 'track' : 'tracks'}. Leave a field blank or set to "Don't change" to keep its current value.
  </p>

  <label class="bulk-field">
    <span>Title</span>
    <select disabled={saving} bind:value={titleSource}>
      <option value="">Don't change</option>
      <option value="tags">From tags</option>
      <option value="filename">From file name</option>
    </select>
  </label>

  <label class="bulk-field">
    <span>Display title</span>
    <select disabled={saving} bind:value={displayTitleSource}>
      <option value="">Don't change</option>
      <option value="empty">Empty</option>
      <option value="title">From title</option>
      <option value="tags">From tags</option>
      <option value="filename">From file name</option>
    </select>
  </label>

  <label class="bulk-field">
    <span>Artist</span>
    <input
      type="text"
      placeholder="Keep unchanged"
      list="bulk-known-artists-list"
      disabled={saving}
      bind:value={artist}
    />
  </label>
  {#if artists.length}
    <datalist id="bulk-known-artists-list">
      {#each artists as ar (ar.id)}
        <option value={ar.name}></option>
      {/each}
    </datalist>
  {/if}

  <label class="bulk-field">
    <span>Album</span>
    <input
      type="text"
      placeholder="Keep unchanged"
      disabled={saving}
      bind:value={album}
    />
  </label>

  <div class="bulk-disc-row">
    <label class="bulk-field">
      <span>Disk #</span>
      <input
        type="number"
        min="1"
        step="1"
        placeholder="e.g. 1"
        disabled={saving}
        bind:value={discNumber}
      />
    </label>
    <span class="bulk-disc-sep">out of</span>
    <label class="bulk-field">
      <span>Total disks</span>
      <input
        type="number"
        min="1"
        step="1"
        placeholder="e.g. 2"
        disabled={saving}
        bind:value={discTotal}
      />
    </label>
  </div>

  <div class="modal-actions">
    <button type="button" class="pill-btn" disabled={saving} onclick={onClose}>Cancel</button>
    <button type="submit" class="pill-btn primary" disabled={saving || !hasAnyValue}>
      {saving ? 'Saving…' : 'Save'}
    </button>
  </div>
</ModalShell>

<style>
  .bulk-field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 0.82rem;
    color: var(--text-secondary);
  }
  .bulk-field span {
    font-weight: 600;
  }
  .bulk-disc-row {
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: end;
    gap: 8px;
  }
  .bulk-disc-sep {
    font-size: 0.84rem;
    color: var(--text-secondary);
    padding-bottom: 10px;
  }
</style>

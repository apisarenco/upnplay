<script lang="ts">
  import ModalShell from './ModalShell.svelte';

  let {
    kind,
    name,
    trackCount,
    confirmInput = $bindable(''),
    deleting,
    onSubmit,
    onClose,
  }: {
    kind: 'track' | 'album';
    name: string;
    trackCount: number;
    confirmInput: string;
    deleting: boolean;
    onSubmit: (e: Event) => void;
    onClose: () => void;
  } = $props();

  const nameMatches = $derived(confirmInput.trim() === name.trim());
</script>

<ModalShell
  title={`Delete ${kind}`}
  asForm={true}
  isDirty={Boolean(confirmInput.trim()) || deleting}
  disableClose={deleting}
  onSubmit={onSubmit}
  {onClose}
>
  <p class="modal-desc">
    This will permanently delete <strong>{trackCount} {trackCount === 1 ? 'track' : 'tracks'}</strong> from disk.
    Enter <strong>{name}</strong> to confirm:
  </p>
  <input
    placeholder={name}
    autocomplete="off"
    disabled={deleting}
    bind:value={confirmInput}
  />
  <div class="modal-actions">
    <button type="button" class="pill-btn" disabled={deleting} onclick={onClose}>Cancel</button>
    <button type="submit" class="pill-btn danger" disabled={!nameMatches || deleting}>
      {deleting ? 'Deleting…' : 'Confirm'}
    </button>
  </div>
</ModalShell>

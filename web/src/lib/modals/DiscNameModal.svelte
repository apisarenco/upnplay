<script lang="ts">
  import ModalShell from './ModalShell.svelte';

  let {
    disc,
    subtitle = $bindable(''),
    initialSubtitle,
    saving,
    onSubmit,
    onClose,
  }: {
    disc: number;
    subtitle: string;
    initialSubtitle: string;
    saving: boolean;
    onSubmit: (e: Event) => void;
    onClose: () => void;
  } = $props();
</script>

<ModalShell
  title={`Disc ${disc}`}
  asForm={true}
  isDirty={saving || subtitle !== initialSubtitle}
  disableClose={saving}
  onSubmit={onSubmit}
  {onClose}
>
  <label class="disc-field">
    <span>Disc name</span>
    <input placeholder="e.g. Music for Loving" bind:value={subtitle} />
  </label>
  <div class="modal-actions">
    <button type="button" class="pill-btn" disabled={saving} onclick={onClose}>Cancel</button>
    <button type="submit" class="pill-btn primary" disabled={saving}>
      {saving ? 'Saving...' : 'Save'}
    </button>
  </div>
</ModalShell>

<style>
  .disc-field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 0.82rem;
    color: var(--text-secondary);
  }
  .disc-field > span {
    font-weight: 600;
  }
</style>

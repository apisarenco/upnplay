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
  <input placeholder="Disc name (e.g. Music for Loving)" bind:value={subtitle} />
  <div class="modal-actions">
    <button type="button" class="pill-btn" disabled={saving} onclick={onClose}>Cancel</button>
    <button type="submit" class="pill-btn primary" disabled={saving}>
      {saving ? 'Saving...' : 'Save'}
    </button>
  </div>
</ModalShell>

<script lang="ts">
  import ModalShell from './ModalShell.svelte';

  let {
    entityType,
    targetName,
    merging,
    onConfirmMerge,
    onKeepSeparate = null,
    onClose,
  }: {
    entityType: 'album' | 'artist';
    targetName: string;
    merging: boolean;
    onConfirmMerge: () => void;
    onKeepSeparate?: (() => void) | null;
    onClose: () => void;
  } = $props();
</script>

<ModalShell
  title={`Merge ${entityType}`}
  isDirty={merging}
  disableClose={merging}
  {onClose}
>
  <p class="modal-desc">
    There is already {entityType} {targetName}, do you want to merge the contents?
  </p>
  <div class="modal-actions">
    <button type="button" class="pill-btn" disabled={merging} onclick={onClose}>Cancel</button>
    {#if entityType === 'album' && onKeepSeparate}
      <button type="button" class="pill-btn" disabled={merging} onclick={onKeepSeparate}>
        Keep as separate variants
      </button>
    {/if}
    <button type="button" class="pill-btn primary" disabled={merging} onclick={onConfirmMerge}>
      {merging ? 'Merging…' : 'Yes'}
    </button>
  </div>
</ModalShell>

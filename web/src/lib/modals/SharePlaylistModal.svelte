<script lang="ts">
  import ModalShell from './ModalShell.svelte';

  let {
    title,
    token,
    loading,
    onCopy,
    onRegenerate,
    onRevoke,
    onClose,
  }: {
    title: string;
    token: string | null;
    loading: boolean;
    onCopy: (token: string) => void;
    onRegenerate: () => void;
    onRevoke: () => void;
    onClose: () => void;
  } = $props();
</script>

<ModalShell title={`Share "${title}"`} {onClose}>
  {#if loading}
    <p class="modal-desc">Generating secret link…</p>
  {:else if token}
    <p class="modal-desc">Anyone with this secret link can view and play this playlist.</p>
    <input
      readonly
      value={`${window.location.origin}/playlists/shared/${encodeURIComponent(token)}`}
      onclick={(e) => (e.currentTarget as HTMLInputElement).select()}
    />
    <div class="modal-actions">
      <button type="button" class="pill-btn danger" onclick={onRevoke}>Revoke</button>
      <button type="button" class="pill-btn" onclick={onRegenerate}>Regenerate</button>
      <button type="button" class="pill-btn primary" onclick={() => onCopy(token!)}>Copy link</button>
    </div>
  {/if}
</ModalShell>

<script lang="ts">
  import ModalShell from './ModalShell.svelte';

  let {
    username = $bindable(''),
    password = $bindable(''),
    onSubmit,
    onClose,
  }: {
    username: string;
    password: string;
    onSubmit: (e: Event) => void;
    onClose: () => void;
  } = $props();
</script>

<ModalShell title="Sign In" asForm={true} onSubmit={onSubmit} {onClose}>
  <input placeholder="Username" bind:value={username} required />
  <input type="password" placeholder="Password" bind:value={password} required />
  <div class="modal-actions">
    <button type="button" class="pill-btn" onclick={onClose}>Cancel</button>
    <button type="submit" class="pill-btn primary">Sign In</button>
  </div>
</ModalShell>

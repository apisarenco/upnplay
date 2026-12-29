<script lang="ts">
  import ModalShell from './ModalShell.svelte';

  let {
    encoding = $bindable('koi8-r'),
    onSubmit,
    onClose,
  }: {
    encoding: string;
    onSubmit: (e: Event) => void;
    onClose: () => void;
  } = $props();
</script>

<ModalShell title="Re-scan Tag Encoding" asForm={true} onSubmit={onSubmit} {onClose}>
  <select bind:value={encoding}>
    <option value="koi8-r">KOI8-R (Cyrillic)</option>
    <option value="windows-1251">Windows-1251 (Cyrillic)</option>
    <option value="shift_jis">Shift-JIS (Japanese)</option>
    <option value="gbk">GBK (Chinese)</option>
    <option value="iso-8859-2">ISO-8859-2 (Central European)</option>
  </select>
  <div class="modal-actions">
    <button type="button" class="pill-btn" onclick={onClose}>Cancel</button>
    <button type="submit" class="pill-btn primary">Re-scan</button>
  </div>
</ModalShell>

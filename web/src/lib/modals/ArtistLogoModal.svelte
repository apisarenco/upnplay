<script lang="ts">
  import { api, artUrl, type PluginInfo } from '../api';
  import ModalShell from './ModalShell.svelte';

  let {
    artistId,
    artistName,
    currentLogoArtId,
    initialShowNameWithLogo,
    logoPlugins,
    onSaved,
    onClose,
  }: {
    artistId: number;
    artistName: string;
    currentLogoArtId: number | null;
    initialShowNameWithLogo: boolean;
    logoPlugins: PluginInfo[];
    onSaved: (message: string) => Promise<void> | void;
    onClose: () => void;
  } = $props();

  let showNameWithLogo = $state(true);
  let urlInput = $state('');
  let pendingFile = $state<File | null>(null);
  let pendingObjectUrl = $state<string | null>(null);
  let pendingUrl = $state<string | null>(null);
  let removeRequested = $state(false);
  let saving = $state(false);
  let queryingPlugin = $state<string | null>(null);
  let statusMsg = $state<string | null>(null);

  $effect(() => {
    showNameWithLogo = initialShowNameWithLogo;
  });

  $effect(() => {
    return () => {
      if (pendingObjectUrl) URL.revokeObjectURL(pendingObjectUrl);
    };
  });

  const previewSrc = $derived(
    pendingObjectUrl
      ? pendingObjectUrl
      : pendingUrl
        ? pendingUrl.startsWith('data:')
          ? pendingUrl
          : api.artProxyUrl(pendingUrl)
        : !removeRequested && currentLogoArtId
          ? artUrl(currentLogoArtId, 'large')
          : null,
  );

  const isDirty = $derived(
    pendingFile !== null ||
      pendingUrl !== null ||
      removeRequested ||
      showNameWithLogo !== initialShowNameWithLogo ||
      saving,
  );

  function onFilePicked(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const f = input.files?.[0];
    if (!f) return;
    if (pendingObjectUrl) URL.revokeObjectURL(pendingObjectUrl);
    pendingFile = f;
    pendingObjectUrl = URL.createObjectURL(f);
    pendingUrl = null;
    removeRequested = false;
    statusMsg = null;
  }

  function applyUrlPreview() {
    const trimmed = urlInput.trim();
    if (!trimmed) return;
    if (pendingObjectUrl) URL.revokeObjectURL(pendingObjectUrl);
    pendingObjectUrl = null;
    pendingFile = null;
    pendingUrl = trimmed;
    removeRequested = false;
    statusMsg = null;
  }

  function markRemove() {
    if (pendingObjectUrl) URL.revokeObjectURL(pendingObjectUrl);
    pendingObjectUrl = null;
    pendingFile = null;
    pendingUrl = null;
    removeRequested = true;
    statusMsg = null;
  }

  async function queryPlugin(p: PluginInfo) {
    queryingPlugin = p.name;
    statusMsg = null;
    try {
      const res = await api.queryPluginArtistLogo(artistId, p.name);
      if (res.found && (res.art_url || res.data_url)) {
        if (pendingObjectUrl) URL.revokeObjectURL(pendingObjectUrl);
        pendingObjectUrl = null;
        pendingFile = null;
        pendingUrl = res.art_url ?? res.data_url;
        removeRequested = false;
        statusMsg = `Found logo via ${p.display_name || p.name}. Click Save to apply.`;
      } else {
        statusMsg = `No logo found on ${p.display_name || p.name}.`;
      }
    } catch {
      statusMsg = `Failed to query ${p.display_name || p.name}.`;
    } finally {
      queryingPlugin = null;
    }
  }

  async function save(e: Event) {
    e.preventDefault();
    if (saving) return;
    saving = true;
    statusMsg = null;
    try {
      if (pendingFile) {
        await api.uploadArtistLogo(artistId, pendingFile);
      } else if (pendingUrl) {
        if (pendingUrl.startsWith('data:')) {
          const resp = await fetch(pendingUrl);
          const blob = await resp.blob();
          const file = new File([blob], 'logo.png', { type: blob.type || 'image/png' });
          await api.uploadArtistLogo(artistId, file);
        } else {
          await api.saveArtistLogoFromUrl(artistId, pendingUrl);
        }
      } else if (removeRequested && currentLogoArtId) {
        await api.deleteArtistLogo(artistId);
      }
      if (showNameWithLogo !== initialShowNameWithLogo) {
        await api.editArtist(artistId, { show_name_with_logo: showNameWithLogo });
      }
      await onSaved('Logo updated');
    } catch {
      statusMsg = 'Failed to save logo.';
    } finally {
      saving = false;
    }
  }
</script>

<ModalShell
  title="Modify Logo"
  asForm={true}
  {isDirty}
  disableClose={saving}
  onSubmit={save}
  {onClose}
>
  {#snippet subtitle()}
    {artistName}
  {/snippet}

  <div class="logo-preview-box">
    {#if previewSrc}
      <img src={previewSrc} alt={`${artistName} logo`} class="logo-preview-img" />
    {:else}
      <span class="logo-empty">No logo set</span>
    {/if}
  </div>

  <label class="logo-toggle-row">
    <input type="checkbox" bind:checked={showNameWithLogo} disabled={saving} />
    <span>Show artist name after logo</span>
  </label>

  <div class="logo-actions-row">
    <label class="pill-btn file-btn">
      Upload image
      <input type="file" accept="image/*" hidden disabled={saving} onchange={onFilePicked} />
    </label>
    {#if previewSrc}
      <button type="button" class="pill-btn" disabled={saving} onclick={markRemove}>
        Remove logo
      </button>
    {/if}
  </div>

  <div class="logo-url-row">
    <input
      type="url"
      placeholder="Image URL (https://...)"
      bind:value={urlInput}
      disabled={saving}
    />
    <button
      type="button"
      class="pill-btn"
      disabled={saving || !urlInput.trim()}
      onclick={applyUrlPreview}
    >
      Preview
    </button>
  </div>

  <div class="logo-plugins">
    <div class="logo-section-label">Plugin lookup</div>
    {#if logoPlugins.length > 0}
      <div class="logo-plugin-btns">
        {#each logoPlugins as p (p.name)}
          <button
            type="button"
            class="pill-btn"
            disabled={saving || queryingPlugin !== null}
            onclick={() => queryPlugin(p)}
          >
            {queryingPlugin === p.name ? 'Searching…' : `Search ${p.display_name || p.name}`}
          </button>
        {/each}
      </div>
    {:else}
      <p class="modal-desc logo-note">No installed plugins support logo lookup.</p>
    {/if}
  </div>

  {#if statusMsg}
    <p class="modal-desc logo-status">{statusMsg}</p>
  {/if}

  <div class="modal-actions">
    <button type="button" class="pill-btn" disabled={saving} onclick={onClose}>Cancel</button>
    <button type="submit" class="pill-btn primary" disabled={saving || !isDirty}>
      {saving ? 'Saving…' : 'Save'}
    </button>
  </div>
</ModalShell>

<style>
  .logo-preview-box {
    display: flex;
    align-items: center;
    justify-content: center;
    min-height: 88px;
    padding: 14px;
    border-radius: 12px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface-alt);
  }
  .logo-preview-img {
    max-width: 100%;
    max-height: 110px;
    object-fit: contain;
    display: block;
  }
  .logo-empty {
    font-size: 0.85rem;
    color: var(--text-secondary);
  }
  .logo-toggle-row {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 0.9rem;
    cursor: pointer;
    user-select: none;
  }
  .logo-toggle-row input[type='checkbox'] {
    width: 18px;
    height: 18px;
    flex: 0 0 18px;
    margin: 0;
    accent-color: var(--accent);
    cursor: pointer;
  }
  .logo-actions-row {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }
  .file-btn {
    cursor: pointer;
  }
  .logo-url-row {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .logo-url-row input {
    flex: 1;
    min-width: 0;
  }
  .logo-plugins {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .logo-section-label {
    font-size: 0.78rem;
    font-weight: 600;
    color: var(--text-secondary);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
  .logo-plugin-btns {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }
  .logo-note,
  .logo-status {
    margin: 0;
    font-size: 0.82rem;
  }
</style>

<script lang="ts">
  import { api, artUrl, type PluginArtOptionDto, type PluginInfo } from '../api';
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
  let pluginOptions = $state<PluginArtOptionDto[]>([]);
  let selectedOptionIdx = $state<number | null>(null);
  let pluginPermalink = $state<string | null>(null);
  let pluginResultName = $state<string | null>(null);
  let fallbackToFull = $state<Record<number, boolean>>({});
  let previewFailed = $state(false);

  $effect(() => {
    showNameWithLogo = initialShowNameWithLogo;
  });

  $effect(() => {
    previewSrc;
    previewFailed = false;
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

  function thumbSrc(opt: PluginArtOptionDto, idx: number): string | null {
    if (opt.data_url) return opt.data_url;
    const chosen = !fallbackToFull[idx] && opt.preview_url ? opt.preview_url : opt.url;
    return chosen ? api.artProxyUrl(chosen) : null;
  }

  function optionMeta(opt: PluginArtOptionDto): string {
    const parts: string[] = [];
    if (opt.label) parts.push(opt.label);
    if (opt.width && opt.height) parts.push(`${opt.width}×${opt.height}`);
    if (opt.likes != null && opt.likes > 0) parts.push(`♥ ${opt.likes}`);
    return parts.join(' · ');
  }

  function onFilePicked(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const f = input.files?.[0];
    if (!f) return;
    if (pendingObjectUrl) URL.revokeObjectURL(pendingObjectUrl);
    pendingFile = f;
    pendingObjectUrl = URL.createObjectURL(f);
    pendingUrl = null;
    selectedOptionIdx = null;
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
    selectedOptionIdx = null;
    removeRequested = false;
    statusMsg = null;
  }

  function markRemove() {
    if (pendingObjectUrl) URL.revokeObjectURL(pendingObjectUrl);
    pendingObjectUrl = null;
    pendingFile = null;
    pendingUrl = null;
    selectedOptionIdx = null;
    removeRequested = true;
    statusMsg = null;
  }

  function selectPluginOption(idx: number) {
    const opt = pluginOptions[idx];
    if (!opt) return;
    const chosen = opt.url ?? opt.data_url;
    if (!chosen) return;
    if (pendingObjectUrl) URL.revokeObjectURL(pendingObjectUrl);
    pendingObjectUrl = null;
    pendingFile = null;
    pendingUrl = chosen;
    selectedOptionIdx = idx;
    removeRequested = false;
  }

  async function queryPlugin(p: PluginInfo) {
    queryingPlugin = p.name;
    statusMsg = null;
    try {
      const res = await api.queryPluginArtistLogo(artistId, p.name);
      const opts = res.options ?? [];
      if (res.found && opts.length > 0) {
        pluginOptions = opts;
        pluginPermalink = res.permalink ?? null;
        pluginResultName = p.display_name || p.name;
        fallbackToFull = {};
        selectPluginOption(0);
        statusMsg = `Found ${opts.length} ${opts.length === 1 ? 'logo' : 'logos'} via ${pluginResultName}. Click a thumbnail to preview, then Save.`;
      } else if (res.found && (res.art_url || res.data_url)) {
        const single: PluginArtOptionDto = {
          url: res.art_url,
          data_url: res.data_url,
          preview_url: null,
          label: null,
          width: null,
          height: null,
          likes: null,
        };
        pluginOptions = [single];
        pluginPermalink = res.permalink ?? null;
        pluginResultName = p.display_name || p.name;
        fallbackToFull = {};
        selectPluginOption(0);
        statusMsg = `Found logo via ${pluginResultName}. Click Save to apply.`;
      } else {
        pluginOptions = [];
        selectedOptionIdx = null;
        pluginPermalink = null;
        pluginResultName = null;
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
  extraClass="content-wide"
  asForm={true}
  {isDirty}
  disableClose={saving}
  onSubmit={save}
  {onClose}
>
  {#snippet subtitle()}
    {artistName}
  {/snippet}

  <div class="logo-modal-top">
    <div class="logo-preview-box">
      {#if previewSrc && !previewFailed}
        <img
          src={previewSrc}
          alt={`${artistName} logo`}
          class="logo-preview-img"
          onerror={() => {
            previewFailed = true;
            statusMsg = 'Could not load preview image from this URL.';
          }}
        />
      {:else}
        <span class="logo-empty">
          {previewFailed ? 'Preview failed to load' : 'No logo set'}
        </span>
      {/if}
    </div>

    <div class="logo-controls-col">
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
    </div>
  </div>

  {#if pluginOptions.length > 0}
    <div class="logo-options-section">
      <div class="logo-options-header">
        <span class="logo-section-label">
          {pluginOptions.length} {pluginOptions.length === 1 ? 'option' : 'options'}
          {#if pluginResultName}
            from {pluginResultName}
          {/if}
        </span>
        {#if pluginPermalink}
          <a
            class="plugin-link"
            href={pluginPermalink}
            target="_blank"
            rel="noopener noreferrer"
          >
            View source ↗
          </a>
        {/if}
      </div>
      <div class="logo-options-strip">
        {#each pluginOptions as opt, idx (opt.url ?? opt.data_url ?? idx)}
          {@const src = thumbSrc(opt, idx)}
          {@const meta = optionMeta(opt)}
          <button
            type="button"
            class="logo-thumb-card"
            class:selected={selectedOptionIdx === idx}
            onclick={() => selectPluginOption(idx)}
            title={meta || `Logo ${idx + 1}`}
          >
            <div class="logo-thumb-frame">
              {#if src}
                <img
                  {src}
                  alt={meta || `Logo ${idx + 1}`}
                  loading="lazy"
                  onerror={() => {
                    if (!fallbackToFull[idx] && opt.preview_url && opt.url) {
                      fallbackToFull = { ...fallbackToFull, [idx]: true };
                    }
                  }}
                />
              {/if}
            </div>
            {#if meta}
              <span class="logo-thumb-meta">{meta}</span>
            {/if}
          </button>
        {/each}
      </div>
    </div>
  {/if}

  <div class="modal-actions">
    <button type="button" class="pill-btn" disabled={saving} onclick={onClose}>Cancel</button>
    <button type="submit" class="pill-btn primary" disabled={saving || !isDirty}>
      {saving ? 'Saving…' : 'Save'}
    </button>
  </div>
</ModalShell>

<style>
  .logo-modal-top {
    display: grid;
    grid-template-columns: minmax(240px, 340px) minmax(0, 1fr);
    gap: 20px;
    align-items: start;
  }
  .logo-controls-col {
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 0;
  }
  .logo-preview-box {
    display: flex;
    align-items: center;
    justify-content: center;
    min-height: 150px;
    padding: 16px;
    border-radius: 12px;
    border: 1px solid var(--border-subtle);
    background:
      linear-gradient(45deg, rgba(128, 128, 128, 0.14) 25%, transparent 25%),
      linear-gradient(-45deg, rgba(128, 128, 128, 0.14) 25%, transparent 25%),
      linear-gradient(45deg, transparent 75%, rgba(128, 128, 128, 0.14) 75%),
      linear-gradient(-45deg, transparent 75%, rgba(128, 128, 128, 0.14) 75%),
      var(--bg-surface-alt);
    background-size: 16px 16px;
    background-position: 0 0, 0 8px, 8px -8px, -8px 0;
  }
  .logo-preview-img {
    max-width: 100%;
    max-height: 130px;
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
  .logo-options-section {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
  }
  .logo-options-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  .logo-options-strip {
    display: flex;
    gap: 12px;
    overflow-x: auto;
    padding: 4px 2px 10px;
    scroll-snap-type: x proximity;
  }
  .logo-thumb-card {
    flex: 0 0 196px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 6px;
    border-radius: 12px;
    border: 2px solid var(--border-subtle);
    background: var(--bg-canvas);
    color: var(--text-primary);
    cursor: pointer;
    text-align: left;
    scroll-snap-align: start;
    transition: border-color 0.14s ease, transform 0.14s ease;
  }
  .logo-thumb-card:hover {
    border-color: var(--text-secondary);
    transform: translateY(-1px);
  }
  .logo-thumb-card.selected {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--accent) 25%, transparent);
  }
  .logo-thumb-frame {
    width: 100%;
    height: 84px;
    padding: 8px;
    box-sizing: border-box;
    border-radius: 8px;
    display: flex;
    align-items: center;
    justify-content: center;
    background:
      linear-gradient(45deg, rgba(128, 128, 128, 0.16) 25%, transparent 25%),
      linear-gradient(-45deg, rgba(128, 128, 128, 0.16) 25%, transparent 25%),
      linear-gradient(45deg, transparent 75%, rgba(128, 128, 128, 0.16) 75%),
      linear-gradient(-45deg, transparent 75%, rgba(128, 128, 128, 0.16) 75%),
      var(--bg-surface-alt);
    background-size: 12px 12px;
    background-position: 0 0, 0 6px, 6px -6px, -6px 0;
    overflow: hidden;
  }
  .logo-thumb-frame img {
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
    display: block;
  }
  .logo-thumb-meta {
    font-size: 0.72rem;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  @media (max-width: 720px) {
    .logo-modal-top {
      grid-template-columns: 1fr;
      gap: 12px;
    }
    .logo-preview-box {
      min-height: 100px;
    }
    .logo-thumb-card {
      flex: 0 0 160px;
    }
  }
</style>

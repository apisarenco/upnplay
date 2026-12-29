<script lang="ts">
  import { api, type ArtCandidateDto, type PluginArtOptionDto, type PluginInfo } from '../api';
  import Icon from '../Icon.svelte';
  import ModalShell from './ModalShell.svelte';

  export interface ArtModalState {
    kind: 'track' | 'album' | 'artist' | 'playlist';
    id: number;
    previewUrl: string | null;
    pendingSource:
      | { kind: 'file'; file: File; objectUrl: string }
      | { kind: 'url'; url: string }
      | { kind: 'candidate'; id: string }
      | { kind: 'data_url'; data_url: string }
      | null;
    urlInput: string;
    candidates: ArtCandidateDto[];
    selectedCandidate: string;
    selectedPlugin: string;
    queryingPlugin: boolean;
    pluginOptions: PluginArtOptionDto[];
    selectedPluginOptionIndex: number | null;
    pluginPermalink: string | null;
    pluginResultName: string | null;
    saving: boolean;
    error: string | null;
  }

  let {
    modal = $bindable(),
    artPlugins,
    pluginsEnabled,
    isDirty,
    onFilePicked,
    onUrlInput,
    onCandidateSelected,
    onQueryPlugin,
    onSelectPluginOption,
    onSave,
    onClose,
  }: {
    modal: ArtModalState;
    artPlugins: PluginInfo[];
    pluginsEnabled: boolean;
    isDirty: boolean;
    onFilePicked: (e: Event) => void;
    onUrlInput: (val: string) => void;
    onCandidateSelected: (val: string) => void;
    onQueryPlugin: () => void;
    onSelectPluginOption: (index: number) => void;
    onSave: (e: Event) => void;
    onClose: () => void;
  } = $props();

  let fallbackToFull = $state<Record<number, boolean>>({});

  $effect(() => {
    // Reset per-option fallback map whenever a new plugin query completes
    modal.pluginOptions;
    fallbackToFull = {};
  });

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
</script>

<ModalShell
  title="Modify Art"
  extraClass="content-wide"
  asForm={true}
  {isDirty}
  disableClose={modal.saving}
  onSubmit={onSave}
  {onClose}
>
  <div class="art-modal-top">
    <div class="art-preview-col">
      <div class="art-preview-box" class:circle={modal.kind === 'artist'}>
        {#if modal.previewUrl}
          <img
            src={modal.previewUrl}
            alt="Art preview"
            onerror={() => {
              modal.error = 'Could not load preview image.';
            }}
          />
        {:else}
          <div class="art-ph">
            <Icon name={modal.kind === 'artist' ? 'artist' : 'music'} size={42} />
          </div>
        {/if}
      </div>
    </div>

    <div class="art-controls-col">
      {#if modal.error}
        <div class="modal-error">{modal.error}</div>
      {/if}

      <label class="art-option">
        <span class="field-label">Upload file</span>
        <input type="file" accept="image/*" onchange={onFilePicked} />
      </label>

      <label class="art-option">
        <span class="field-label">Paste image URL</span>
        <input
          type="url"
          placeholder="https://..."
          value={modal.urlInput}
          oninput={(ev) => onUrlInput((ev.currentTarget as HTMLInputElement).value)}
        />
      </label>

      {#if modal.kind !== 'artist'}
        <label class="art-option">
          <span class="field-label">Existing images (tags &amp; directory)</span>
          <select
            value={modal.selectedCandidate}
            disabled={modal.candidates.length === 0}
            onchange={(ev) => onCandidateSelected((ev.currentTarget as HTMLSelectElement).value)}
          >
            <option value="">
              {modal.candidates.length ? 'Select an existing image...' : 'No embedded or folder images found'}
            </option>
            {#each modal.candidates as c (c.id)}
              <option value={c.id}>{c.label}</option>
            {/each}
          </select>
        </label>
      {/if}

      {#if pluginsEnabled && artPlugins.length > 0}
        <div class="art-option">
          <span class="field-label">Query plugin for art</span>
          <div class="art-plugin-row">
            <select bind:value={modal.selectedPlugin}>
              {#each artPlugins as p (p.name)}
                <option value={p.name}>{p.display_name || p.name}</option>
              {/each}
            </select>
            <button
              type="button"
              class="pill-btn"
              disabled={modal.queryingPlugin || !modal.selectedPlugin}
              onclick={onQueryPlugin}
            >
              {modal.queryingPlugin ? 'Querying...' : 'Query'}
            </button>
          </div>
        </div>
      {/if}
    </div>
  </div>

  {#if modal.pluginOptions.length > 0}
    <div class="plugin-options-section">
      <div class="plugin-options-header">
        <span class="field-label">
          {modal.pluginOptions.length} {modal.pluginOptions.length === 1 ? 'option' : 'options'}
          {#if modal.pluginResultName}
            from {modal.pluginResultName}
          {/if}
        </span>
        {#if modal.pluginPermalink}
          <a
            class="plugin-link"
            href={modal.pluginPermalink}
            target="_blank"
            rel="noopener noreferrer"
          >
            View source ↗
          </a>
        {/if}
      </div>
      <div class="plugin-options-strip">
        {#each modal.pluginOptions as opt, idx (opt.url ?? opt.data_url ?? idx)}
          {@const src = thumbSrc(opt, idx)}
          {@const meta = optionMeta(opt)}
          <button
            type="button"
            class="plugin-thumb-card"
            class:selected={modal.selectedPluginOptionIndex === idx}
            onclick={() => onSelectPluginOption(idx)}
            title={meta || `Option ${idx + 1}`}
          >
            <div class="plugin-thumb-frame" class:circle={modal.kind === 'artist'}>
              {#if src}
                <img
                  {src}
                  alt={meta || `Option ${idx + 1}`}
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
              <span class="plugin-thumb-meta">{meta}</span>
            {/if}
          </button>
        {/each}
      </div>
    </div>
  {/if}

  <div class="modal-actions">
    <button type="button" class="pill-btn" onclick={onClose}>Cancel</button>
    <button type="submit" class="pill-btn primary" disabled={!modal.pendingSource || modal.saving}>
      {modal.saving ? 'Saving...' : 'Save'}
    </button>
  </div>
</ModalShell>

<style>
  .art-modal-top {
    display: grid;
    grid-template-columns: 240px minmax(0, 1fr);
    gap: 20px;
    align-items: start;
  }
  .art-preview-col {
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .art-controls-col {
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 0;
  }
  .art-preview-box {
    position: relative;
    width: 220px;
    height: 220px;
    border-radius: 14px;
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
    flex-shrink: 0;
  }
  .art-preview-box.circle {
    border-radius: 9999px;
  }
  .art-preview-box img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  .art-ph {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
  }
  .art-option {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .field-label {
    font-size: 0.78rem;
    color: var(--text-secondary);
  }
  .art-plugin-row {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .art-plugin-row select {
    flex: 1;
    min-width: 0;
  }
  .plugin-options-section {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
  }
  .plugin-options-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  .plugin-options-strip {
    display: flex;
    gap: 12px;
    overflow-x: auto;
    padding: 4px 2px 10px;
    scroll-snap-type: x proximity;
  }
  .plugin-thumb-card {
    flex: 0 0 144px;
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
  .plugin-thumb-card:hover {
    border-color: var(--text-secondary);
    transform: translateY(-1px);
  }
  .plugin-thumb-card.selected {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--accent) 25%, transparent);
  }
  .plugin-thumb-frame {
    position: relative;
    width: 100%;
    aspect-ratio: 1 / 1;
    border-radius: 8px;
    overflow: hidden;
    background: var(--bg-surface-alt);
  }
  .plugin-thumb-frame.circle {
    border-radius: 9999px;
  }
  .plugin-thumb-frame img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  .plugin-thumb-meta {
    font-size: 0.72rem;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  @media (max-width: 700px) {
    .art-modal-top {
      grid-template-columns: 1fr;
      gap: 12px;
    }
    .art-preview-box {
      width: 170px;
      height: 170px;
    }
    .plugin-thumb-card {
      flex: 0 0 118px;
    }
  }
</style>

<script lang="ts">
  import type { ArtCandidateDto, PluginInfo } from '../api';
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
    onSave: (e: Event) => void;
    onClose: () => void;
  } = $props();
</script>

<ModalShell
  title="Modify Art"
  asForm={true}
  {isDirty}
  disableClose={modal.saving}
  onSubmit={onSave}
  {onClose}
>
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
        <Icon name={modal.kind === 'artist' ? 'artist' : 'music'} size={36} />
      </div>
    {/if}
  </div>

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

  <div class="modal-actions">
    <button type="button" class="pill-btn" onclick={onClose}>Cancel</button>
    <button type="submit" class="pill-btn primary" disabled={!modal.pendingSource || modal.saving}>
      {modal.saving ? 'Saving...' : 'Save'}
    </button>
  </div>
</ModalShell>

<style>
  .art-preview-box {
    position: relative;
    width: 180px;
    height: 180px;
    margin: 0 auto 4px;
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
</style>

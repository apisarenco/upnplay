<script lang="ts">
  import type { ArtistDto, PluginInfo } from '../api';
  import ModalShell from './ModalShell.svelte';

  export interface EditModalState {
    kind: 'track' | 'album' | 'artist';
    id: number;
    title: string;
    display_title: string;
    initialDisplayTitle: string;
    artist: string;
    additional_artists: string[];
    initialAdditionalArtists: string[];
    newAdditionalArtist: string;
    album: string;
    year: string;
    initialYear: string;
    release_country: string;
    initialReleaseCountry: string;
    label: string;
    initialLabel: string;
    catalog_number: string;
    initialCatalogNumber: string;
    release_format: string;
    initialReleaseFormat: string;
    disc_number: string;
    disc_subtitle: string;
    track_number: string;
    pluginInputs: Record<string, Record<string, string>>;
    pluginResolved: Record<string, Record<string, string>>;
    pluginPermalinks: Record<string, string | null>;
    initialFieldsSnapshot: string;
    initialPluginSnapshot: string;
  }

  let {
    modal = $bindable(),
    artists,
    adminPlugins,
    isDirty,
    onAddAdditionalArtist,
    onRemoveAdditionalArtist,
    onSubmit,
    onClose,
  }: {
    modal: EditModalState;
    artists: ArtistDto[];
    adminPlugins: PluginInfo[];
    isDirty: boolean;
    onAddAdditionalArtist: () => void;
    onRemoveAdditionalArtist: (index: number) => void;
    onSubmit: (e: Event) => void;
    onClose: () => void;
  } = $props();

  const relevantPlugins = $derived(
    adminPlugins.filter((p) => (p.inputs?.[modal.kind]?.length ?? 0) > 0),
  );
</script>

<ModalShell
  title={`Edit ${modal.kind}`}
  asForm={true}
  {isDirty}
  onSubmit={onSubmit}
  {onClose}
>
  <label class="meta-field">
    <span>{modal.kind === 'artist' ? 'Artist name' : 'Title'}</span>
    <input
      placeholder={modal.kind === 'artist' ? 'Artist name' : 'Title'}
      bind:value={modal.title}
      required
    />
  </label>

  {#if modal.kind === 'album'}
    <label class="meta-field">
      <span>Album artist</span>
      <input placeholder="Album artist" bind:value={modal.artist} />
    </label>
    <div class="modal-row">
      <label class="meta-field">
        <span>Year</span>
        <input placeholder="Year" bind:value={modal.year} />
      </label>
      <label class="meta-field">
        <span>Format</span>
        <select bind:value={modal.release_format} aria-label="Release format">
          <option value="">Unspecified</option>
          <option value="CD">CD</option>
          <option value="LP">LP</option>
          <option value="Digital">Digital</option>
        </select>
      </label>
    </div>
    <label class="meta-field">
      <span>Country</span>
      <input placeholder="e.g. Germany, US, Japan" bind:value={modal.release_country} />
    </label>
    <label class="meta-field">
      <span>Label</span>
      <input placeholder="e.g. Harvest, Mercury" bind:value={modal.label} />
    </label>
    <label class="meta-field">
      <span>Catalog #</span>
      <input placeholder="e.g. CDP 7 46025 2" bind:value={modal.catalog_number} />
    </label>
  {:else if modal.kind === 'track'}
    <label class="meta-field">
      <span>Display title</span>
      <input
        placeholder="UI only, optional (leave blank to use Title)"
        bind:value={modal.display_title}
      />
    </label>
    <label class="meta-field">
      <span>Main artist</span>
      <input placeholder="Main artist" bind:value={modal.artist} list="known-artists-list" />
    </label>
    <div class="extra-artists-field">
      <span class="extra-artists-label">Additional artists</span>
      {#if modal.additional_artists.length}
        <div class="extra-artist-chips">
          {#each modal.additional_artists as extraName, idx (extraName + idx)}
            <span class="extra-artist-chip">
              <span>{extraName}</span>
              <button
                type="button"
                class="chip-remove"
                aria-label={`Remove ${extraName}`}
                onclick={() => onRemoveAdditionalArtist(idx)}
              >×</button>
            </span>
          {/each}
        </div>
      {/if}
      <div class="extra-artist-add-row">
        <input
          placeholder="Add contributing artist (e.g. Meja, Deadmau5)"
          list="known-artists-list"
          bind:value={modal.newAdditionalArtist}
          onkeydown={(ev) => {
            if (ev.key === 'Enter') {
              ev.preventDefault();
              onAddAdditionalArtist();
            }
          }}
        />
        <button
          type="button"
          class="pill-btn sm"
          disabled={!modal.newAdditionalArtist.trim()}
          onclick={onAddAdditionalArtist}
        >Add</button>
      </div>
      <datalist id="known-artists-list">
        {#each artists as ar (ar.id)}
          <option value={ar.name}></option>
        {/each}
      </datalist>
    </div>
    <label class="meta-field">
      <span>Album</span>
      <input placeholder="Album" bind:value={modal.album} />
    </label>
    <label class="meta-field">
      <span>Year</span>
      <input placeholder="Year" bind:value={modal.year} />
    </label>
    <div class="modal-row">
      <label class="meta-field">
        <span>Disc #</span>
        <input placeholder="Disc #" bind:value={modal.disc_number} />
      </label>
      <label class="meta-field">
        <span>Track #</span>
        <input placeholder="Track #" bind:value={modal.track_number} />
      </label>
    </div>
    <label class="meta-field">
      <span>Disc subtitle</span>
      <input placeholder="e.g. Music for Loving" bind:value={modal.disc_subtitle} />
    </label>
  {/if}

  {#if relevantPlugins.length > 0}
    <hr class="modal-sep" />
    <div class="plugin-inputs-section">
      <div class="plugin-section-title">External Providers</div>
      {#each relevantPlugins as plugin (plugin.name)}
        <div class="plugin-group">
          <div class="plugin-group-header">
            <span>{plugin.display_name || plugin.name}</span>
            {#if modal.pluginPermalinks[plugin.name]}
              <a
                class="plugin-link"
                href={modal.pluginPermalinks[plugin.name]!}
                target="_blank"
                rel="noopener noreferrer"
              >
                Open ↗
              </a>
            {/if}
          </div>
          {#each plugin.inputs?.[modal.kind] ?? [] as field (field.key)}
            {@const resolvedVal = modal.pluginResolved[plugin.name]?.[field.key]}
            <label class="plugin-field">
              <span class="plugin-field-label">{field.label}</span>
              <input
                type={field.kind === 'url' ? 'url' : 'text'}
                placeholder={field.placeholder ?? ''}
                value={modal.pluginInputs[plugin.name]?.[field.key] ?? ''}
                oninput={(ev) => {
                  if (!modal.pluginInputs[plugin.name]) modal.pluginInputs[plugin.name] = {};
                  modal.pluginInputs[plugin.name][field.key] = (ev.currentTarget as HTMLInputElement).value;
                }}
              />
              {#if resolvedVal && !(modal.pluginInputs[plugin.name]?.[field.key] ?? '').trim()}
                <span class="plugin-field-hint">Auto-matched: {resolvedVal}</span>
              {:else if field.help}
                <span class="plugin-field-hint">{field.help}</span>
              {/if}
            </label>
          {/each}
        </div>
      {/each}
    </div>
  {/if}

  <div class="modal-actions">
    <button type="button" class="pill-btn" onclick={onClose}>Cancel</button>
    <button type="submit" class="pill-btn primary">Save</button>
  </div>
</ModalShell>

<style>
  .meta-field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 0.82rem;
    color: var(--text-secondary);
    flex: 1;
    min-width: 0;
  }
  .meta-field > span {
    font-weight: 600;
  }
  .extra-artists-field {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .extra-artists-label {
    font-size: 0.82rem;
    font-weight: 600;
    color: var(--text-secondary);
  }
  .extra-artist-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .extra-artist-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 10px;
    border-radius: 9999px;
    background: var(--bg-surface-alt);
    border: 1px solid var(--border-subtle);
    font-size: 0.82rem;
  }
  .chip-remove {
    background: none;
    border: none;
    padding: 0 2px;
    color: var(--text-secondary);
    cursor: pointer;
    font-size: 0.95rem;
    line-height: 1;
  }
  .chip-remove:hover {
    color: var(--danger);
  }
  .extra-artist-add-row {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .extra-artist-add-row input {
    flex: 1;
    min-width: 0;
  }
  .plugin-inputs-section {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .plugin-section-title {
    font-size: 0.78rem;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-secondary);
  }
  .plugin-group {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 12px;
    border-radius: 12px;
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
  }
  .plugin-group-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 0.85rem;
    font-weight: 600;
  }
  .plugin-field {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .plugin-field-label {
    font-size: 0.78rem;
    color: var(--text-secondary);
  }
  .plugin-field-hint {
    font-size: 0.72rem;
    color: var(--text-secondary);
    opacity: 0.85;
  }
</style>

<script lang="ts">
  import {
    api,
    trackDisplayTitle,
    type PluginInfo,
    type RecognizeTrackResult,
    type TrackDto,
  } from '../api';
  import ModalShell from './ModalShell.svelte';

  let {
    tracks,
    plugins,
    onDone,
    onClose,
  }: {
    tracks: TrackDto[];
    plugins: PluginInfo[];
    onDone: (updatedCount: number) => Promise<void> | void;
    onClose: () => void;
  } = $props();

  let selectedPluginNames = $state<Set<string>>(new Set());
  let resultsByTrack = $state<Record<number, RecognizeTrackResult[]>>({});
  let activeCandidateByTrack = $state<Record<number, string>>({});
  let checkedTrackIds = $state<Set<number>>(new Set());

  let applyTitle = $state(true);
  let applyArtist = $state(true);
  let applyAlbum = $state(true);
  let applyYear = $state(true);

  let running = $state(false);
  let hasRun = $state(false);
  let totalTasks = $state(0);
  let completedTasks = $state(0);
  let runError = $state<string | null>(null);

  let applying = $state(false);
  let applyError = $state<string | null>(null);
  let abortCtrl: AbortController | null = null;

  $effect(() => {
    // Select all configured recognition plugins by default on mount
    if (selectedPluginNames.size === 0 && plugins.length > 0) {
      selectedPluginNames = new Set(plugins.map((p) => p.name));
    }
  });

  function togglePlugin(name: string) {
    if (running) return;
    const next = new Set(selectedPluginNames);
    if (next.has(name)) next.delete(name);
    else next.add(name);
    selectedPluginNames = next;
  }

  function matchedCandidates(trackId: number): RecognizeTrackResult[] {
    return (resultsByTrack[trackId] ?? []).filter((r) => r.matched);
  }

  function activeMatch(trackId: number): RecognizeTrackResult | null {
    const cands = matchedCandidates(trackId);
    if (!cands.length) return null;
    const chosen = activeCandidateByTrack[trackId];
    return cands.find((c) => c.plugin_name === chosen) ?? cands[0];
  }

  function hasAnyResult(trackId: number): boolean {
    return (resultsByTrack[trackId]?.length ?? 0) > 0;
  }

  function selectCandidate(trackId: number, pluginName: string) {
    activeCandidateByTrack = { ...activeCandidateByTrack, [trackId]: pluginName };
    if (!checkedTrackIds.has(trackId)) {
      const next = new Set(checkedTrackIds);
      next.add(trackId);
      checkedTrackIds = next;
    }
  }

  function toggleTrack(trackId: number) {
    const next = new Set(checkedTrackIds);
    if (next.has(trackId)) next.delete(trackId);
    else next.add(trackId);
    checkedTrackIds = next;
  }

  const matchedTrackCount = $derived(
    tracks.filter((t) => matchedCandidates(t.id).length > 0).length,
  );

  const progressPct = $derived(
    totalTasks > 0 ? Math.min(100, Math.round((completedTasks / totalTasks) * 100)) : 0,
  );

  async function startRecognition() {
    if (running || selectedPluginNames.size === 0 || tracks.length === 0) return;
    running = true;
    hasRun = true;
    runError = null;
    applyError = null;
    resultsByTrack = {};
    activeCandidateByTrack = {};
    checkedTrackIds = new Set();
    completedTasks = 0;
    totalTasks = tracks.length * selectedPluginNames.size;

    abortCtrl = new AbortController();
    try {
      await api.recognizeTracks(
        Array.from(selectedPluginNames),
        tracks.map((t) => t.id),
        (ev) => {
          if (ev.type === 'start') {
            totalTasks = ev.total_tasks;
          } else if (ev.type === 'result') {
            completedTasks += 1;
            const prev = resultsByTrack[ev.track_id] ?? [];
            resultsByTrack = {
              ...resultsByTrack,
              [ev.track_id]: [...prev, ev],
            };
            if (ev.matched) {
              if (!activeCandidateByTrack[ev.track_id]) {
                activeCandidateByTrack = {
                  ...activeCandidateByTrack,
                  [ev.track_id]: ev.plugin_name,
                };
              }
              if (!checkedTrackIds.has(ev.track_id)) {
                const next = new Set(checkedTrackIds);
                next.add(ev.track_id);
                checkedTrackIds = next;
              }
            }
          }
        },
        abortCtrl.signal,
      );
    } catch (e: any) {
      if (e?.name !== 'AbortError') {
        runError = 'Failed to run audio recognition.';
      }
    } finally {
      running = false;
      abortCtrl = null;
    }
  }

  function stopRecognition() {
    abortCtrl?.abort();
  }

  function handleClose() {
    abortCtrl?.abort();
    onClose();
  }

  async function applySelected() {
    if (applying || running) return;
    const toApply = tracks
      .filter((t) => checkedTrackIds.has(t.id))
      .map((t) => ({ track: t, match: activeMatch(t.id) }))
      .filter(
        (x): x is { track: TrackDto; match: RecognizeTrackResult } => x.match !== null,
      );

    if (!toApply.length) {
      handleClose();
      return;
    }

    applying = true;
    applyError = null;
    try {
      let updated = 0;
      for (const { track, match } of toApply) {
        const body: Record<string, unknown> = {};
        if (applyTitle && match.title) body.title = match.title;
        if (applyArtist && match.artist) body.artist = match.artist;
        if (applyAlbum && match.album) body.album = match.album;
        if (applyYear && match.year != null) body.year = match.year;
        if (match.track_number != null && !track.track_number) {
          body.track_number = match.track_number;
        }
        if (Object.keys(body).length > 0) {
          await api.editTrack(track.id, body);
          updated += 1;
        }
      }
      await onDone(updated);
    } catch {
      applyError = 'Failed to update one or more tracks.';
      applying = false;
    }
  }
</script>

<ModalShell
  title={`Identify Track${tracks.length === 1 ? '' : `s (${tracks.length})`}`}
  wide={true}
  isDirty={running || applying || checkedTrackIds.size > 0}
  disableClose={applying}
  onClose={handleClose}
>
  {#snippet subtitle()}
    Local audio fingerprinting across configured recognition plugins
  {/snippet}

  <div class="rec-controls">
    <div class="rec-plugins">
      {#each plugins as p (p.name)}
        <label class="plugin-chip" class:selected={selectedPluginNames.has(p.name)}>
          <input
            type="checkbox"
            checked={selectedPluginNames.has(p.name)}
            disabled={running || applying}
            onchange={() => togglePlugin(p.name)}
          />
          <span>{p.display_name || p.name}</span>
        </label>
      {/each}
    </div>
    <div class="rec-run-actions">
      {#if running}
        <button type="button" class="pill-btn danger" onclick={stopRecognition}>Stop</button>
      {:else}
        <button
          type="button"
          class="pill-btn primary"
          disabled={applying || selectedPluginNames.size === 0}
          onclick={startRecognition}
        >
          {hasRun ? 'Re-identify' : 'Identify'}
        </button>
      {/if}
    </div>
  </div>

  {#if hasRun}
    <div class="rec-progress">
      <div class="rec-progress-bar">
        <div class="rec-progress-fill" style={`width:${progressPct}%`}></div>
      </div>
      <div class="rec-progress-text tabular">
        {#if running}
          Checking… {completedTasks} / {totalTasks} · {matchedTrackCount} matched
        {:else}
          Done · {matchedTrackCount} of {tracks.length} matched
        {/if}
      </div>
    </div>
  {/if}

  {#if runError}
    <p class="modal-error">{runError}</p>
  {/if}
  {#if applyError}
    <p class="modal-error">{applyError}</p>
  {/if}

  <div class="rec-list">
    {#each tracks as tr (tr.id)}
      {@const cands = matchedCandidates(tr.id)}
      {@const best = activeMatch(tr.id)}
      {@const pending = running && !hasAnyResult(tr.id)}
      <div class="rec-row" class:matched={Boolean(best)} class:unmatched={hasRun && !running && !best}>
        <input
          type="checkbox"
          checked={checkedTrackIds.has(tr.id)}
          disabled={applying || !best}
          onchange={() => toggleTrack(tr.id)}
        />
        <div class="rec-row-body">
          <div class="rec-current">
            <span class="rec-cur-title">{trackDisplayTitle(tr)}</span>
            {#if tr.artist_name || tr.album_title}
              <span class="rec-cur-sub">
                {[tr.artist_name, tr.album_title].filter(Boolean).join(' · ')}
              </span>
            {/if}
          </div>

          {#if best}
            <div class="rec-match">
              <span class="rec-arrow">→</span>
              <span class="rec-prop-title">{best.title || '(no title)'}</span>
              {#if best.artist}
                <span class="rec-sep">by</span>
                <span class="rec-prop-artist">{best.artist}</span>
              {/if}
              {#if best.album}
                <span class="rec-sep">·</span>
                <span class="rec-prop-album">
                  {best.album}{best.year ? ` (${best.year})` : ''}
                </span>
              {:else if best.year}
                <span class="rec-sep">({best.year})</span>
              {/if}
              {#if best.permalink}
                <a
                  class="plugin-link"
                  href={best.permalink}
                  target="_blank"
                  rel="noopener noreferrer"
                  onclick={(e) => e.stopPropagation()}
                >
                  ↗
                </a>
              {/if}
            </div>
            <div class="rec-sources">
              {#each cands as c (c.plugin_name)}
                <button
                  type="button"
                  class="source-pill"
                  class:active={best.plugin_name === c.plugin_name}
                  onclick={() => selectCandidate(tr.id, c.plugin_name)}
                >
                  {c.plugin_display_name}{c.confidence != null ? ` ${Math.round(c.confidence * 100)}%` : ''}
                </button>
              {/each}
            </div>
          {:else if pending}
            <div class="rec-status">Fingerprinting…</div>
          {:else if hasRun}
            <div class="rec-status">No match found</div>
          {/if}
        </div>
      </div>
    {/each}
  </div>

  {#if matchedTrackCount > 0}
    <div class="rec-fields">
      <span class="rec-fields-label">Apply fields:</span>
      <label><input type="checkbox" bind:checked={applyTitle} disabled={applying} /> Title</label>
      <label><input type="checkbox" bind:checked={applyArtist} disabled={applying} /> Artist</label>
      <label><input type="checkbox" bind:checked={applyAlbum} disabled={applying} /> Album</label>
      <label><input type="checkbox" bind:checked={applyYear} disabled={applying} /> Year</label>
    </div>
  {/if}

  <div class="modal-actions">
    <button type="button" class="pill-btn" disabled={applying} onclick={handleClose}>Cancel</button>
    <button
      type="button"
      class="pill-btn primary"
      disabled={running || applying || checkedTrackIds.size === 0}
      onclick={applySelected}
    >
      {applying ? 'Applying…' : `Apply${checkedTrackIds.size ? ` (${checkedTrackIds.size})` : ''}`}
    </button>
  </div>
</ModalShell>

<style>
  .rec-controls {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
    margin-bottom: 10px;
  }
  .rec-plugins {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .plugin-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 5px 10px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-canvas);
    font-size: 0.84rem;
    cursor: pointer;
    user-select: none;
  }
  .plugin-chip.selected {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 12%, var(--bg-canvas));
  }
  .plugin-chip input {
    accent-color: var(--accent);
  }
  .rec-progress {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin-bottom: 10px;
  }
  .rec-progress-bar {
    height: 6px;
    border-radius: 999px;
    background: var(--border-subtle);
    overflow: hidden;
  }
  .rec-progress-fill {
    height: 100%;
    background: var(--accent);
    transition: width 150ms ease;
  }
  .rec-progress-text {
    font-size: 0.8rem;
    color: var(--text-secondary);
  }
  .rec-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 48vh;
    overflow-y: auto;
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    padding: 8px;
    background: var(--bg-canvas);
  }
  .rec-row {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 8px;
    border-radius: 8px;
  }
  .rec-row.matched {
    background: color-mix(in srgb, var(--accent) 5%, transparent);
  }
  .rec-row.unmatched {
    opacity: 0.65;
  }
  .rec-row input[type='checkbox'] {
    width: 16px;
    height: 16px;
    flex: 0 0 16px;
    margin: 2px 0 0;
    accent-color: var(--accent);
  }
  .rec-row-body {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
    flex: 1;
  }
  .rec-current {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 6px;
  }
  .rec-cur-title {
    font-weight: 600;
    font-size: 0.9rem;
    word-break: break-word;
  }
  .rec-cur-sub {
    font-size: 0.8rem;
    color: var(--text-secondary);
  }
  .rec-match {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 5px;
    font-size: 0.84rem;
  }
  .rec-arrow,
  .rec-sep {
    color: var(--text-secondary);
  }
  .rec-prop-title {
    font-weight: 600;
    color: var(--text-primary);
  }
  .rec-prop-artist {
    font-weight: 500;
    color: var(--text-primary);
  }
  .rec-prop-album {
    color: var(--text-secondary);
  }
  .rec-sources {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    margin-top: 2px;
  }
  .source-pill {
    padding: 2px 8px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    font-size: 0.74rem;
    cursor: pointer;
  }
  .source-pill.active {
    border-color: var(--accent);
    background: var(--accent);
    color: #fff;
  }
  .rec-status {
    font-size: 0.8rem;
    font-style: italic;
    color: var(--text-secondary);
  }
  .rec-fields {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px;
    margin-top: 10px;
    font-size: 0.84rem;
  }
  .rec-fields-label {
    color: var(--text-secondary);
    font-weight: 500;
  }
  .rec-fields label {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
  }
  .rec-fields input {
    accent-color: var(--accent);
  }
</style>

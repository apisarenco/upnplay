<script lang="ts">
  import type { TrackInfoDto } from '../api';
  import ModalShell from './ModalShell.svelte';

  let {
    info,
    loading = false,
    error = null,
    formatDuration,
    onClose,
  }: {
    info: TrackInfoDto | null;
    loading?: boolean;
    error?: string | null;
    formatDuration: (ms: number) => string;
    onClose: () => void;
  } = $props();

  const cdLabel = $derived(
    info
      ? [
          info.disc_number != null ? `Disc ${info.disc_number}` : null,
          info.disc_subtitle?.trim() || null,
        ]
          .filter(Boolean)
          .join(' — ') || '—'
      : '—',
  );

  const sampleRateLabel = $derived(
    info?.sample_rate != null ? `${(info.sample_rate / 1000).toFixed(info.sample_rate % 1000 === 0 ? 0 : 1)} kHz` : null,
  );
</script>

<ModalShell title="Track Info" wide={true} {onClose}>
  {#if loading}
    <p class="modal-desc">Loading track info…</p>
  {:else if error}
    <p class="modal-error">{error}</p>
  {:else if info}
    <dl class="track-info-grid">
      <dt>Title</dt>
      <dd>{info.title}</dd>

      {#if info.display_title?.trim()}
        <dt>Display title</dt>
        <dd>{info.display_title}</dd>
      {/if}

      <dt>Artist</dt>
      <dd>{info.artist_name}</dd>

      <dt>Album</dt>
      <dd>{info.album_title}</dd>

      <dt>CD</dt>
      <dd>{cdLabel}</dd>

      <dt>Format</dt>
      <dd>{info.codec.toUpperCase()}</dd>

      <dt>Bitrate</dt>
      <dd>{info.bitrate_kbps != null ? `${info.bitrate_kbps} kbps` : '—'}</dd>

      <dt>Length</dt>
      <dd>{formatDuration(info.duration_ms)}</dd>

      {#if sampleRateLabel}
        <dt>Sample rate</dt>
        <dd>{sampleRateLabel}</dd>
      {/if}

      <dt>Location</dt>
      <dd class="file-path">{info.file_path}</dd>
    </dl>
  {/if}

  <div class="modal-actions">
    <button type="button" class="pill-btn primary" onclick={onClose}>Close</button>
  </div>
</ModalShell>

<style>
  .track-info-grid {
    display: grid;
    grid-template-columns: 110px minmax(0, 1fr);
    gap: 8px 14px;
    margin: 4px 0 8px;
    font-size: 0.9rem;
  }
  .track-info-grid dt {
    color: var(--text-secondary);
    font-weight: 600;
  }
  .track-info-grid dd {
    margin: 0;
    color: var(--text-primary);
    word-break: break-word;
  }
  .track-info-grid dd.file-path {
    font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
    font-size: 0.8rem;
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    padding: 6px 8px;
    user-select: all;
  }
  @media (max-width: 520px) {
    .track-info-grid {
      grid-template-columns: 1fr;
      gap: 2px 0;
    }
    .track-info-grid dt {
      margin-top: 6px;
    }
  }
</style>

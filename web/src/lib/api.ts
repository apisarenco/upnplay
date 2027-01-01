export interface FeaturesConfig {
  upnp_media_server: boolean;
  upnp_control_point: boolean;
  playlists: boolean;
  favorites: boolean;
  search: boolean;
  stream_counts: boolean;
  transcoding: boolean;
  deduplication: boolean;
  plugins: boolean;
  inotify: boolean;
  admin_ui: boolean;
  tag_writeback: boolean;
}

export interface UiConfig {
  friendly_name: string;
  library_id: string;
  default_theme: 'system' | 'light' | 'dark';
  default_view: 'tiles' | 'rows';
  tabs: string[];
  features: FeaturesConfig;
  username: string;
  role: 'admin' | 'user' | 'anonymous';
  is_authenticated: boolean;
  is_admin: boolean;
  has_users: boolean;
  auth_required: boolean;
}

export interface ArtistDto {
  id: number;
  name: string;
  sort_name: string;
  art_id: number | null;
  logo_art_id?: number | null;
  show_name_with_logo?: boolean;
  album_count: number;
  track_count: number;
  total_duration_ms: number;
  stream_count: number;
  is_favorite: boolean;
}

export interface AlbumDto {
  id: number;
  title: string;
  sort_name: string;
  artist_id: number | null;
  artist_name: string;
  year: number | null;
  release_date: string | null;
  release_country: string | null;
  label: string | null;
  catalog_number: string | null;
  release_format: 'CD' | 'LP' | 'Digital' | null;
  is_variant: boolean;
  art_id: number | null;
  track_count: number;
  total_duration_ms: number;
  stream_count: number;
  is_compilation: boolean;
  is_favorite: boolean;
}

export interface TrackArtistRef {
  id: number;
  name: string;
}

export interface TrackDto {
  id: number;
  title: string;
  display_title: string | null;
  artist_id: number | null;
  artist_name: string;
  additional_artists: TrackArtistRef[];
  album_id: number | null;
  album_title: string;
  album_artist: string | null;
  year: number | null;
  disc_number: number | null;
  disc_subtitle: string | null;
  track_number: number | null;
  duration_ms: number;
  codec: string;
  sample_rate: number | null;
  bit_depth: number | null;
  bitrate_kbps: number | null;
  art_id: number | null;
  stream_count: number;
  is_placeholder: boolean;
  dangling: boolean;
  is_favorite: boolean;
  has_duplicates: boolean;
  has_cleared_duplicates: boolean;
}

export interface TrackInfoDto {
  id: number;
  title: string;
  display_title: string | null;
  artist_name: string;
  album_title: string;
  disc_number: number | null;
  disc_subtitle: string | null;
  track_number: number | null;
  codec: string;
  bitrate_kbps: number | null;
  duration_ms: number;
  sample_rate: number | null;
  bit_depth: number | null;
  size_bytes: number;
  file_path: string;
}

export interface PlaylistDto {
  id: number;
  title: string;
  owner_username: string;
  is_owner: boolean;
  share_token: string | null;
  art_id: number | null;
  track_count: number;
  total_duration_ms: number;
  stream_count: number;
  is_favorite: boolean;
}

export interface SharePlaylistResp {
  share_token: string;
  share_path: string;
}

export interface PluginInputField {
  key: string;
  label: string;
  kind: string;
  placeholder?: string | null;
  help?: string | null;
}

export interface PluginActionDef {
  id: string;
  label: string;
  kind: string;
  description?: string | null;
}

export interface PluginTrackMatchDto {
  track_id: number;
  current_title: string;
  current_disc_number: number | null;
  current_track_number: number | null;
  proposed_title: string | null;
  proposed_disc_number: number | null;
  proposed_track_number: number | null;
  proposed_disc_subtitle: string | null;
  similarity: number;
  matched: boolean;
  changed: boolean;
}

export interface PluginAlbumMetadataPreviewDto {
  current_title: string;
  proposed_title: string | null;
  current_year: number | null;
  proposed_year: number | null;
  current_label: string | null;
  proposed_label: string | null;
  current_release_date: string | null;
  proposed_release_date: string | null;
  current_release_country: string | null;
  proposed_release_country: string | null;
  current_catalog_number: string | null;
  proposed_catalog_number: string | null;
  current_release_format: string | null;
  proposed_release_format: string | null;
  current_description: string | null;
  proposed_description: string | null;
  current_genres: string[];
  proposed_genres: string[];
  changed: boolean;
}

export interface DigitalTwinMemberDto {
  track_id: number;
  media_file_id: number;
  title: string;
  artist: string;
  album: string;
  disc_number: number | null;
  track_number: number | null;
  relative_path: string;
  media_folder_id: string;
  is_placeholder: boolean;
  in_selection: boolean;
}

export interface DigitalTwinGroupDto {
  effective_file_id: number;
  canonical_path: string;
  codec: string;
  bitrate_kbps: number | null;
  duration_ms: number;
  members: DigitalTwinMemberDto[];
}

export interface PreviewTwinsResp {
  groups: DigitalTwinGroupDto[];
  skipped_unique_count: number;
}

export interface PluginTrackAlbumMatchDto {
  track_id: number;
  track_title: string;
  artist_name: string;
  current_album: string;
  proposed_album: string | null;
  proposed_year: number | null;
  permalink: string | null;
  matched: boolean;
  changed: boolean;
}

export interface PluginTrackAlbumPreviewDto {
  plugin_name: string;
  plugin_display_name: string;
  action_id: string;
  action_label: string;
  matches: PluginTrackAlbumMatchDto[];
}

export interface RecognizePluginMeta {
  name: string;
  display_name: string;
}

export interface RecognizeTrackResult {
  track_id: number;
  plugin_name: string;
  plugin_display_name: string;
  matched: boolean;
  title: string | null;
  artist: string | null;
  album: string | null;
  year: number | null;
  track_number: number | null;
  confidence: number | null;
  permalink: string | null;
  error: string | null;
}

export type RecognizeTrackEvent =
  | {
      type: 'start';
      total_tasks: number;
      total_tracks: number;
      plugins: RecognizePluginMeta[];
    }
  | ({ type: 'result' } & RecognizeTrackResult)
  | { type: 'done' };

export interface PluginTrackSyncPreviewDto {
  plugin_name: string;
  plugin_display_name: string;
  action_id: string;
  action_label: string;
  permalink: string | null;
  matched: boolean;
  album: PluginAlbumMetadataPreviewDto | null;
  remote_track_count: number;
  matches: PluginTrackMatchDto[];
}

export interface PluginInfo {
  name: string;
  display_name?: string | null;
  description?: string | null;
  version: string;
  capabilities: string[];
  provides?: Record<string, string[]>;
  inputs?: Record<string, PluginInputField[]>;
  actions?: Record<string, PluginActionDef[]>;
}

export interface PluginPermalinkDto {
  plugin_name: string;
  permalink: string;
}

export interface EntityPluginDataDto {
  plugin_name: string;
  input: Record<string, string>;
  resolved: Record<string, string>;
  permalink: string | null;
}

export interface ArtCandidateDto {
  id: string;
  label: string;
  source: string;
  mime: string;
}

export interface PluginArtOptionDto {
  url: string | null;
  data_url: string | null;
  preview_url: string | null;
  label: string | null;
  width: number | null;
  height: number | null;
  likes: number | null;
}

export interface QueryPluginArtResp {
  found: boolean;
  art_url: string | null;
  data_url: string | null;
  permalink: string | null;
  options: PluginArtOptionDto[];
}

export interface ArtistDetailDto {
  artist: ArtistDto;
  bio: string | null;
  country: string | null;
  active_years: string | null;
  genres: string[];
  permalinks: PluginPermalinkDto[];
  top_tracks: TrackDto[];
  albums: AlbumDto[];
}

export interface AlbumDetailDto {
  album: AlbumDto;
  description: string | null;
  label: string | null;
  release_date: string | null;
  genres: string[];
  permalinks: PluginPermalinkDto[];
  tracks: TrackDto[];
  other_albums: AlbumDto[];
}

export interface PlaylistTrackEntryDto extends TrackDto {
  entry_id: number;
  position: number;
}

export interface PlaylistDetailDto {
  playlist: PlaylistDto;
  tracks: PlaylistTrackEntryDto[];
}

export interface SearchResultDto {
  artists: ArtistDto[];
  albums: AlbumDto[];
  tracks: TrackDto[];
  playlists: PlaylistDto[];
}

export interface FileDirectoryDto {
  name: string;
  folder_id: string;
  path: string;
  track_count: number;
}

export interface FileBreadcrumbDto {
  name: string;
  folder_id: string | null;
  path: string;
}

export interface FilesListingDto {
  folder_id: string | null;
  path: string;
  breadcrumbs: FileBreadcrumbDto[];
  directories: FileDirectoryDto[];
  tracks: TrackDto[];
}

export interface FileDirRef {
  folder_id: string;
  path: string;
}

export interface MediaRenderer {
  id: string;
  friendly_name: string;
  playing: boolean;
  volume: number;
  muted: boolean;
}

export interface DuplicateMemberDto {
  track_id: number;
  title: string;
  artist_id: number | null;
  artist: string;
  album_id: number | null;
  album: string;
  relative_path: string;
  media_folder_id: string;
  codec: string;
  sample_rate: number | null;
  bit_depth: number | null;
  bitrate_kbps: number | null;
  duration_ms: number;
  quality_tier: number;
  metadata_score: number;
  plugin_match_count: number;
  art_id: number | null;
  is_placeholder: boolean;
  trash_exists: boolean;
}

export interface DuplicateGroupDto {
  id: number;
  status: string;
  winner_track_id: number | null;
  similarity_score: number;
  members: DuplicateMemberDto[];
}

export interface MergeConflict {
  conflict: true;
  entity_type: 'artist' | 'album';
  target_id: number;
  target_name: string;
}

export interface DeleteEntityResp {
  deleted_tracks: number;
  deleted_albums: number;
  deleted_artists: number;
}

export interface EditEntityResp {
  id: number;
  merged: boolean;
}

export class ApiError extends Error {
  status: number;
  retryAfter?: number;
  data?: unknown;

  constructor(status: number, message: string, retryAfter?: number, data?: unknown) {
    super(message);
    this.status = status;
    this.retryAfter = retryAfter;
    this.data = data;
  }
}

let onUnauthorizedCb: (() => void) | null = null;

export function setOnUnauthorized(cb: (() => void) | null) {
  onUnauthorizedCb = cb;
}

async function req<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, {
    credentials: 'same-origin',
    headers: init?.body instanceof FormData ? undefined : { 'Content-Type': 'application/json' },
    ...init,
  });
  if (!res.ok) {
    if (
      res.status === 401 &&
      onUnauthorizedCb &&
      url !== '/api/auth/login' &&
      url !== '/api/admin/login'
    ) {
      onUnauthorizedCb();
    }
    const retryHeader = res.headers.get('Retry-After');
    const retryAfter = retryHeader ? Number.parseInt(retryHeader, 10) : undefined;
    let data: unknown = undefined;
    try {
      const ct = res.headers.get('Content-Type') ?? '';
      if (ct.includes('application/json')) {
        data = await res.json();
      }
    } catch {
      // Ignore non-JSON error body
    }
    throw new ApiError(
      res.status,
      `${res.status} ${res.statusText}`,
      Number.isFinite(retryAfter) ? retryAfter : undefined,
      data,
    );
  }
  if (res.status === 204 || res.status === 202) {
    return undefined as unknown as T;
  }
  return res.json();
}

export const api = {
  uiConfig: () => req<UiConfig>('/api/ui-config'),
  albums: (sort = 'title', dir = 'asc') =>
    req<AlbumDto[]>(`/api/albums?sort=${encodeURIComponent(sort)}&dir=${dir}`),
  album: (id: number) => req<AlbumDetailDto>(`/api/albums/${id}`),
  artists: (sort = 'name', dir = 'asc') =>
    req<ArtistDto[]>(`/api/artists?sort=${encodeURIComponent(sort)}&dir=${dir}`),
  artist: (id: number) => req<ArtistDetailDto>(`/api/artists/${id}`),
  artistTracks: (id: number, sort = 'streams', dir = 'desc') =>
    req<TrackDto[]>(`/api/artists/${id}/tracks?sort=${encodeURIComponent(sort)}&dir=${dir}`),
  tracks: (sort = 'title', dir = 'asc') =>
    req<TrackDto[]>(`/api/tracks?sort=${encodeURIComponent(sort)}&dir=${dir}`),
  files: (folder?: string | null, path = '', sort = 'title', dir = 'asc') => {
    const params = new URLSearchParams({ sort, dir });
    if (folder) params.set('folder', folder);
    if (path) params.set('path', path);
    return req<FilesListingDto>(`/api/files?${params.toString()}`);
  },
  filesTracks: (directories: FileDirRef[], sort = 'title', dir = 'asc') =>
    req<TrackDto[]>('/api/files/tracks', {
      method: 'POST',
      body: JSON.stringify({ directories, sort, dir }),
    }),
  markPlayed: (id: number) => req<void>(`/api/tracks/${id}/played`, { method: 'POST' }),
  trackInfo: (id: number) => req<TrackInfoDto>(`/api/tracks/${id}/info`),
  search: (q: string) => req<SearchResultDto>(`/api/search?q=${encodeURIComponent(q)}`),
  refresh: () => req<void>('/api/scan/refresh', { method: 'POST' }),

  playlists: (sort = 'title', dir = 'asc') =>
    req<PlaylistDto[]>(`/api/playlists?sort=${encodeURIComponent(sort)}&dir=${dir}`),
  playlist: (id: number) => req<PlaylistDetailDto>(`/api/playlists/${id}`),
  sharedPlaylist: (token: string) =>
    req<PlaylistDetailDto>(`/api/playlists/shared/${encodeURIComponent(token)}`),
  createPlaylist: (title: string) =>
    req<{ id: number }>('/api/playlists', { method: 'POST', body: JSON.stringify({ title }) }),
  renamePlaylist: (id: number, title: string) =>
    req<void>(`/api/playlists/${id}`, { method: 'PATCH', body: JSON.stringify({ title }) }),
  deletePlaylist: (id: number) => req<void>(`/api/playlists/${id}`, { method: 'DELETE' }),
  sharePlaylist: (id: number, regenerate = false) =>
    req<SharePlaylistResp>(`/api/playlists/${id}/share`, {
      method: 'POST',
      body: JSON.stringify({ regenerate }),
    }),
  revokePlaylistShare: (id: number) =>
    req<void>(`/api/playlists/${id}/share`, { method: 'DELETE' }),
  uploadPlaylistArt: (id: number, file: File) => {
    const fd = new FormData();
    fd.append('file', file);
    return req<void>(`/api/playlists/${id}/art`, { method: 'POST', body: fd });
  },
  savePlaylistArtFromSource: (
    id: number,
    source: { kind: 'url'; url: string } | { kind: 'data_url'; data_url: string },
  ) =>
    req<void>(`/api/playlists/${id}/art/from-source`, {
      method: 'POST',
      body: JSON.stringify(source),
    }),
  addPlaylistTracks: (id: number, track_ids: number[]) =>
    req<void>(`/api/playlists/${id}/tracks`, { method: 'POST', body: JSON.stringify({ track_ids }) }),
  removePlaylistTrack: (id: number, entryId: number) =>
    req<void>(`/api/playlists/${id}/tracks/${entryId}`, { method: 'DELETE' }),

  favorites: () => req<SearchResultDto>('/api/favorites'),
  setFavorite: (type: string, id: number, fav: boolean) =>
    req<void>(`/api/favorites/${type}/${id}`, { method: fav ? 'PUT' : 'DELETE' }),

  renderers: () => req<MediaRenderer[]>('/api/cast/renderers'),
  castStatus: (rid: string) =>
    req<{
      transport_state: string;
      position_ms: number | null;
      duration_ms: number | null;
      volume: number;
      muted: boolean;
    }>(`/api/cast/${encodeURIComponent(rid)}/status`),
  castSession: (rid: string) =>
    req<{
      queue: TrackDto[];
      queue_index: number;
      status: {
        transport_state: string;
        position_ms: number | null;
        duration_ms: number | null;
        volume: number;
        muted: boolean;
      } | null;
    }>(`/api/cast/${encodeURIComponent(rid)}/session`),
  castPlayQueue: (rid: string, track_ids: number[], start_index = 0) =>
    req<void>(`/api/cast/${encodeURIComponent(rid)}/play-queue`, {
      method: 'POST',
      body: JSON.stringify({ track_ids, start_index }),
    }),
  castQueueNext: (rid: string, track_ids: number[]) =>
    req<void>(`/api/cast/${encodeURIComponent(rid)}/queue/next`, {
      method: 'POST',
      body: JSON.stringify({ track_ids }),
    }),
  castQueueAppend: (rid: string, track_ids: number[]) =>
    req<void>(`/api/cast/${encodeURIComponent(rid)}/queue/append`, {
      method: 'POST',
      body: JSON.stringify({ track_ids }),
    }),
  castAction: (rid: string, action: 'play' | 'pause' | 'next' | 'prev') =>
    req<void>(`/api/cast/${encodeURIComponent(rid)}/${action}`, { method: 'POST' }),
  castSeek: (rid: string, position_ms: number) =>
    req<void>(`/api/cast/${encodeURIComponent(rid)}/seek`, {
      method: 'POST',
      body: JSON.stringify({ position_ms }),
    }),
  castVolume: (rid: string, volume: number, muted?: boolean) =>
    req<void>(`/api/cast/${encodeURIComponent(rid)}/volume`, {
      method: 'POST',
      body: JSON.stringify({ volume, muted }),
    }),

  login: (username: string, password: string) =>
    req<void>('/api/auth/login', { method: 'POST', body: JSON.stringify({ username, password }) }),
  logout: () => req<void>('/api/auth/logout', { method: 'POST' }),
  adminPlugins: () => req<PluginInfo[]>('/api/admin/plugins'),
  entityPluginData: (entityType: 'artist' | 'album' | 'track', id: number) =>
    req<EntityPluginDataDto[]>(`/api/admin/${entityType}/${id}/plugin-data`),
  editTrack: (id: number, data: Record<string, unknown>) =>
    req<void>(`/api/admin/tracks/${id}`, { method: 'PATCH', body: JSON.stringify(data) }),
  deleteTrack: (id: number, confirm_name: string) =>
    req<DeleteEntityResp>(`/api/admin/tracks/${id}`, {
      method: 'DELETE',
      body: JSON.stringify({ confirm_name }),
    }),
  editAlbum: (id: number, data: Record<string, unknown>) =>
    req<EditEntityResp>(`/api/admin/albums/${id}`, { method: 'PATCH', body: JSON.stringify(data) }),
  deleteAlbum: (id: number, confirm_name: string) =>
    req<DeleteEntityResp>(`/api/admin/albums/${id}`, {
      method: 'DELETE',
      body: JSON.stringify({ confirm_name }),
    }),
  albumMergeCandidates: (albumId: number) =>
    req<AlbumDto[]>(`/api/admin/albums/${albumId}/merge-candidates`),
  mergeAlbums: (
    target_album_id: number,
    source_album_ids: number[],
    mark_as_compilation: boolean,
  ) =>
    req<{ id: number; merged_count: number; is_compilation: boolean }>('/api/admin/albums/merge', {
      method: 'POST',
      body: JSON.stringify({ target_album_id, source_album_ids, mark_as_compilation }),
    }),
  editAlbumDisc: (albumId: number, discNumber: number, subtitle: string) =>
    req<void>(`/api/admin/albums/${albumId}/discs/${discNumber}`, {
      method: 'PATCH',
      body: JSON.stringify({ subtitle }),
    }),
  runAlbumPluginAction: (albumId: number, plugin_name: string, action_id: string) =>
    req<PluginTrackSyncPreviewDto>(`/api/admin/albums/${albumId}/plugin-action`, {
      method: 'POST',
      body: JSON.stringify({ plugin_name, action_id }),
    }),
  applyAlbumTrackUpdates: (
    albumId: number,
    updates: Array<{
      track_id: number;
      title?: string | null;
      disc_number?: number | null;
      track_number?: number | null;
      disc_subtitle?: string | null;
    }>,
    album?: {
      title?: string | null;
      year?: number | null;
      label?: string | null;
      release_date?: string | null;
      release_country?: string | null;
      catalog_number?: string | null;
      release_format?: string | null;
      description?: string | null;
      genres?: string[] | null;
    } | null,
  ) =>
    req<{ updated: number; album_updated?: boolean }>(`/api/admin/albums/${albumId}/apply-track-updates`, {
      method: 'POST',
      body: JSON.stringify({ album: album ?? null, updates }),
    }),
  editArtist: (id: number, data: Record<string, unknown>) =>
    req<EditEntityResp>(`/api/admin/artists/${id}`, { method: 'PATCH', body: JSON.stringify(data) }),
  uploadArt: (entityType: string, id: number, file: File) => {
    const fd = new FormData();
    fd.append('file', file);
    return req<void>(`/api/admin/${entityType}/${id}/art`, { method: 'POST', body: fd });
  },
  uploadArtistLogo: (id: number, file: File) => {
    const fd = new FormData();
    fd.append('file', file);
    return req<void>(`/api/admin/artists/${id}/logo`, { method: 'POST', body: fd });
  },
  deleteArtistLogo: (id: number) =>
    req<void>(`/api/admin/artists/${id}/logo`, { method: 'DELETE' }),
  saveArtistLogoFromUrl: (id: number, url: string) =>
    req<void>(`/api/admin/artists/${id}/logo/from-url`, {
      method: 'POST',
      body: JSON.stringify({ url }),
    }),
  queryPluginArtistLogo: (id: number, pluginName: string) =>
    req<QueryPluginArtResp>(
      `/api/admin/artists/${id}/logo/query-plugin`,
      { method: 'POST', body: JSON.stringify({ plugin_name: pluginName }) },
    ),
  artCandidates: (entityType: string, id: number) =>
    req<ArtCandidateDto[]>(`/api/admin/${entityType}/${id}/art-candidates`),
  artCandidatePreviewUrl: (candidateId: string) =>
    `/api/admin/art/candidate?id=${encodeURIComponent(candidateId)}`,
  artProxyUrl: (url: string) =>
    `/api/art/proxy?url=${encodeURIComponent(url)}`,
  queryPluginArt: (entityType: string, id: number, plugin_name: string) =>
    req<QueryPluginArtResp>(`/api/admin/${entityType}/${id}/art/query-plugin`, {
      method: 'POST',
      body: JSON.stringify({ plugin_name }),
    }),
  saveArtFromSource: (
    entityType: string,
    id: number,
    source:
      | { kind: 'url'; url: string }
      | { kind: 'candidate'; id: string }
      | { kind: 'data_url'; data_url: string },
  ) =>
    req<void>(`/api/admin/${entityType}/${id}/art/from-source`, {
      method: 'POST',
      body: JSON.stringify(source),
    }),
  rescanEntity: (entityType: 'album' | 'artist', id: number) =>
    req<void>(`/api/admin/${entityType}/${id}/rescan`, { method: 'POST' }),
  rescanEncoding: (entityType: string, id: number, encoding: string) =>
    req<void>(`/api/admin/${entityType}/${id}/rescan-encoding`, {
      method: 'POST',
      body: JSON.stringify({ encoding }),
    }),
  writeTags: (entityType: string, id: number) =>
    req<void>(`/api/admin/${entityType}/${id}/write-tags`, { method: 'POST' }),
  previewTracksPluginAction: (
    plugin_name: string,
    action_id: string,
    track_ids: number[],
  ) =>
    req<PluginTrackAlbumPreviewDto>('/api/admin/tracks/plugin-action/preview', {
      method: 'POST',
      body: JSON.stringify({ plugin_name, action_id, track_ids }),
    }),
  recognizeTracks: async (
    plugin_names: string[],
    track_ids: number[],
    onEvent: (ev: RecognizeTrackEvent) => void,
    signal?: AbortSignal,
  ): Promise<void> => {
    const res = await fetch('/api/admin/tracks/recognize', {
      method: 'POST',
      credentials: 'same-origin',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ plugin_names, track_ids }),
      signal,
    });
    if (!res.ok) {
      throw new ApiError(res.status, `HTTP ${res.status}`);
    }
    if (!res.body) return;
    const reader = res.body.getReader();
    const decoder = new TextDecoder();
    let buffer = '';
    while (true) {
      const { value, done } = await reader.read();
      if (done) break;
      buffer += decoder.decode(value, { stream: true });
      let nl: number;
      while ((nl = buffer.indexOf('\n')) !== -1) {
        const line = buffer.slice(0, nl).trim();
        buffer = buffer.slice(nl + 1);
        if (!line) continue;
        try {
          onEvent(JSON.parse(line) as RecognizeTrackEvent);
        } catch {
          // ignore malformed line
        }
      }
    }
    const trailing = buffer.trim();
    if (trailing) {
      try {
        onEvent(JSON.parse(trailing) as RecognizeTrackEvent);
      } catch {
        // ignore
      }
    }
  },
  previewTrackTwins: (track_ids: number[], scope_track_ids?: number[]) =>
    req<PreviewTwinsResp>('/api/admin/tracks/twins/preview', {
      method: 'POST',
      body: JSON.stringify({
        track_ids,
        ...(scope_track_ids && scope_track_ids.length > 0 ? { scope_track_ids } : {}),
      }),
    }),
  pruneTrackTwins: (delete_track_ids: number[]) =>
    req<DeleteEntityResp>('/api/admin/tracks/twins/prune', {
      method: 'POST',
      body: JSON.stringify({ delete_track_ids }),
    }),
  duplicates: () => req<DuplicateGroupDto[]>('/api/admin/duplicates'),
  rescanDuplicates: () => req<void>('/api/admin/duplicates/rescan', { method: 'POST' }),
  trackDuplicates: (trackId: number) =>
    req<DuplicateGroupDto[]>(`/api/admin/tracks/${trackId}/duplicates`),
  dismissDuplicate: (groupId: number) =>
    req<void>(`/api/admin/duplicates/${groupId}/dismiss`, { method: 'POST' }),
  pruneDuplicate: (
    groupId: number,
    winner_track_id?: number,
    exclude_track_ids?: number[],
  ) =>
    req<void>(`/api/admin/duplicates/${groupId}/prune`, {
      method: 'POST',
      body: JSON.stringify({
        winner_track_id,
        ...(exclude_track_ids && exclude_track_ids.length > 0
          ? { exclude_track_ids }
          : {}),
      }),
    }),
  restoreDuplicateMember: (groupId: number, trackId: number) =>
    req<void>(`/api/admin/duplicates/${groupId}/members/${trackId}/restore`, { method: 'POST' }),
  duplicateCanonicalMember: (groupId: number, trackId: number) =>
    req<void>(`/api/admin/duplicates/${groupId}/members/${trackId}/duplicate`, { method: 'POST' }),
};

let currentLibraryId = '';

export function setLibraryId(id: string) {
  currentLibraryId = id;
}

export type ArtSize = 'tiny' | 'medium' | 'large';

const ART_SIZE_RANK: Record<ArtSize, number> = {
  tiny: 1,
  medium: 2,
  large: 3,
};

const cachedArtSizes = new Map<number, ArtSize>();

export function artUrl(
  artId: number | null,
  size: ArtSize | boolean = 'medium',
  trackCache = true,
): string | null {
  if (!artId) return null;
  const resolved: ArtSize =
    typeof size === 'boolean' ? (size ? 'medium' : 'large') : size;
  if (trackCache) {
    const prev = cachedArtSizes.get(artId);
    if (!prev || ART_SIZE_RANK[resolved] > ART_SIZE_RANK[prev]) {
      cachedArtSizes.set(artId, resolved);
    }
  }
  const params = new URLSearchParams();
  params.set('size', resolved);
  if (currentLibraryId) params.set('v', currentLibraryId);
  return `/api/art/${artId}?${params.toString()}`;
}

export function getBestCachedArtUrl(artId: number | null): string | null {
  if (!artId) return null;
  const size = cachedArtSizes.get(artId) ?? 'medium';
  return artUrl(artId, size, false);
}

export function trackDisplayTitle(
  track: Pick<TrackDto, 'title' | 'display_title'>,
): string {
  const dt = track.display_title?.trim();
  return dt ? dt : track.title;
}

export function formatTrackArtists(
  track: Pick<TrackDto, 'artist_name' | 'additional_artists'>,
): string {
  const names = [track.artist_name, ...(track.additional_artists ?? []).map((a) => a.name)];
  return names.filter((n) => n && n.trim() !== '').join(', ');
}

export function extractReleaseYear(
  al: Pick<AlbumDto, 'year' | 'release_date'>,
): string | number | null {
  if (al.year != null) return al.year;
  const rd = al.release_date?.trim();
  if (!rd) return null;
  const m = rd.match(/\b(\d{4})\b/);
  return m ? m[1] : rd;
}

export function formatAlbumSub(
  al: Pick<AlbumDto, 'year' | 'release_date' | 'release_country' | 'label'>,
): string {
  return [extractReleaseYear(al), al.release_country, al.label]
    .filter((v) => v != null && String(v).trim() !== '')
    .join(' · ');
}

export function formatAlbumRowSub(
  al: Pick<AlbumDto, 'year' | 'release_date' | 'track_count' | 'release_country' | 'label'>,
): string {
  const tracksLabel = `${al.track_count} ${al.track_count === 1 ? 'track' : 'tracks'}`;
  return [extractReleaseYear(al), tracksLabel, al.release_country, al.label]
    .filter((v) => v != null && String(v).trim() !== '')
    .join(' · ');
}

export function formatAlbumReleaseLine(
  al: Pick<
    AlbumDto,
    'year' | 'release_date' | 'release_country' | 'label' | 'catalog_number' | 'release_format'
  >,
): string {
  return [
    extractReleaseYear(al),
    al.release_country,
    al.label,
    al.catalog_number,
    al.release_format,
  ]
    .filter((v) => v != null && String(v).trim() !== '')
    .join(' · ');
}

export function formatDuration(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const rem = s % 60;
  if (h > 0) return `${h}:${String(m).padStart(2, '0')}:${String(rem).padStart(2, '0')}`;
  return `${m}:${String(rem).padStart(2, '0')}`;
}

export function formatTech(t: TrackDto): string {
  const parts = [formatDuration(t.duration_ms), t.codec.toUpperCase()];
  if (t.bitrate_kbps) parts.push(`${t.bitrate_kbps} kbps`);
  else if (t.sample_rate && t.bit_depth) {
    parts.push(`${(t.sample_rate / 1000).toFixed(1)}kHz/${t.bit_depth}b`);
  }
  return parts.join(' · ');
}

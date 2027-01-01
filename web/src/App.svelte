<script lang="ts">
  import { onMount } from 'svelte';
  import { fade, fly } from 'svelte/transition';
  import Icon from './lib/Icon.svelte';
  import MiniPlayer from './lib/MiniPlayer.svelte';
  import ProgressiveArt from './lib/ProgressiveArt.svelte';
  import TrackRow from './lib/TrackRow.svelte';
  import AlbumTile from './lib/components/AlbumTile.svelte';
  import AlbumRow from './lib/components/AlbumRow.svelte';
  import ArtistTile from './lib/components/ArtistTile.svelte';
  import ArtistRow from './lib/components/ArtistRow.svelte';
  import PlaylistTile from './lib/components/PlaylistTile.svelte';
  import QueueDrawer from './lib/components/QueueDrawer.svelte';
  import ContextMenu from './lib/components/ContextMenu.svelte';
  import LoginModal from './lib/modals/LoginModal.svelte';
  import SharePlaylistModal from './lib/modals/SharePlaylistModal.svelte';
  import PlaylistPickerModal from './lib/modals/PlaylistPickerModal.svelte';
  import EditMetadataModal, { type EditModalState } from './lib/modals/EditMetadataModal.svelte';
  import PluginTrackSyncModal from './lib/modals/PluginTrackSyncModal.svelte';
  import BulkDiscModal from './lib/modals/BulkDiscModal.svelte';
  import DeleteConfirmModal from './lib/modals/DeleteConfirmModal.svelte';
  import MergeConfirmModal from './lib/modals/MergeConfirmModal.svelte';
  import MergeAlbumsModal from './lib/modals/MergeAlbumsModal.svelte';
  import ArtModal, { type ArtModalState } from './lib/modals/ArtModal.svelte';
  import ArtistLogoModal from './lib/modals/ArtistLogoModal.svelte';
  import TrackInfoModal from './lib/modals/TrackInfoModal.svelte';
  import BulkRenameModal from './lib/modals/BulkRenameModal.svelte';
  import BulkTrackAlbumSyncModal from './lib/modals/BulkTrackAlbumSyncModal.svelte';
  import RecognizeTracksModal from './lib/modals/RecognizeTracksModal.svelte';
  import PruneTwinsModal from './lib/modals/PruneTwinsModal.svelte';
  import TrackDuplicatesModal from './lib/modals/TrackDuplicatesModal.svelte';
  import DiscNameModal from './lib/modals/DiscNameModal.svelte';
  import EncodingModal from './lib/modals/EncodingModal.svelte';
  import {
    ApiError,
    api,
    artUrl,
    formatAlbumReleaseLine,
    formatDuration,
    formatTech,
    formatTrackArtists,
    trackDisplayTitle,
    setLibraryId,
    setOnUnauthorized,
    type AlbumDetailDto,
    type AlbumDto,
    type ArtCandidateDto,
    type ArtistDetailDto,
    type ArtistDto,
    type DuplicateGroupDto,
    type DuplicateMemberDto,
    type FileDirectoryDto,
    type FilesListingDto,
    type MediaRenderer,
    type PlaylistDetailDto,
    type PlaylistDto,
    type PluginActionDef,
    type PluginInfo,
    type PluginTrackSyncPreviewDto,
    type SearchResultDto,
    type TrackDto,
    type UiConfig,
  } from './lib/api';

  type Screen =
    | { kind: 'main' }
    | { kind: 'album'; id: number }
    | { kind: 'artist'; id: number }
    | { kind: 'artist_tracks'; id: number; name: string }
    | { kind: 'playlist'; id: number }
    | { kind: 'shared_playlist'; token: string }
    | { kind: 'duplicates' };

  let uiConfig = $state<UiConfig | null>(null);
  let theme = $state<'system' | 'light' | 'dark'>('system');
  let viewMode = $state<'tiles' | 'rows'>('tiles');
  let activeTab = $state<string>('albums');
  let sortField = $state<string>('title');
  let sortDir = $state<'asc' | 'desc'>('asc');
  let searchQuery = $state<string>('');
  let searchResults = $state<SearchResultDto | null>(null);
  let searchReqId = 0;
  let searchTimer: number | undefined;

  type RouteState = {
    screen: Screen;
    tab: string;
    filesFolder?: string | null;
    filesPath?: string;
    scrollY: number;
    idx: number;
  };

  let currentScreen = $state<Screen>({ kind: 'main' });
  let historyIdx = $state<number>(0);

  // Library state
  let albums = $state<AlbumDto[]>([]);
  let artists = $state<ArtistDto[]>([]);
  let tracks = $state<TrackDto[]>([]);
  let filesListing = $state<FilesListingDto | null>(null);
  let filesFolder = $state<string | null>(null);
  let filesPath = $state<string>('');
  let playlists = $state<PlaylistDto[]>([]);
  let favorites = $state<SearchResultDto>({ artists: [], albums: [], tracks: [], playlists: [] });
  let albumDetail = $state<AlbumDetailDto | null>(null);
  let artistDetail = $state<ArtistDetailDto | null>(null);
  let artistAllTracks = $state<TrackDto[]>([]);
  let artistAllTracksId = $state<number | null>(null);
  let playlistDetail = $state<PlaylistDetailDto | null>(null);
  let screenLoadSeq = 0;
  let duplicates = $state<DuplicateGroupDto[]>([]);
  let selectedTrackIds = $state<Set<number>>(new Set());
  let lastSelectedTrackId = $state<number | null>(null);
  let selectedDirKeys = $state<Set<string>>(new Set());

  // Player & Cast state
  let audioEl: HTMLAudioElement | undefined = $state();
  let queue = $state<TrackDto[]>([]);
  let queueIndex = $state<number>(0);
  let isPlaying = $state<boolean>(false);
  let currentTime = $state<number>(0);
  let duration = $state<number>(0);
  let pendingSeekTime: number | null = null;
  let excludedDupMembers = $state<Record<number, number[]>>({});
  let volume = $state<number>(85);
  let scrobbledTrackId = $state<number | null>(null);
  let renderers = $state<MediaRenderer[]>([]);
  let activeRendererId = $state<string | null>(null); // null = This Browser
  let showQueueDrawer = $state<boolean>(false);
  let showCastPicker = $state<boolean>(false);

  // Menus & Modals
  let showHamburger = $state<boolean>(false);
  let toastMsg = $state<string | null>(null);
  let statusBanner = $state<string | null>(null);
  let showLoginModal = $state<boolean>(false);
  let loginUser = $state<string>('');
  let loginPass = $state<string>('');
  let loginError = $state<string | null>(null);
  let loginSubmitting = $state<boolean>(false);
  let wsConn: WebSocket | null = null;
  let shareModal = $state<{
    playlistId: number;
    title: string;
    token: string | null;
    loading: boolean;
  } | null>(null);
  let showPlaylistModal = $state<boolean>(false);
  let playlistModalTrackIds = $state<number[]>([]);
  let newPlaylistTitle = $state<string>('');
  let contextMenu = $state<{
    x: number;
    y: number;
    kind: 'track' | 'album' | 'artist' | 'playlist' | 'bulk';
    item: any;
  } | null>(null);
  let adminPlugins = $state<PluginInfo[]>([]);
  let adminPluginsLoaded = $state<boolean>(false);
  let editModal = $state<EditModalState | null>(null);
  let mergeConfirmModal = $state<{
    entityType: 'album' | 'artist';
    targetId: number;
    targetName: string;
    sourceId: number;
    payload: Record<string, unknown>;
    merging: boolean;
  } | null>(null);
  let mergeAlbumsModal = $state<{
    albumId: number;
    albumTitle: string;
    candidates: AlbumDto[];
    loading: boolean;
    error: string | null;
    merging: boolean;
  } | null>(null);
  let encodingModal = $state<{ kind: 'track' | 'album'; id: number; encoding: string } | null>(null);
  let deleteModal = $state<{
    kind: 'track' | 'album';
    id: number;
    name: string;
    trackCount: number;
    confirmInput: string;
    deleting: boolean;
  } | null>(null);
  let showBulkMenu = $state(false);
  let bulkEditModal = $state<{
    trackIds: number[];
    titleSource: string;
    displayTitleSource: string;
    artist: string;
    album: string;
    discNumber: string;
    discTotal: string;
    saving: boolean;
  } | null>(null);
  let bulkRenameTracks = $state<TrackDto[] | null>(null);
  let recognizeModalTracks = $state<TrackDto[] | null>(null);
  let bulkTrackAlbumModal = $state<{
    pluginLabel: string;
    actionLabel: string;
    loading: boolean;
    error: string | null;
    preview: import('./lib/api').PluginTrackAlbumPreviewDto | null;
  } | null>(null);
  let pruneTwinsModal = $state<{
    selectedCount: number;
    loading: boolean;
    error: string | null;
    preview: import('./lib/api').PreviewTwinsResp | null;
  } | null>(null);
  let pluginTrackSyncModal = $state<{
    albumId: number;
    pluginName: string;
    pluginDisplayName: string;
    actionId: string;
    actionLabel: string;
    loading: boolean;
    applying: boolean;
    error: string | null;
    preview: PluginTrackSyncPreviewDto | null;
    applyAlbumMetadata: boolean;
    selectedTrackIds: Set<number>;
  } | null>(null);
  let discModal = $state<{
    albumId: number;
    disc: number;
    subtitle: string;
    initialSubtitle: string;
    saving: boolean;
  } | null>(null);
  let dupModal = $state<{
    trackId: number;
    trackTitle: string;
    groups: DuplicateGroupDto[];
    loading: boolean;
    busyKey: string | null;
  } | null>(null);
  let artModal = $state<ArtModalState | null>(null);
  let logoModal = $state<{
    id: number;
    name: string;
    currentLogoArtId: number | null;
    showNameWithLogo: boolean;
  } | null>(null);
  let trackInfoModal = $state<{
    info: import('./lib/api').TrackInfoDto | null;
    loading: boolean;
    error: string | null;
  } | null>(null);

  const currentTrack = $derived(queue[queueIndex] ?? null);
  const needsAuth = $derived(Boolean(uiConfig?.auth_required && !uiConfig?.is_authenticated));
  const hasOpenModal = $derived(
    Boolean(
      showQueueDrawer ||
        showLoginModal ||
        shareModal ||
        showPlaylistModal ||
        editModal ||
        mergeConfirmModal ||
        mergeAlbumsModal ||
        artModal ||
        logoModal ||
        discModal ||
        dupModal ||
        encodingModal ||
        deleteModal ||
        bulkEditModal ||
        pluginTrackSyncModal,
    ),
  );

  $effect(() => {
    if (uiConfig?.is_admin && uiConfig?.features.plugins && !adminPluginsLoaded) {
      api
        .adminPlugins()
        .then((list) => {
          adminPlugins = list;
          adminPluginsLoaded = true;
        })
        .catch(() => {});
    }
  });

  $effect(() => {
    if (!hasOpenModal) return;
    const scrollY = window.scrollY;
    const prevOverflow = document.body.style.overflow;
    const prevPosition = document.body.style.position;
    const prevTop = document.body.style.top;
    const prevWidth = document.body.style.width;
    const prevHtmlOverflow = document.documentElement.style.overflow;
    document.documentElement.style.overflow = 'hidden';
    document.body.style.overflow = 'hidden';
    document.body.style.position = 'fixed';
    document.body.style.top = `-${scrollY}px`;
    document.body.style.width = '100%';
    return () => {
      document.documentElement.style.overflow = prevHtmlOverflow;
      document.body.style.overflow = prevOverflow;
      document.body.style.position = prevPosition;
      document.body.style.top = prevTop;
      document.body.style.width = prevWidth;
      window.scrollTo({ top: scrollY, behavior: 'instant' as ScrollBehavior });
    };
  });

  function showToast(msg: string) {
    toastMsg = msg;
    window.setTimeout(() => {
      if (toastMsg === msg) toastMsg = null;
    }, 2600);
  }

  function applyTheme(t: 'system' | 'light' | 'dark') {
    theme = t;
    localStorage.setItem('upnplay_theme', t);
    if (t === 'system') document.documentElement.removeAttribute('data-theme');
    else document.documentElement.setAttribute('data-theme', t);
  }

  async function loadTabData() {
    if (!uiConfig) return;
    if (activeTab === 'albums') albums = await api.albums(sortField, sortDir);
    else if (activeTab === 'artists') artists = await api.artists(sortField, sortDir);
    else if (activeTab === 'tracks') tracks = await api.tracks(sortField, sortDir);
    else if (activeTab === 'files')
      filesListing = await api.files(filesFolder, filesPath, sortField, sortDir);
    else if (activeTab === 'playlists' && uiConfig.features.playlists)
      playlists = await api.playlists(sortField, sortDir);
    else if (activeTab === 'favorites' && uiConfig.features.favorites)
      favorites = await api.favorites();
  }

  function cloneScreen(screen: Screen): Screen {
    return { ...screen };
  }

  function screenToPath(
    screen: Screen,
    tab: string,
    fFolder: string | null = filesFolder,
    fPath: string = filesPath,
  ): string {
    switch (screen.kind) {
      case 'main': {
        if (tab === 'files' && fFolder) {
          const params = new URLSearchParams({ folder: fFolder });
          if (fPath) params.set('path', fPath);
          return `/files?${params.toString()}`;
        }
        return `/${tab}`;
      }
      case 'album':
        return `/albums/${screen.id}`;
      case 'artist':
        return `/artists/${screen.id}`;
      case 'artist_tracks':
        return `/artists/${screen.id}/tracks`;
      case 'playlist':
        return `/playlists/${screen.id}`;
      case 'shared_playlist':
        return `/playlists/shared/${encodeURIComponent(screen.token)}`;
      case 'duplicates':
        return '/duplicates';
    }
  }

  function parseLocation(
    pathname: string,
    availableTabs: string[],
    search = window.location.search,
  ): { screen: Screen; tab: string; filesFolder: string | null; filesPath: string } {
    const clean = pathname.replace(/\/+$/, '') || '/';
    const defaultTab = availableTabs[0] || 'albums';

    let m = clean.match(/^\/albums\/(\d+)$/);
    if (m) return { screen: { kind: 'album', id: Number(m[1]) }, tab: 'albums', filesFolder: null, filesPath: '' };

    m = clean.match(/^\/artists\/(\d+)\/tracks$/);
    if (m) return { screen: { kind: 'artist_tracks', id: Number(m[1]), name: '' }, tab: 'artists', filesFolder: null, filesPath: '' };

    m = clean.match(/^\/artists\/(\d+)$/);
    if (m) return { screen: { kind: 'artist', id: Number(m[1]) }, tab: 'artists', filesFolder: null, filesPath: '' };

    m = clean.match(/^\/playlists\/shared\/([^/]+)$/);
    if (m) return { screen: { kind: 'shared_playlist', token: decodeURIComponent(m[1]) }, tab: 'playlists', filesFolder: null, filesPath: '' };

    m = clean.match(/^\/playlists\/(\d+)$/);
    if (m) return { screen: { kind: 'playlist', id: Number(m[1]) }, tab: 'playlists', filesFolder: null, filesPath: '' };

    if (clean === '/duplicates') return { screen: { kind: 'duplicates' }, tab: defaultTab, filesFolder: null, filesPath: '' };

    const tabMatch = clean.slice(1);
    if (availableTabs.includes(tabMatch)) {
      if (tabMatch === 'files') {
        const params = new URLSearchParams(search);
        return {
          screen: { kind: 'main' },
          tab: 'files',
          filesFolder: params.get('folder') || null,
          filesPath: params.get('path') || '',
        };
      }
      return { screen: { kind: 'main' }, tab: tabMatch, filesFolder: null, filesPath: '' };
    }

    return { screen: { kind: 'main' }, tab: defaultTab, filesFolder: null, filesPath: '' };
  }

  function updateDocumentTitle(screen: Screen, tab: string) {
    const brand = uiConfig?.friendly_name ?? 'UPnPlay';
    if (screen.kind === 'album' && albumDetail && albumDetail.album.id === screen.id) {
      document.title = `${albumDetail.album.title} — ${brand}`;
    } else if (screen.kind === 'artist' && artistDetail && artistDetail.artist.id === screen.id) {
      document.title = `${artistDetail.artist.name} — ${brand}`;
    } else if (screen.kind === 'artist_tracks') {
      const name =
        screen.name ||
        (artistDetail?.artist.id === screen.id ? artistDetail.artist.name : '') ||
        (artistAllTracksId === screen.id ? artistAllTracks[0]?.artist_name : '') ||
        'Artist';
      document.title = `${name} — ${brand}`;
    } else if (
      ((screen.kind === 'playlist' && playlistDetail?.playlist.id === screen.id) ||
        (screen.kind === 'shared_playlist' && playlistDetail?.playlist.share_token === screen.token)) &&
      playlistDetail
    ) {
      document.title = `${playlistDetail.playlist.title} — ${brand}`;
    } else if (screen.kind === 'duplicates') {
      document.title = `Duplicates — ${brand}`;
    } else if (tab === 'files') {
      const seg = filesPath ? filesPath.split('/').filter(Boolean).pop() : filesFolder;
      document.title = seg ? `${seg} — ${brand}` : `Files — ${brand}`;
    } else {
      const label = tab ? tab[0].toUpperCase() + tab.slice(1) : '';
      document.title = label ? `${label} — ${brand}` : brand;
    }
  }

  function saveCurrentScroll() {
    const state: RouteState = {
      screen: cloneScreen(currentScreen),
      tab: activeTab,
      filesFolder,
      filesPath,
      scrollY: window.scrollY,
      idx: historyIdx,
    };
    window.history.replaceState(state, '', window.location.pathname + window.location.search);
  }

  async function loadScreenData(screen: Screen, opts: { preserveExisting?: boolean } = {}) {
    const seq = ++screenLoadSeq;
    if (!opts.preserveExisting) {
      if (screen.kind === 'album' && albumDetail?.album.id !== screen.id) albumDetail = null;
      else if (screen.kind === 'artist' && artistDetail?.artist.id !== screen.id) artistDetail = null;
      else if (screen.kind === 'artist_tracks' && artistAllTracksId !== screen.id) {
        artistAllTracks = [];
        artistAllTracksId = null;
      } else if (screen.kind === 'playlist' && playlistDetail?.playlist.id !== screen.id) {
        playlistDetail = null;
      } else if (
        screen.kind === 'shared_playlist' &&
        playlistDetail?.playlist.share_token !== screen.token
      ) {
        playlistDetail = null;
      }
    }

    try {
      if (screen.kind === 'main') {
        await loadTabData();
      } else if (screen.kind === 'album') {
        const data = await api.album(screen.id);
        if (seq !== screenLoadSeq) return;
        albumDetail = data;
      } else if (screen.kind === 'artist') {
        const data = await api.artist(screen.id);
        if (seq !== screenLoadSeq) return;
        artistDetail = data;
      } else if (screen.kind === 'artist_tracks') {
        const data = await api.artistTracks(screen.id, 'streams', 'desc');
        if (seq !== screenLoadSeq) return;
        artistAllTracks = data;
        artistAllTracksId = screen.id;
      } else if (screen.kind === 'playlist') {
        const data = await api.playlist(screen.id);
        if (seq !== screenLoadSeq) return;
        playlistDetail = data;
      } else if (screen.kind === 'shared_playlist') {
        const data = await api.sharedPlaylist(screen.token);
        if (seq !== screenLoadSeq) return;
        playlistDetail = data;
      } else if (screen.kind === 'duplicates') {
        const data = await api.duplicates();
        if (seq !== screenLoadSeq) return;
        duplicates = data;
      }
    } catch (err) {
      if (seq !== screenLoadSeq) return;
      if (err instanceof ApiError && err.status === 404 && screen.kind !== 'main') {
        if (screen.kind === 'album') albumDetail = null;
        else if (screen.kind === 'artist') artistDetail = null;
        else if (screen.kind === 'artist_tracks') {
          artistAllTracks = [];
          artistAllTracksId = null;
        } else if (screen.kind === 'playlist' || screen.kind === 'shared_playlist') {
          playlistDetail = null;
        }
        const label =
          screen.kind === 'album'
            ? 'Album'
            : screen.kind === 'artist' || screen.kind === 'artist_tracks'
              ? 'Artist'
              : 'Playlist';
        showToast(`${label} not found — it may have been updated or merged`);
        goBack();
        return;
      }
      throw err;
    }

    if (seq === screenLoadSeq) {
      updateDocumentTitle(screen, activeTab);
    }
  }

  function clearSearch() {
    window.clearTimeout(searchTimer);
    searchReqId += 1;
    searchQuery = '';
    searchResults = null;
  }

  async function navigate(
    screen: Screen,
    opts: { replace?: boolean; tab?: string; filesFolder?: string | null; filesPath?: string } = {},
  ) {
    clearSearch();
    contextMenu = null;
    selectedTrackIds = new Set();
    lastSelectedTrackId = null;
    selectedDirKeys = new Set();
    const plainScreen = cloneScreen(screen);
    const nextTab = opts.tab ?? activeTab;
    const nextFolder = opts.filesFolder !== undefined ? opts.filesFolder : filesFolder;
    const nextPath = opts.filesPath !== undefined ? opts.filesPath : filesPath;
    const path = screenToPath(plainScreen, nextTab, nextFolder, nextPath);

    if (!opts.replace) {
      saveCurrentScroll();
      historyIdx += 1;
      const state: RouteState = {
        screen: plainScreen,
        tab: nextTab,
        filesFolder: nextFolder,
        filesPath: nextPath,
        scrollY: 0,
        idx: historyIdx,
      };
      window.history.pushState(state, '', path);
    } else {
      const state: RouteState = {
        screen: plainScreen,
        tab: nextTab,
        filesFolder: nextFolder,
        filesPath: nextPath,
        scrollY: 0,
        idx: historyIdx,
      };
      window.history.replaceState(state, '', path);
    }

    activeTab = nextTab;
    filesFolder = nextFolder;
    filesPath = nextPath;
    currentScreen = plainScreen;
    window.scrollTo({ top: 0 });
    await loadScreenData(plainScreen);
  }

  function navigateFiles(folderId: string | null, path: string) {
    navigate({ kind: 'main' }, { tab: 'files', filesFolder: folderId, filesPath: path });
  }

  function goBack() {
    if (historyIdx > 0) {
      window.history.back();
    } else {
      navigate({ kind: 'main' }, { replace: true });
    }
  }

  async function onPopState(ev: PopStateEvent) {
    clearSearch();
    contextMenu = null;
    showHamburger = false;
    showCastPicker = false;
    selectedTrackIds = new Set();
    lastSelectedTrackId = null;
    selectedDirKeys = new Set();
    const st = ev.state as RouteState | null;
    const availableTabs = uiConfig?.tabs ?? ['albums', 'artists', 'tracks', 'files', 'playlists', 'favorites'];
    const resolved = st?.screen
      ? {
          screen: cloneScreen(st.screen),
          tab: st.tab || availableTabs[0] || 'albums',
          filesFolder: st.filesFolder ?? null,
          filesPath: st.filesPath ?? '',
        }
      : parseLocation(window.location.pathname, availableTabs, window.location.search);

    historyIdx = typeof st?.idx === 'number' ? st.idx : 0;
    activeTab = resolved.tab;
    filesFolder = resolved.filesFolder;
    filesPath = resolved.filesPath;
    currentScreen = resolved.screen;
    await loadScreenData(resolved.screen);

    const targetScroll = typeof st?.scrollY === 'number' ? st.scrollY : 0;
    requestAnimationFrame(() => window.scrollTo({ top: targetScroll }));
  }

  function selectTab(tab: string) {
    clearSearch();
    sortField = tab === 'artists' ? 'name' : 'title';
    sortDir = 'asc';
    if (tab === 'files') {
      if (currentScreen.kind === 'main' && activeTab === 'files' && !filesFolder && !filesPath) {
        loadTabData();
        return;
      }
      navigate({ kind: 'main' }, { tab: 'files', filesFolder: null, filesPath: '' });
      return;
    }
    if (currentScreen.kind === 'main' && activeTab === tab) {
      loadTabData();
      return;
    }
    navigate({ kind: 'main' }, { tab });
  }

  function onSearchInput() {
    window.clearTimeout(searchTimer);
    const q = searchQuery.trim();
    if (!q) {
      searchReqId += 1;
      searchResults = null;
      return;
    }
    const reqId = ++searchReqId;
    searchTimer = window.setTimeout(async () => {
      const res = await api.search(q);
      if (reqId === searchReqId) {
        searchResults = res;
      }
    }, 200);
  }

  function persistActiveRenderer(rid: string | null) {
    activeRendererId = rid;
    try {
      if (rid) localStorage.setItem('upnplay_cast_renderer', rid);
      else localStorage.removeItem('upnplay_cast_renderer');
    } catch {
      // Ignore storage quota / private mode errors
    }
  }

  async function syncFromRendererSession(rid: string) {
    try {
      const session = await api.castSession(rid);
      if (activeRendererId !== rid) return;
      if (session.queue.length > 0) {
        queue = session.queue;
        queueIndex = Math.max(0, Math.min(session.queue.length - 1, session.queue_index));
        const active = session.queue[queueIndex];
        const st = session.status;
        const stateUpper = (st?.transport_state || '').toUpperCase();
        isPlaying = stateUpper === 'PLAYING';
        castSawPlaying = isPlaying;
        castTrackStartedAt = Date.now();
        duration =
          st?.duration_ms != null && st.duration_ms > 0
            ? st.duration_ms / 1000
            : active.duration_ms / 1000;
        currentTime = st?.position_ms != null && st.position_ms > 0 ? st.position_ms / 1000 : 0;
        if (st && typeof st.volume === 'number') {
          volume = st.volume;
        }
        updateMediaSession(active);
      } else if (session.status && typeof session.status.volume === 'number') {
        volume = session.status.volume;
      }
    } catch {
      // Renderer may not have an active UPnPlay session yet
    }
  }

  // Cast playback timer + UPnP AVTransport status polling (position sync & auto-advance)
  let castTrackStartedAt = $state<number>(0);
  let castSawPlaying = $state<boolean>(false);

  $effect(() => {
    const rid = activeRendererId;
    const tid = currentTrack?.id ?? null;
    if (!rid) return;
    castSawPlaying = false;
    castTrackStartedAt = Date.now();
    let cancelled = false;
    let advancing = false;

    const tickTimer = window.setInterval(() => {
      if (cancelled || !isPlaying) return;
      const cap = effectiveDuration > 0 ? effectiveDuration : Infinity;
      if (currentTime < cap) {
        currentTime = Math.min(cap, currentTime + 1);
        updateMediaSessionPosition(currentTime, effectiveDuration);
      }
    }, 1000);

    const pollStatus = async () => {
      if (cancelled) return;
      try {
        const st = await api.castStatus(rid);
        if (cancelled || activeRendererId !== rid || (currentTrack?.id ?? null) !== tid) return;
        const stateUpper = (st.transport_state || '').toUpperCase();
        if (stateUpper === 'PLAYING') {
          castSawPlaying = true;
          isPlaying = true;
          if (st.position_ms != null) {
            const posSec = st.position_ms / 1000;
            // Ignore spurious 00:00:00 polls mid-song (common on WiiM/LinkPlay)
            if (posSec > 0 || currentTime <= 3) {
              currentTime = posSec;
            }
          }
          if (st.duration_ms != null && st.duration_ms > 0) {
            duration = st.duration_ms / 1000;
          }
          updateMediaSessionPosition(currentTime, effectiveDuration);
        } else if (stateUpper === 'PAUSED_PLAYBACK') {
          isPlaying = false;
          if (st.position_ms != null && (st.position_ms > 0 || currentTime <= 3)) {
            currentTime = st.position_ms / 1000;
          }
          syncMediaSessionState();
        } else if (
          (stateUpper === 'STOPPED' || stateUpper === 'NO_MEDIA_PRESENT') &&
          isPlaying &&
          !advancing &&
          Date.now() - castTrackStartedAt > 4000
        ) {
          if (castSawPlaying) {
            advancing = true;
            castSawPlaying = false;
            if (queueIndex < queue.length - 1) {
              await stepTrack(1);
            } else {
              isPlaying = false;
              currentTime = 0;
              syncMediaSessionState();
            }
          } else if (Date.now() - castTrackStartedAt > 8000) {
            // Speaker never entered PLAYING (e.g. stopped while phone locked) -> sync UI honestly
            isPlaying = false;
            syncMediaSessionState();
          }
        }
      } catch {
        // Transient UPnP poll error; keep local tick running
      }
    };

    const onVisibility = () => {
      if (!document.hidden && !cancelled) {
        pollStatus();
      }
    };

    const pollTimer = window.setInterval(pollStatus, 2500);
    const initialPoll = window.setTimeout(pollStatus, 1200);
    document.addEventListener('visibilitychange', onVisibility);

    return () => {
      cancelled = true;
      window.clearInterval(tickTimer);
      window.clearInterval(pollTimer);
      window.clearTimeout(initialPoll);
      document.removeEventListener('visibilitychange', onVisibility);
    };
  });

  // Dual Playback Engine (Browser HTML5 Audio + UPnP Control Point)
  let activeStreamMode = $state<'normal' | 'trash'>('normal');

  async function startQueue(
    list: TrackDto[],
    startIdx = 0,
    shuffle = false,
    startAtSeconds?: number,
    streamUrlOverride?: string,
  ) {
    if (!list.length) return;
    let items = [...list];
    if (shuffle) {
      for (let i = items.length - 1; i > 0; i--) {
        const j = Math.floor(Math.random() * (i + 1));
        [items[i], items[j]] = [items[j], items[i]];
      }
      startIdx = 0;
    }
    queue = items;
    queueIndex = startIdx;
    scrobbledTrackId = null;
    activeStreamMode = streamUrlOverride?.includes('/trash-stream') ? 'trash' : 'normal';

    const targetStart =
      typeof startAtSeconds === 'number' && Number.isFinite(startAtSeconds) && startAtSeconds > 0
        ? Math.min(startAtSeconds, Math.max(0, items[startIdx].duration_ms / 1000 - 0.5))
        : 0;

    if (activeRendererId && !streamUrlOverride?.includes('/trash-stream')) {
      audioEl?.pause();
      pendingSeekTime = null;
      castSawPlaying = false;
      castTrackStartedAt = Date.now();
      try {
        await api.castPlayQueue(
          activeRendererId,
          items.map((t) => t.id),
          startIdx
        );
        if (targetStart > 0) {
          api.castSeek(activeRendererId, Math.floor(targetStart * 1000)).catch(() => {});
        }
        isPlaying = true;
        currentTime = targetStart;
        duration = items[startIdx].duration_ms / 1000;
        updateMediaSession(items[startIdx]);
      } catch {
        isPlaying = false;
        currentTime = 0;
        duration = items[startIdx].duration_ms / 1000;
        syncMediaSessionState();
        showToast('Failed to start cast playback');
      }
    } else if (audioEl) {
      pendingSeekTime = targetStart > 0 ? targetStart : null;
      audioEl.src = streamUrlOverride ?? `/stream/${items[startIdx].id}`;
      currentTime = targetStart;
      duration = items[startIdx].duration_ms / 1000;
      await audioEl.play();
      if (pendingSeekTime !== null && audioEl.readyState >= 1) {
        const t = pendingSeekTime;
        pendingSeekTime = null;
        audioEl.currentTime = t;
      }
      isPlaying = true;
      updateMediaSession(items[startIdx]);
    }
  }

  function syncMediaSessionState() {
    if (!('mediaSession' in navigator)) return;
    navigator.mediaSession.playbackState = !currentTrack
      ? 'none'
      : isPlaying
        ? 'playing'
        : 'paused';
    updateMediaSessionPosition();
  }

  function updateMediaSessionPosition(pos?: number, dur?: number) {
    if (!('mediaSession' in navigator) || !('setPositionState' in navigator.mediaSession)) return;
    if (!currentTrack) return;
    const rawDur =
      dur ??
      (!activeRendererId && audioEl && Number.isFinite(audioEl.duration) && audioEl.duration > 0
        ? audioEl.duration
        : effectiveDuration);
    const rawPos = pos ?? (!activeRendererId && audioEl ? audioEl.currentTime : currentTime);
    if (!Number.isFinite(rawDur) || rawDur <= 0) return;
    const clampedPos = Math.max(0, Math.min(rawDur, Number.isFinite(rawPos) ? rawPos : 0));
    try {
      navigator.mediaSession.setPositionState({
        duration: rawDur,
        playbackRate: !activeRendererId && audioEl ? audioEl.playbackRate || 1 : 1,
        position: clampedPos,
      });
    } catch {}
  }

  function updateMediaSession(t: TrackDto) {
    if (!('mediaSession' in navigator)) return;
    const artwork: MediaImage[] = [];
    if (t.art_id) {
      const thumb = artUrl(t.art_id, true);
      const full = artUrl(t.art_id, false);
      if (thumb) artwork.push({ src: new URL(thumb, window.location.origin).href, sizes: '300x300' });
      if (full) artwork.push({ src: new URL(full, window.location.origin).href, sizes: '512x512' });
    }
    navigator.mediaSession.metadata = new MediaMetadata({
      title: trackDisplayTitle(t),
      artist: t.artist_name,
      album: t.album_title,
      artwork,
    });
    syncMediaSessionState();
  }

  function setupMediaSessionHandlers() {
    if (!('mediaSession' in navigator)) return;
    const setHandler = (
      action: MediaSessionAction,
      handler: MediaSessionActionHandler | null,
    ) => {
      try {
        navigator.mediaSession.setActionHandler(action, handler);
      } catch {}
    };

    setHandler('play', () => {
      if (currentTrack && !isPlaying) togglePlayPause();
    });
    setHandler('pause', () => {
      if (currentTrack && isPlaying) togglePlayPause();
    });
    setHandler('stop', () => {
      if (!currentTrack) return;
      if (isPlaying) togglePlayPause();
      commitSeek(0);
    });
    setHandler('previoustrack', () => {
      if (!currentTrack) return;
      if (currentTime > 3) {
        commitSeek(0);
      } else if (queueIndex > 0) {
        stepTrack(-1);
      } else {
        commitSeek(0);
      }
    });
    setHandler('nexttrack', () => {
      if (queueIndex < queue.length - 1) {
        stepTrack(1);
      }
    });
    setHandler('seekto', (details) => {
      if (typeof details.seekTime === 'number' && Number.isFinite(details.seekTime)) {
        commitSeek(Math.max(0, Math.min(effectiveDuration, details.seekTime)));
      }
    });
    setHandler('seekbackward', (details) => {
      const offset = details.seekOffset ?? 10;
      commitSeek(Math.max(0, currentTime - offset));
    });
    setHandler('seekforward', (details) => {
      const offset = details.seekOffset ?? 10;
      commitSeek(Math.min(effectiveDuration, currentTime + offset));
    });
  }

  async function togglePreviewDuplicate(m: DuplicateMemberDto, groupMemberIds: number[] = []) {
    const wantsTrash = Boolean(m.is_placeholder && m.trash_exists);
    const desiredMode: 'normal' | 'trash' = wantsTrash ? 'trash' : 'normal';
    if (currentTrack?.id === m.track_id && activeStreamMode === desiredMode) {
      await togglePlayPause();
      return;
    }
    const sameGroup =
      currentTrack != null &&
      groupMemberIds.length > 0 &&
      groupMemberIds.includes(currentTrack.id);
    const livePos =
      !activeRendererId && audioEl && Number.isFinite(audioEl.currentTime)
        ? audioEl.currentTime
        : currentTime;
    const startAt = sameGroup && livePos > 0.5 ? livePos : undefined;
    const previewTrack: TrackDto = {
      id: m.track_id,
      title: m.title,
      display_title: null,
      artist_id: m.artist_id,
      artist_name: m.artist,
      additional_artists: [],
      album_id: m.album_id,
      album_title: m.album,
      album_artist: null,
      year: null,
      disc_number: null,
      disc_subtitle: null,
      track_number: null,
      duration_ms: m.duration_ms,
      codec: m.codec,
      sample_rate: m.sample_rate,
      bit_depth: m.bit_depth,
      bitrate_kbps: m.bitrate_kbps,
      art_id: m.art_id,
      stream_count: 0,
      is_placeholder: m.is_placeholder,
      dangling: false,
      is_favorite: false,
      has_duplicates: true,
      has_cleared_duplicates: false,
    };
    const streamUrl = wantsTrash
      ? `/api/admin/tracks/${m.track_id}/trash-stream?v=${Date.now()}`
      : `/stream/${m.track_id}?v=${Date.now()}`;
    await startQueue([previewTrack], 0, false, startAt, streamUrl);
  }

  async function openTrackDuplicatesModal(track: TrackDto) {
    dupModal = {
      trackId: track.id,
      trackTitle: track.title,
      groups: [],
      loading: true,
      busyKey: null,
    };
    try {
      const groups = await api.trackDuplicates(track.id);
      if (dupModal && dupModal.trackId === track.id) {
        dupModal.groups = groups;
        dupModal.loading = false;
      }
    } catch {
      if (dupModal && dupModal.trackId === track.id) {
        dupModal.loading = false;
      }
      showToast('Failed to load duplicate details');
    }
  }

  async function refreshDupModal() {
    if (!dupModal) return;
    const tid = dupModal.trackId;
    try {
      const [groups] = await Promise.all([
        api.trackDuplicates(tid),
        loadScreenData(currentScreen, { preserveExisting: true }),
      ]);
      if (dupModal && dupModal.trackId === tid) {
        dupModal.groups = groups;
        dupModal.busyKey = null;
      }
    } catch {
      if (dupModal && dupModal.trackId === tid) dupModal.busyKey = null;
    }
  }

  async function dupModalKeep(groupId: number, trackId: number, excludeTrackIds: number[] = []) {
    if (!dupModal || dupModal.busyKey) return;
    dupModal.busyKey = `keep-${groupId}-${trackId}`;
    try {
      await api.pruneDuplicate(groupId, trackId, excludeTrackIds);
      showToast('Kept selected copy; others linked to it');
      await refreshDupModal();
    } catch {
      if (dupModal) dupModal.busyKey = null;
      showToast('Failed to keep selected copy');
    }
  }

  async function dupModalRestore(groupId: number, trackId: number) {
    if (!dupModal || dupModal.busyKey) return;
    dupModal.busyKey = `restore-${groupId}-${trackId}`;
    try {
      await api.restoreDuplicateMember(groupId, trackId);
      showToast('Restored file from Trash');
      await refreshDupModal();
    } catch {
      if (dupModal) dupModal.busyKey = null;
      showToast('Failed to restore file from Trash');
    }
  }

  async function dupModalDuplicate(groupId: number, trackId: number) {
    if (!dupModal || dupModal.busyKey) return;
    dupModal.busyKey = `dup-${groupId}-${trackId}`;
    try {
      await api.duplicateCanonicalMember(groupId, trackId);
      showToast('Copied canonical file to this location');
      await refreshDupModal();
    } catch {
      if (dupModal) dupModal.busyKey = null;
      showToast('Failed to duplicate canonical file');
    }
  }

  async function togglePlayPause() {
    if (!currentTrack) return;
    if (activeRendererId) {
      if (isPlaying) {
        try {
          await api.castAction(activeRendererId, 'pause');
        } catch {
          // Renderer may already be STOPPED (UPnP 701); still update UI to paused
        }
        isPlaying = false;
        syncMediaSessionState();
      } else {
        try {
          await api.castAction(activeRendererId, 'play');
          isPlaying = true;
          syncMediaSessionState();
        } catch {
          // If renderer was STOPPED / lost URI after idle or phone lock, re-dispatch current track
          try {
            castSawPlaying = false;
            castTrackStartedAt = Date.now();
            await api.castPlayQueue(
              activeRendererId,
              queue.map((t) => t.id),
              queueIndex,
            );
            if (currentTime > 1) {
              api.castSeek(activeRendererId, Math.floor(currentTime * 1000)).catch(() => {});
            }
            isPlaying = true;
            updateMediaSession(currentTrack);
          } catch {
            isPlaying = false;
            syncMediaSessionState();
            showToast('Failed to resume cast playback');
          }
        }
      }
    } else if (audioEl) {
      if (isPlaying) {
        audioEl.pause();
        isPlaying = false;
      } else {
        await audioEl.play();
        isPlaying = true;
      }
      syncMediaSessionState();
    }
  }

  async function stepTrack(delta: number) {
    if (!queue.length) return;
    const next = Math.max(0, Math.min(queue.length - 1, queueIndex + delta));
    queueIndex = next;
    scrobbledTrackId = null;
    currentTime = 0;
    duration = queue[next].duration_ms / 1000;
    if (activeRendererId) {
      castSawPlaying = false;
      castTrackStartedAt = Date.now();
      try {
        await api.castPlayQueue(
          activeRendererId,
          queue.map((t) => t.id),
          next,
        );
        isPlaying = true;
        updateMediaSession(queue[next]);
      } catch {
        isPlaying = false;
        syncMediaSessionState();
        showToast('Failed to switch cast track');
      }
    } else if (audioEl) {
      audioEl.src = `/stream/${queue[next].id}`;
      await audioEl.play();
      isPlaying = true;
      updateMediaSession(queue[next]);
    }
  }

  let lastMediaPosSync = 0;

  function onAudioTimeUpdate() {
    if (activeRendererId || !audioEl || !currentTrack) return;
    currentTime = audioEl.currentTime;
    duration = (Number.isFinite(audioEl.duration) && audioEl.duration > 0)
      ? audioEl.duration
      : currentTrack.duration_ms / 1000;
    const now = performance.now();
    if (now - lastMediaPosSync >= 1000) {
      lastMediaPosSync = now;
      updateMediaSessionPosition(currentTime, duration);
    }
    if (
      uiConfig?.features.stream_counts &&
      scrobbledTrackId !== currentTrack.id &&
      (currentTime >= 30 || (duration > 0 && currentTime / duration >= 0.5))
    ) {
      scrobbledTrackId = currentTrack.id;
      api.markPlayed(currentTrack.id).catch(() => {});
    }
  }

  let isSeeking = $state<boolean>(false);
  let seekPreviewTime = $state<number>(0);
  let playerBarEl: HTMLElement | undefined = $state();

  const displayedTime = $derived(isSeeking ? seekPreviewTime : currentTime);
  const effectiveDuration = $derived(duration || (currentTrack ? currentTrack.duration_ms / 1000 : 0));
  const progressPct = $derived(
    effectiveDuration > 0 ? Math.min(100, Math.max(0, (displayedTime / effectiveDuration) * 100)) : 0,
  );

  function seekTimeFromPointer(clientX: number): number {
    if (!playerBarEl || effectiveDuration <= 0) return 0;
    const rect = playerBarEl.getBoundingClientRect();
    const ratio = Math.min(1, Math.max(0, (clientX - rect.left) / rect.width));
    return ratio * effectiveDuration;
  }

  function commitSeek(target: number) {
    currentTime = target;
    if (activeRendererId) {
      api.castSeek(activeRendererId, Math.floor(target * 1000)).catch(() => {});
    } else if (audioEl) {
      audioEl.currentTime = target;
    }
    updateMediaSessionPosition(target);
  }

  function onPlayerBarPointerDown(e: PointerEvent) {
    if (e.button !== 0 || effectiveDuration <= 0) return;
    const el = e.target as HTMLElement | null;
    if (el?.closest('button, a, input, .player-vol-wrap, .popover, .menu-anchor')) return;
    isSeeking = true;
    seekPreviewTime = seekTimeFromPointer(e.clientX);
    playerBarEl?.setPointerCapture(e.pointerId);
  }

  function onPlayerBarPointerMove(e: PointerEvent) {
    if (!isSeeking) return;
    seekPreviewTime = seekTimeFromPointer(e.clientX);
  }

  function onPlayerBarPointerUp(e: PointerEvent) {
    if (!isSeeking) return;
    const target = seekTimeFromPointer(e.clientX);
    isSeeking = false;
    if (playerBarEl?.hasPointerCapture(e.pointerId)) {
      playerBarEl.releasePointerCapture(e.pointerId);
    }
    commitSeek(target);
  }

  function onPlayerBarPointerCancel() {
    isSeeking = false;
  }

  function onVolume(e: Event) {
    volume = Number((e.target as HTMLInputElement).value);
    if (activeRendererId) {
      api.castVolume(activeRendererId, volume);
    } else if (audioEl) {
      audioEl.volume = volume / 100;
    }
  }

  function toggleTrackSelect(id: number, list?: TrackDto[], ev?: MouseEvent) {
    const next = new Set(selectedTrackIds);
    if (ev?.shiftKey && lastSelectedTrackId !== null && list && list.length > 0) {
      const a = list.findIndex((t) => t.id === lastSelectedTrackId);
      const b = list.findIndex((t) => t.id === id);
      if (a !== -1 && b !== -1) {
        const [lo, hi] = a <= b ? [a, b] : [b, a];
        const shouldSelect = !next.has(id);
        for (let i = lo; i <= hi; i++) {
          if (shouldSelect) next.add(list[i].id);
          else next.delete(list[i].id);
        }
        selectedTrackIds = next;
        lastSelectedTrackId = id;
        return;
      }
    }
    if (next.has(id)) next.delete(id);
    else next.add(id);
    selectedTrackIds = next;
    lastSelectedTrackId = id;
  }

  function selectedFrom(list: TrackDto[]): TrackDto[] {
    return list.filter((t) => selectedTrackIds.has(t.id));
  }

  function allTracksSelected(list: TrackDto[]): boolean {
    return list.length > 0 && list.every((t) => selectedTrackIds.has(t.id));
  }

  function someTracksSelected(list: TrackDto[]): boolean {
    const count = list.filter((t) => selectedTrackIds.has(t.id)).length;
    return count > 0 && count < list.length;
  }

  function toggleSelectAll(list: TrackDto[]) {
    const next = new Set(selectedTrackIds);
    if (allTracksSelected(list)) {
      for (const t of list) next.delete(t.id);
    } else {
      for (const t of list) next.add(t.id);
    }
    selectedTrackIds = next;
  }

  function dirKey(d: { folder_id: string; path: string }): string {
    return `${d.folder_id}\0${d.path}`;
  }

  function toggleDirSelect(d: FileDirectoryDto) {
    const k = dirKey(d);
    const next = new Set(selectedDirKeys);
    if (next.has(k)) next.delete(k);
    else next.add(k);
    selectedDirKeys = next;
  }

  function selectedDirsFrom(list: FileDirectoryDto[]): FileDirectoryDto[] {
    return list.filter((d) => selectedDirKeys.has(dirKey(d)));
  }

  function filesTotalSelectable(): number {
    return (filesListing?.directories.length ?? 0) + (filesListing?.tracks.length ?? 0);
  }

  function filesSelectedCount(): number {
    if (!filesListing) return 0;
    return selectedDirsFrom(filesListing.directories).length + selectedFrom(filesListing.tracks).length;
  }

  function allFilesSelected(): boolean {
    const total = filesTotalSelectable();
    return total > 0 && filesSelectedCount() === total;
  }

  function someFilesSelected(): boolean {
    const total = filesTotalSelectable();
    const count = filesSelectedCount();
    return count > 0 && count < total;
  }

  function toggleSelectAllFiles() {
    if (!filesListing) return;
    const nextDirs = new Set(selectedDirKeys);
    const nextTracks = new Set(selectedTrackIds);
    if (allFilesSelected()) {
      for (const d of filesListing.directories) nextDirs.delete(dirKey(d));
      for (const t of filesListing.tracks) nextTracks.delete(t.id);
    } else {
      for (const d of filesListing.directories) nextDirs.add(dirKey(d));
      for (const t of filesListing.tracks) nextTracks.add(t.id);
    }
    selectedDirKeys = nextDirs;
    selectedTrackIds = nextTracks;
  }

  async function resolveVisibleTracks(): Promise<TrackDto[]> {
    if (searchResults) {
      const sel = selectedFrom(searchResults.tracks);
      return sel.length ? sel : searchResults.tracks;
    }
    if (currentScreen.kind === 'album' && albumDetail) {
      const sel = selectedFrom(albumDetail.tracks);
      return sel.length ? sel : albumDetail.tracks;
    }
    if (currentScreen.kind === 'artist' && artistDetail) {
      const sel = selectedFrom(artistDetail.top_tracks);
      if (sel.length) return sel;
      return api.artistTracks(artistDetail.artist.id, 'streams', 'desc');
    }
    if (currentScreen.kind === 'artist_tracks') {
      const sel = selectedFrom(artistAllTracks);
      return sel.length ? sel : artistAllTracks;
    }
    if ((currentScreen.kind === 'playlist' || currentScreen.kind === 'shared_playlist') && playlistDetail) {
      const sel = selectedFrom(playlistDetail.tracks);
      return sel.length ? sel : playlistDetail.tracks;
    }
    if (activeTab === 'tracks') {
      const sel = selectedFrom(tracks);
      return sel.length ? sel : tracks;
    }
    if (activeTab === 'files') {
      if (!filesListing) return [];
      const selDirs = selectedDirsFrom(filesListing.directories);
      const selTracks = selectedFrom(filesListing.tracks);
      if (selDirs.length > 0 || selTracks.length > 0) {
        const dirTracks = selDirs.length
          ? await api.filesTracks(
              selDirs.map((d) => ({ folder_id: d.folder_id, path: d.path })),
              sortField,
              sortDir,
            )
          : [];
        const seen = new Set<number>();
        const merged: TrackDto[] = [];
        for (const t of [...dirTracks, ...selTracks]) {
          if (!seen.has(t.id)) {
            seen.add(t.id);
            merged.push(t);
          }
        }
        return merged;
      }
      return filesListing.tracks;
    }
    if (activeTab === 'favorites') {
      const sel = selectedFrom(favorites.tracks);
      return sel.length ? sel : favorites.tracks;
    }
    return api.tracks('title', 'asc');
  }

  async function bulkPlay(shuffle = false) {
    const list = await resolveVisibleTracks();
    if (!list.length) {
      showToast('No tracks to play');
      return;
    }
    await startQueue(list, 0, shuffle);
  }

  async function resolveAlbumTracks(albumId: number): Promise<TrackDto[]> {
    if (currentScreen.kind === 'album' && albumDetail?.album.id === albumId) {
      const sel = selectedFrom(albumDetail.tracks);
      return sel.length ? sel : albumDetail.tracks;
    }
    const detail = await api.album(albumId);
    return detail.tracks;
  }

  function insertPlayNext(list: TrackDto[]) {
    if (!list.length) {
      showToast('No tracks to add');
      return;
    }
    if (!queue.length) {
      queue = [...list];
      queueIndex = 0;
    } else {
      const next = [...queue];
      next.splice(queueIndex + 1, 0, ...list);
      queue = next;
    }
    if (activeRendererId) {
      api.castQueueNext(activeRendererId, list.map((t) => t.id)).catch(() => {});
    }
    showToast(
      list.length === 1
        ? 'Playing next'
        : `Playing ${list.length} tracks next`,
    );
  }

  function appendToQueue(list: TrackDto[], toastMsg?: string) {
    if (!list.length) {
      showToast('No tracks to add');
      return;
    }
    queue = [...queue, ...list];
    if (activeRendererId) {
      api.castQueueAppend(activeRendererId, list.map((t) => t.id)).catch(() => {});
    }
    showToast(
      toastMsg ?? `Added ${list.length} track${list.length === 1 ? '' : 's'} to end of queue`,
    );
  }

  async function bulkAddQueue() {
    const list = await resolveVisibleTracks();
    appendToQueue(list, `Added ${list.length} track${list.length === 1 ? '' : 's'} to queue`);
  }

  async function bulkAddPlaylist() {
    const list = await resolveVisibleTracks();
    if (!list.length) {
      showToast('No tracks to add');
      return;
    }
    playlistModalTrackIds = list.map((t) => t.id);
    if (uiConfig?.features.playlists) playlists = await api.playlists();
    showPlaylistModal = true;
  }

  async function toggleFavorite(type: string, id: number, current: boolean) {
    await api.setFavorite(type, id, !current);
    showToast(!current ? 'Added to favorites' : 'Removed from favorites');
    await loadScreenData(currentScreen);
    if (searchQuery.trim() && searchResults) {
      searchResults = await api.search(searchQuery);
    }
  }

  function currentVisibleTracks(): TrackDto[] {
    if (searchResults) return searchResults.tracks;
    if (currentScreen.kind === 'album' && albumDetail) return albumDetail.tracks;
    if (currentScreen.kind === 'artist' && artistDetail) return artistDetail.top_tracks;
    if (currentScreen.kind === 'artist_tracks') return artistAllTracks;
    if ((currentScreen.kind === 'playlist' || currentScreen.kind === 'shared_playlist') && playlistDetail) {
      return playlistDetail.tracks;
    }
    if (activeTab === 'tracks') return tracks;
    if (activeTab === 'files' && filesListing) return filesListing.tracks;
    if (activeTab === 'favorites') return favorites.tracks;
    return [];
  }

  function hasContextMenuItems(kind: 'track' | 'album' | 'artist' | 'playlist' | 'bulk'): boolean {
    if (kind === 'track' || kind === 'album' || kind === 'bulk') return true;
    if (kind === 'playlist') return Boolean(uiConfig?.features.playlists);
    return Boolean(uiConfig?.is_admin);
  }

  function openMenu(e: MouseEvent, kind: 'track' | 'album' | 'artist' | 'playlist', item: any) {
    e.stopPropagation();
    // Right-clicking a track while a bulk selection is active opens the bulk menu at cursor
    if (e.type === 'contextmenu' && kind === 'track' && selectedTrackIds.size > 0) {
      const selTracks = selectedFrom(currentVisibleTracks());
      if (selTracks.length > 0) {
        showHamburger = false;
        showCastPicker = false;
        showBulkMenu = false;
        contextMenu = {
          x: e.clientX,
          y: e.clientY,
          kind: 'bulk',
          item: selTracks,
        };
        return;
      }
    }
    if (!hasContextMenuItems(kind)) return;
    if (e.type !== 'contextmenu' && contextMenu && contextMenu.kind === kind && contextMenu.item?.id === item?.id) {
      contextMenu = null;
      return;
    }
    showHamburger = false;
    showCastPicker = false;
    showBulkMenu = false;
    contextMenu = {
      x: e.clientX,
      y: e.clientY,
      kind,
      item,
    };
  }

  async function reloadAfterAuthChange() {
    selectedTrackIds = new Set();
    lastSelectedTrackId = null;
    selectedDirKeys = new Set();
    adminPlugins = [];
    adminPluginsLoaded = false;
    const allowedTabs = uiConfig?.tabs ?? ['albums', 'artists', 'tracks', 'files', 'playlists', 'favorites'];
    if (currentScreen.kind === 'main' && !allowedTabs.includes(activeTab)) {
      activeTab = allowedTabs[0] || 'albums';
      await navigate({ kind: 'main' }, { replace: true, tab: activeTab, filesFolder: null, filesPath: '' });
      return;
    }
    if (currentScreen.kind === 'main' && activeTab === 'files') {
      await navigate({ kind: 'main' }, { replace: true, tab: 'files', filesFolder: null, filesPath: '' });
      return;
    }
    try {
      await loadScreenData(currentScreen);
      if (currentScreen.kind !== 'main') {
        await loadTabData();
      }
    } catch {
      const fallbackTab = allowedTabs[0] || 'albums';
      activeTab = fallbackTab;
      await navigate({ kind: 'main' }, { replace: true, tab: fallbackTab });
    }
  }

  let libraryRefreshTimer: ReturnType<typeof setTimeout> | null = null;

  function scheduleLibraryRefresh() {
    if (libraryRefreshTimer) clearTimeout(libraryRefreshTimer);
    libraryRefreshTimer = setTimeout(() => {
      libraryRefreshTimer = null;
      loadTabData().catch(() => {});
      if (currentScreen.kind !== 'main') {
        loadScreenData(currentScreen, { preserveExisting: true }).catch(() => {});
      }
    }, 750);
  }

  function disconnectWebSocket() {
    if (libraryRefreshTimer) {
      clearTimeout(libraryRefreshTimer);
      libraryRefreshTimer = null;
    }
    if (wsConn) {
      try {
        wsConn.close();
      } catch {}
      wsConn = null;
    }
  }

  function connectWebSocket() {
    disconnectWebSocket();
    const proto = location.protocol === 'https:' ? 'wss:' : 'ws:';
    const ws = new WebSocket(`${proto}//${location.host}/api/ws`);
    ws.onmessage = (ev) => {
      try {
        const msg = JSON.parse(ev.data);
        const isScanJob =
          msg.job === 'full_scan' ||
          msg.job === 'encoding_rescan' ||
          msg.job === 'entity_rescan' ||
          msg.job === 'dedup_pass' ||
          msg.job === 'plugin_enrich';
        if (msg.type === 'job_started') {
          if (!isScanJob) statusBanner = `Running ${msg.job}...`;
        } else if (msg.type === 'job_progress') {
          if (!isScanJob) statusBanner = msg.message;
        } else if (msg.type === 'job_completed') {
          if (!isScanJob) {
            statusBanner = null;
            showToast(msg.message);
          }
        } else if (msg.type === 'library_updated') {
          scheduleLibraryRefresh();
        }
      } catch {}
    };
    wsConn = ws;
  }

  function clearPrivateState() {
    disconnectWebSocket();
    if (audioEl) {
      audioEl.pause();
      audioEl.removeAttribute('src');
      audioEl.load();
    }
    isPlaying = false;
    queue = [];
    queueIndex = 0;
    currentTime = 0;
    duration = 0;
    albums = [];
    artists = [];
    tracks = [];
    filesListing = null;
    playlists = [];
    favorites = { artists: [], albums: [], tracks: [], playlists: [] };
    albumDetail = null;
    artistDetail = null;
    artistAllTracks = [];
    artistAllTracksId = null;
    playlistDetail = null;
    duplicates = [];
    renderers = [];
    activeRendererId = null;
    searchQuery = '';
    searchResults = null;
    selectedTrackIds = new Set();
    lastSelectedTrackId = null;
    selectedDirKeys = new Set();
    statusBanner = null;
  }

  async function initializeAppSession() {
    if (!uiConfig) return;
    if (uiConfig.library_id) setLibraryId(uiConfig.library_id);
    const initial = parseLocation(window.location.pathname, uiConfig.tabs, window.location.search);
    activeTab = initial.tab;
    filesFolder = initial.filesFolder;
    filesPath = initial.filesPath;
    currentScreen = initial.screen;
    historyIdx = 0;
    const initialState: RouteState = {
      screen: cloneScreen(initial.screen),
      tab: initial.tab,
      filesFolder: initial.filesFolder,
      filesPath: initial.filesPath,
      scrollY: 0,
      idx: 0,
    };
    window.history.replaceState(
      initialState,
      '',
      screenToPath(initial.screen, initial.tab, initial.filesFolder, initial.filesPath),
    );
    await loadScreenData(initial.screen);

    if (uiConfig.features.upnp_control_point) {
      const savedRid = localStorage.getItem('upnplay_cast_renderer');
      const tryRestoreCast = async (list: MediaRenderer[]): Promise<boolean> => {
        renderers = list;
        if (savedRid && list.some((r) => r.id === savedRid)) {
          activeRendererId = savedRid;
          await syncFromRendererSession(savedRid);
          return true;
        }
        return false;
      };
      api
        .renderers()
        .then(async (list) => {
          const restored = await tryRestoreCast(list);
          if (!restored && savedRid) {
            // Retry shortly after on-demand SSDP M-SEARCH responds
            window.setTimeout(async () => {
              try {
                const retryList = await api.renderers();
                await tryRestoreCast(retryList);
              } catch {
                // ignore
              }
            }, 1500);
          }
        })
        .catch(() => {});
    }
    connectWebSocket();
  }

  async function handleLogin(e: Event) {
    e.preventDefault();
    if (loginSubmitting) return;
    loginSubmitting = true;
    loginError = null;
    const wasAuthGate = needsAuth;
    try {
      await api.login(loginUser, loginPass);
      uiConfig = await api.uiConfig();
      showLoginModal = false;
      loginPass = '';
      showToast(`Signed in as ${uiConfig.username}`);
      if (wasAuthGate) {
        await initializeAppSession();
      } else {
        await reloadAfterAuthChange();
      }
    } catch (err) {
      if (err instanceof ApiError && err.status === 429) {
        const wait = err.retryAfter ? ` (${err.retryAfter}s)` : '';
        loginError = `Too many login attempts — please wait${wait}`;
        showToast(loginError);
      } else {
        loginError = 'Invalid username or password';
        showToast(loginError);
      }
    } finally {
      loginSubmitting = false;
    }
  }

  async function handleLogout() {
    await api.logout();
    uiConfig = await api.uiConfig();
    showHamburger = false;
    showToast('Signed out');
    if (uiConfig.auth_required && !uiConfig.is_authenticated) {
      clearPrivateState();
    } else {
      await reloadAfterAuthChange();
    }
  }

  async function openShareModal(pl: PlaylistDto) {
    shareModal = {
      playlistId: pl.id,
      title: pl.title,
      token: pl.share_token,
      loading: !pl.share_token,
    };
    if (!pl.share_token) {
      try {
        const res = await api.sharePlaylist(pl.id, false);
        if (shareModal && shareModal.playlistId === pl.id) {
          shareModal.token = res.share_token;
          shareModal.loading = false;
        }
        if (playlistDetail && playlistDetail.playlist.id === pl.id) {
          playlistDetail.playlist.share_token = res.share_token;
        }
        await loadTabData();
      } catch {
        if (shareModal) shareModal.loading = false;
        showToast('Failed to create share link');
      }
    }
  }

  async function regenerateShareLink() {
    if (!shareModal || shareModal.loading) return;
    shareModal.loading = true;
    try {
      const res = await api.sharePlaylist(shareModal.playlistId, true);
      if (shareModal) {
        shareModal.token = res.share_token;
        shareModal.loading = false;
      }
      if (playlistDetail && playlistDetail.playlist.id === shareModal?.playlistId) {
        playlistDetail.playlist.share_token = res.share_token;
      }
      showToast('Generated new share link');
      await loadTabData();
    } catch {
      if (shareModal) shareModal.loading = false;
      showToast('Failed to regenerate share link');
    }
  }

  async function revokeShareLink() {
    if (!shareModal || shareModal.loading) return;
    shareModal.loading = true;
    try {
      await api.revokePlaylistShare(shareModal.playlistId);
      if (playlistDetail && playlistDetail.playlist.id === shareModal.playlistId) {
        playlistDetail.playlist.share_token = null;
      }
      shareModal = null;
      showToast('Share link revoked');
      await loadTabData();
    } catch {
      if (shareModal) shareModal.loading = false;
      showToast('Failed to revoke share link');
    }
  }

  async function copyShareLink(token: string) {
    const url = `${window.location.origin}/playlists/shared/${encodeURIComponent(token)}`;
    try {
      await navigator.clipboard.writeText(url);
      showToast('Share link copied');
    } catch {
      showToast('Copy failed — select and copy the link manually');
    }
  }

  function editModalFieldsSnapshot(m: {
    title: string;
    display_title: string;
    artist: string;
    additional_artists: string[];
    newAdditionalArtist: string;
    album: string;
    year: string;
    release_country: string;
    label: string;
    catalog_number: string;
    release_format: string;
    disc_number: string;
    disc_subtitle: string;
    track_number: string;
  }): string {
    return JSON.stringify([
      m.title,
      m.display_title,
      m.artist,
      m.additional_artists,
      m.newAdditionalArtist,
      m.album,
      m.year,
      m.release_country,
      m.label,
      m.catalog_number,
      m.release_format,
      m.disc_number,
      m.disc_subtitle,
      m.track_number,
    ]);
  }

  function isEditModalDirty(): boolean {
    if (!editModal) return false;
    if (editModalFieldsSnapshot(editModal) !== editModal.initialFieldsSnapshot) return true;
    return JSON.stringify(editModal.pluginInputs) !== editModal.initialPluginSnapshot;
  }

  function isArtModalDirty(): boolean {
    if (!artModal) return false;
    return (
      artModal.pendingSource !== null ||
      artModal.urlInput.trim() !== '' ||
      artModal.selectedCandidate !== ''
    );
  }

  function addEditAdditionalArtist() {
    if (!editModal) return;
    const raw = editModal.newAdditionalArtist.trim();
    if (!raw) return;
    const exists = editModal.additional_artists.some(
      (a) => a.trim().toLowerCase() === raw.toLowerCase(),
    );
    if (!exists) {
      editModal.additional_artists = [...editModal.additional_artists, raw];
    }
    editModal.newAdditionalArtist = '';
  }

  function removeEditAdditionalArtist(index: number) {
    if (!editModal) return;
    editModal.additional_artists = editModal.additional_artists.filter((_, i) => i !== index);
  }

  async function openEditModal(kind: 'track' | 'album' | 'artist', it: any) {
    const initialExtras: string[] =
      kind === 'track' && Array.isArray(it.additional_artists)
        ? it.additional_artists.map((a: any) => String(a?.name ?? '')).filter(Boolean)
        : [];
    const fields = {
      title: it.title ?? it.name ?? '',
      display_title: it.display_title ?? '',
      artist: it.artist_name ?? '',
      additional_artists: [...initialExtras],
      newAdditionalArtist: '',
      album: it.album_title ?? '',
      year: it.year ? String(it.year) : '',
      release_country: it.release_country ?? '',
      label: it.label ?? '',
      catalog_number: it.catalog_number ?? '',
      release_format: it.release_format ?? '',
      disc_number: it.disc_number ? String(it.disc_number) : '',
      disc_subtitle: it.disc_subtitle ?? '',
      track_number: it.track_number ? String(it.track_number) : '',
    };
    editModal = {
      kind,
      id: it.id,
      ...fields,
      initialDisplayTitle: fields.display_title,
      initialAdditionalArtists: [...initialExtras],
      initialYear: fields.year,
      initialReleaseCountry: fields.release_country,
      initialLabel: fields.label,
      initialCatalogNumber: fields.catalog_number,
      initialReleaseFormat: fields.release_format,
      pluginInputs: {},
      pluginResolved: {},
      pluginPermalinks: {},
      initialFieldsSnapshot: editModalFieldsSnapshot(fields),
      initialPluginSnapshot: '{}',
    };

    if (kind === 'track' && artists.length === 0) {
      api.artists().then((list) => {
        if (artists.length === 0) artists = list;
      }).catch(() => {});
    }

    if (!uiConfig?.features.plugins) return;

    try {
      const [plugins, data] = await Promise.all([
        adminPluginsLoaded ? Promise.resolve(adminPlugins) : api.adminPlugins(),
        api.entityPluginData(kind, it.id),
      ]);
      if (!adminPluginsLoaded) {
        adminPlugins = plugins;
        adminPluginsLoaded = true;
      }
      if (!editModal || editModal.kind !== kind || editModal.id !== it.id) return;

      const byPlugin = new Map(data.map((d) => [d.plugin_name, d]));
      const nextInputs: Record<string, Record<string, string>> = {};
      const nextResolved: Record<string, Record<string, string>> = {};
      const nextPermalinks: Record<string, string | null> = {};

      for (const p of plugins) {
        const fields = p.inputs?.[kind] ?? [];
        if (!fields.length) continue;
        const saved = byPlugin.get(p.name);
        const inp: Record<string, string> = {};
        const res: Record<string, string> = {};
        for (const f of fields) {
          const sv = saved?.input?.[f.key];
          inp[f.key] = typeof sv === 'string' ? sv : sv != null ? String(sv) : '';
          const rv = saved?.resolved?.[f.key];
          if (rv != null && String(rv).trim()) res[f.key] = String(rv);
        }
        nextInputs[p.name] = inp;
        nextResolved[p.name] = res;
        nextPermalinks[p.name] = saved?.permalink ?? null;
      }
      editModal.pluginInputs = nextInputs;
      editModal.pluginResolved = nextResolved;
      editModal.pluginPermalinks = nextPermalinks;
      editModal.initialPluginSnapshot = JSON.stringify(nextInputs);
    } catch {
      // Ignore if plugins endpoint unavailable
    }
  }

  async function finishEntityEdit(
    kind: 'album' | 'artist',
    sourceId: number,
    res: { id: number; merged: boolean },
    targetName?: string,
  ) {
    mergeConfirmModal = null;
    editModal = null;
    if (res.merged) {
      showToast(targetName ? `Merged into ${targetName}` : `Merged ${kind}`);
      if (
        (kind === 'album' && currentScreen.kind === 'album' && currentScreen.id === sourceId) ||
        (kind === 'artist' &&
          (currentScreen.kind === 'artist' || currentScreen.kind === 'artist_tracks') &&
          currentScreen.id === sourceId)
      ) {
        goBack();
        return;
      }
    } else {
      showToast('Metadata saved');
    }
    await loadScreenData(currentScreen);
  }

  async function submitEdit(e: Event) {
    e.preventDefault();
    if (!editModal) return;
    const modal = editModal;
    const hasPluginInputs = Object.keys(modal.pluginInputs).length > 0;
    const plugin_inputs = hasPluginInputs ? modal.pluginInputs : undefined;
    if (modal.kind === 'track') {
      const pendingExtra = modal.newAdditionalArtist.trim();
      const finalExtras = [...modal.additional_artists];
      if (
        pendingExtra &&
        !finalExtras.some((a) => a.trim().toLowerCase() === pendingExtra.toLowerCase())
      ) {
        finalExtras.push(pendingExtra);
      }
      const extrasChanged =
        JSON.stringify(finalExtras) !== JSON.stringify(modal.initialAdditionalArtists);
      const displayTitleChanged =
        modal.display_title.trim() !== modal.initialDisplayTitle.trim();
      await api.editTrack(modal.id, {
        title: modal.title.trim() || undefined,
        display_title: displayTitleChanged ? modal.display_title.trim() : undefined,
        artist: modal.artist.trim() || undefined,
        additional_artists: extrasChanged ? finalExtras : undefined,
        album: modal.album.trim() || undefined,
        year: modal.year ? Number(modal.year) : undefined,
        disc_number: modal.disc_number ? Number(modal.disc_number) : undefined,
        disc_subtitle: modal.disc_subtitle.trim() || undefined,
        track_number: modal.track_number ? Number(modal.track_number) : undefined,
        plugin_inputs,
      });
      editModal = null;
      showToast('Metadata saved');
      await loadScreenData(currentScreen);
      return;
    }

    const yearTrimmed = modal.year.trim();
    const clearYear = modal.initialYear.trim() !== '' && yearTrimmed === '';
    const countryChanged = modal.release_country.trim() !== modal.initialReleaseCountry.trim();
    const labelChanged = modal.label.trim() !== modal.initialLabel.trim();
    const catalogChanged = modal.catalog_number.trim() !== modal.initialCatalogNumber.trim();
    const formatChanged = modal.release_format.trim() !== modal.initialReleaseFormat.trim();
    const payload: Record<string, unknown> =
      modal.kind === 'album'
        ? {
            title: modal.title.trim() || undefined,
            artist: modal.artist.trim() || undefined,
            year: yearTrimmed ? Number(yearTrimmed) : undefined,
            clear_year: clearYear || undefined,
            release_country: countryChanged ? modal.release_country.trim() : undefined,
            label: labelChanged ? modal.label.trim() : undefined,
            catalog_number: catalogChanged ? modal.catalog_number.trim() : undefined,
            release_format: formatChanged ? modal.release_format.trim() : undefined,
            plugin_inputs,
          }
        : {
            name: modal.title.trim() || undefined,
            plugin_inputs,
          };

    try {
      const res =
        modal.kind === 'album'
          ? await api.editAlbum(modal.id, payload)
          : await api.editArtist(modal.id, payload);
      await finishEntityEdit(modal.kind, modal.id, res);
    } catch (err) {
      if (
        err instanceof ApiError &&
        err.status === 409 &&
        err.data &&
        typeof err.data === 'object' &&
        (err.data as any).conflict === true
      ) {
        const conflict = err.data as {
          entity_type: 'album' | 'artist';
          target_id: number;
          target_name: string;
        };
        mergeConfirmModal = {
          entityType: conflict.entity_type,
          targetId: conflict.target_id,
          targetName: conflict.target_name,
          sourceId: modal.id,
          payload,
          merging: false,
        };
        return;
      }
      showToast('Failed to save metadata');
    }
  }

  async function confirmMerge() {
    if (!mergeConfirmModal || mergeConfirmModal.merging) return;
    mergeConfirmModal.merging = true;
    const { entityType, sourceId, targetName, payload } = mergeConfirmModal;
    try {
      const mergedPayload = { ...payload, confirm_merge: true };
      const res =
        entityType === 'album'
          ? await api.editAlbum(sourceId, mergedPayload)
          : await api.editArtist(sourceId, mergedPayload);
      await finishEntityEdit(entityType, sourceId, res, targetName);
    } catch {
      if (mergeConfirmModal) mergeConfirmModal.merging = false;
      showToast(`Failed to merge ${entityType}`);
    }
  }

  async function keepAsSeparateVariant() {
    if (!mergeConfirmModal || mergeConfirmModal.merging || mergeConfirmModal.entityType !== 'album') return;
    mergeConfirmModal.merging = true;
    const { sourceId, payload } = mergeConfirmModal;
    try {
      const res = await api.editAlbum(sourceId, { ...payload, keep_separate: true });
      mergeConfirmModal = null;
      editModal = null;
      showToast('Saved as separate variant');
      await loadScreenData(currentScreen);
      void res;
    } catch {
      if (mergeConfirmModal) mergeConfirmModal.merging = false;
      showToast('Failed to save album variant');
    }
  }

  async function submitDiscEdit(e: Event) {
    e.preventDefault();
    if (!discModal || discModal.saving) return;
    discModal.saving = true;
    try {
      await api.editAlbumDisc(discModal.albumId, discModal.disc, discModal.subtitle.trim());
      discModal = null;
      showToast('Disc name saved');
      await loadScreenData(currentScreen, { preserveExisting: true });
    } catch {
      if (discModal) discModal.saving = false;
      showToast('Failed to save disc name');
    }
  }

  async function openMergeAlbumsModal(al: AlbumDto) {
    mergeAlbumsModal = {
      albumId: al.id,
      albumTitle: al.title,
      candidates: [],
      loading: true,
      error: null,
      merging: false,
    };
    try {
      const candidates = await api.albumMergeCandidates(al.id);
      if (!mergeAlbumsModal || mergeAlbumsModal.albumId !== al.id) return;
      mergeAlbumsModal = {
        ...mergeAlbumsModal,
        candidates,
        loading: false,
      };
    } catch {
      if (!mergeAlbumsModal || mergeAlbumsModal.albumId !== al.id) return;
      mergeAlbumsModal = {
        ...mergeAlbumsModal,
        loading: false,
        error: 'Failed to load albums with the same title.',
      };
    }
  }

  async function submitMergeAlbums(
    targetAlbumId: number,
    sourceAlbumIds: number[],
    markAsCompilation: boolean,
  ) {
    if (!mergeAlbumsModal || mergeAlbumsModal.merging) return;
    mergeAlbumsModal.merging = true;
    try {
      const res = await api.mergeAlbums(targetAlbumId, sourceAlbumIds, markAsCompilation);
      mergeAlbumsModal = null;
      if (res.merged_count > 0) {
        showToast(
          `Merged ${res.merged_count + 1} albums${res.is_compilation ? ' as compilation' : ''}`,
        );
      } else if (res.is_compilation) {
        showToast('Marked album as compilation');
      }
      if (
        currentScreen.kind === 'album' &&
        sourceAlbumIds.includes(currentScreen.id)
      ) {
        navigate({ kind: 'album', id: targetAlbumId });
      } else {
        await loadScreenData(currentScreen);
      }
    } catch {
      if (mergeAlbumsModal) mergeAlbumsModal.merging = false;
      showToast('Failed to merge albums');
    }
  }

  function openDeleteModal(kind: 'track' | 'album', item: any) {
    deleteModal = {
      kind,
      id: item.id,
      name: item.title ?? '',
      trackCount: kind === 'album' ? (item.track_count ?? 0) : 1,
      confirmInput: '',
      deleting: false,
    };
  }

  async function submitDelete(e: Event) {
    e.preventDefault();
    if (!deleteModal || deleteModal.deleting) return;
    if (deleteModal.confirmInput.trim() !== deleteModal.name.trim()) return;
    deleteModal.deleting = true;
    const { kind, id, confirmInput } = deleteModal;
    try {
      const res =
        kind === 'track'
          ? await api.deleteTrack(id, confirmInput)
          : await api.deleteAlbum(id, confirmInput);

      // Remove deleted track(s) from the playback queue
      const prevPlayingId = queue[queueIndex]?.id ?? null;
      const nextQueue = queue.filter((t) =>
        kind === 'track' ? t.id !== id : t.album_id !== id,
      );
      if (nextQueue.length !== queue.length) {
        queue = nextQueue;
        if (queue.length === 0) {
          queueIndex = -1;
          if (audioEl) {
            audioEl.pause();
            audioEl.removeAttribute('src');
          }
          isPlaying = false;
        } else if (prevPlayingId !== null) {
          const idx = queue.findIndex((t) => t.id === prevPlayingId);
          queueIndex = idx >= 0 ? idx : Math.min(queueIndex, queue.length - 1);
        }
      }

      deleteModal = null;
      const countLabel =
        res.deleted_tracks === 1 ? '1 track' : `${res.deleted_tracks} tracks`;
      showToast(`Deleted ${countLabel}`);

      if (
        (kind === 'album' && currentScreen.kind === 'album' && currentScreen.id === id) ||
        (res.deleted_albums > 0 && currentScreen.kind === 'album') ||
        (res.deleted_artists > 0 &&
          (currentScreen.kind === 'artist' || currentScreen.kind === 'artist_tracks'))
      ) {
        goBack();
      } else {
        await loadScreenData(currentScreen);
      }
    } catch {
      if (deleteModal) deleteModal.deleting = false;
      showToast(`Failed to delete ${kind}`);
    }
  }

  function pluginActionsFor(
    scope: 'album' | 'artist' | 'track',
  ): Array<{ plugin: PluginInfo; action: PluginActionDef }> {
    if (!uiConfig?.is_admin || !uiConfig?.features.plugins) return [];
    const out: Array<{ plugin: PluginInfo; action: PluginActionDef }> = [];
    for (const plugin of adminPlugins) {
      for (const action of plugin.actions?.[scope] ?? []) {
        out.push({ plugin, action });
      }
    }
    return out;
  }

  async function triggerAlbumPluginAction(
    albumId: number,
    plugin: PluginInfo,
    action: PluginActionDef,
  ) {
    const pluginDisplayName = plugin.display_name || plugin.name;
    pluginTrackSyncModal = {
      albumId,
      pluginName: plugin.name,
      pluginDisplayName,
      actionId: action.id,
      actionLabel: action.label,
      loading: true,
      applying: false,
      error: null,
      preview: null,
      applyAlbumMetadata: false,
      selectedTrackIds: new Set(),
    };
    try {
      const preview = await api.runAlbumPluginAction(albumId, plugin.name, action.id);
      if (!pluginTrackSyncModal || pluginTrackSyncModal.albumId !== albumId) return;
      const preselected = new Set<number>();
      for (const m of preview.matches) {
        if (m.matched && m.changed) preselected.add(m.track_id);
      }
      pluginTrackSyncModal = {
        ...pluginTrackSyncModal,
        loading: false,
        preview,
        applyAlbumMetadata: Boolean(preview.album?.changed),
        selectedTrackIds: preselected,
      };
    } catch {
      if (!pluginTrackSyncModal || pluginTrackSyncModal.albumId !== albumId) return;
      pluginTrackSyncModal = {
        ...pluginTrackSyncModal,
        loading: false,
        error: `Failed to fetch album details from ${pluginDisplayName}. Check plugin configuration and try again.`,
      };
    }
  }

  function togglePluginSyncAlbumMetadata() {
    if (!pluginTrackSyncModal) return;
    pluginTrackSyncModal.applyAlbumMetadata = !pluginTrackSyncModal.applyAlbumMetadata;
  }

  function togglePluginSyncTrack(trackId: number) {
    if (!pluginTrackSyncModal) return;
    const next = new Set(pluginTrackSyncModal.selectedTrackIds);
    if (next.has(trackId)) next.delete(trackId);
    else next.add(trackId);
    pluginTrackSyncModal.selectedTrackIds = next;
  }

  async function applyPluginTrackSync() {
    if (!pluginTrackSyncModal || pluginTrackSyncModal.applying || !pluginTrackSyncModal.preview) return;
    const { albumId, preview, applyAlbumMetadata, selectedTrackIds, pluginDisplayName } = pluginTrackSyncModal;
    const albumPayload =
      applyAlbumMetadata && preview.album
        ? {
            title: preview.album.proposed_title,
            year: preview.album.proposed_year,
            label: preview.album.proposed_label,
            release_date: preview.album.proposed_release_date,
            release_country: preview.album.proposed_release_country,
            catalog_number: preview.album.proposed_catalog_number,
            release_format: preview.album.proposed_release_format,
            description: preview.album.proposed_description,
            genres: preview.album.proposed_genres,
          }
        : null;
    const updates = preview.matches
      .filter((m) => m.matched && selectedTrackIds.has(m.track_id))
      .map((m) => ({
        track_id: m.track_id,
        title: m.proposed_title,
        disc_number: m.proposed_disc_number,
        track_number: m.proposed_track_number,
        disc_subtitle: m.proposed_disc_subtitle,
      }));
    if (!albumPayload && !updates.length) return;
    pluginTrackSyncModal.applying = true;
    try {
      const res = await api.applyAlbumTrackUpdates(albumId, updates, albumPayload);
      pluginTrackSyncModal = null;
      const parts: string[] = [];
      if (res.album_updated) parts.push('album metadata');
      if (res.updated > 0) parts.push(`${res.updated} ${res.updated === 1 ? 'track' : 'tracks'}`);
      showToast(
        parts.length > 0
          ? `Updated ${parts.join(' and ')} from ${pluginDisplayName}`
          : `No changes applied from ${pluginDisplayName}`,
      );
      await loadScreenData(currentScreen, { preserveExisting: true });
    } catch {
      if (pluginTrackSyncModal) pluginTrackSyncModal.applying = false;
      showToast('Failed to apply track updates');
    }
  }

  $effect(() => {
    if (!showHamburger && !showCastPicker && !showBulkMenu) return;
    const closePopovers = (ev?: Event) => {
      if (ev?.type === 'scroll' && ev.target instanceof Element && ev.target.closest('.popover')) {
        return;
      }
      if (ev?.type === 'visibilitychange' && !document.hidden) return;
      showHamburger = false;
      showCastPicker = false;
      showBulkMenu = false;
    };
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape') closePopovers();
    };
    document.addEventListener('scroll', closePopovers, { capture: true, passive: true });
    window.addEventListener('blur', closePopovers);
    window.addEventListener('resize', closePopovers);
    document.addEventListener('visibilitychange', closePopovers);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('scroll', closePopovers, { capture: true } as any);
      window.removeEventListener('blur', closePopovers);
      window.removeEventListener('resize', closePopovers);
      document.removeEventListener('visibilitychange', closePopovers);
      window.removeEventListener('keydown', onKeyDown);
    };
  });

  function trackPluginActions(): Array<{ plugin: PluginInfo; action: PluginActionDef }> {
    if (!uiConfig?.features.plugins || !uiConfig?.is_admin) return [];
    const out: Array<{ plugin: PluginInfo; action: PluginActionDef }> = [];
    for (const p of adminPlugins) {
      for (const a of p.actions?.track ?? []) {
        if (a.kind === 'recognize_track') continue;
        out.push({ plugin: p, action: a });
      }
    }
    return out;
  }

  function recognizePlugins(): PluginInfo[] {
    if (!uiConfig?.features.plugins || !uiConfig?.is_admin) return [];
    return adminPlugins.filter((p) =>
      (p.actions?.track ?? []).some((a) => a.kind === 'recognize_track'),
    );
  }

  async function runBulkTrackPluginAction(
    plugin: PluginInfo,
    action: PluginActionDef,
    tracks: TrackDto[],
  ) {
    if (!tracks.length) return;
    showBulkMenu = false;
    const pluginLabel = plugin.display_name || plugin.name;
    bulkTrackAlbumModal = {
      pluginLabel,
      actionLabel: action.label,
      loading: true,
      error: null,
      preview: null,
    };
    try {
      const preview = await api.previewTracksPluginAction(
        plugin.name,
        action.id,
        tracks.map((t) => t.id),
      );
      if (bulkTrackAlbumModal) {
        bulkTrackAlbumModal = {
          ...bulkTrackAlbumModal,
          loading: false,
          preview,
        };
      }
    } catch {
      if (bulkTrackAlbumModal) {
        bulkTrackAlbumModal = {
          ...bulkTrackAlbumModal,
          loading: false,
          error: `Failed to query ${pluginLabel}.`,
        };
      }
    }
  }

  async function openPruneTwinsModal(tracks: TrackDto[]) {
    if (!tracks.length) return;
    showBulkMenu = false;
    pruneTwinsModal = {
      selectedCount: tracks.length,
      loading: true,
      error: null,
      preview: null,
    };
    try {
      const scopeIds = currentVisibleTracks().map((t) => t.id);
      const preview = await api.previewTrackTwins(
        tracks.map((t) => t.id),
        scopeIds.length > 0 ? scopeIds : undefined,
      );
      if (pruneTwinsModal) {
        pruneTwinsModal = {
          ...pruneTwinsModal,
          loading: false,
          preview,
        };
      }
    } catch {
      if (pruneTwinsModal) {
        pruneTwinsModal = {
          ...pruneTwinsModal,
          loading: false,
          error: 'Failed to inspect selected tracks for digital twins.',
        };
      }
    }
  }

  function openBulkEditModal() {
    const trackIds = Array.from(selectedTrackIds);
    if (!trackIds.length) return;
    showBulkMenu = false;
    bulkEditModal = {
      trackIds,
      artist: '',
      titleSource: '',
      displayTitleSource: '',
      album: '',
      discNumber: '',
      discTotal: '',
      saving: false,
    };
  }

  async function submitBulkEdit(e: Event) {
    e.preventDefault();
    if (!bulkEditModal || bulkEditModal.saving) return;
    const payload: Record<string, unknown> = {};
    const titleSource = bulkEditModal.titleSource.trim();
    const displayTitleSource = bulkEditModal.displayTitleSource.trim();
    const artist = bulkEditModal.artist.trim();
    const album = bulkEditModal.album.trim();
    const discRaw = String(bulkEditModal.discNumber ?? '').trim();
    const totalRaw = String(bulkEditModal.discTotal ?? '').trim();

    if (titleSource) payload.title_source = titleSource;
    if (displayTitleSource) payload.display_title_source = displayTitleSource;
    if (artist) payload.artist = artist;
    if (album) payload.album = album;
    if (discRaw) {
      const disc = Number(discRaw);
      if (!Number.isInteger(disc) || disc < 1) {
        showToast('Enter a valid disk number (1 or higher)');
        return;
      }
      payload.disc_number = disc;
    }
    if (totalRaw) {
      const total = Number(totalRaw);
      if (!Number.isInteger(total) || total < 1) {
        showToast('Enter a valid total disks number (1 or higher)');
        return;
      }
      payload.disc_total = total;
    }
    if (Object.keys(payload).length === 0) {
      showToast('Enter at least one field to update');
      return;
    }

    bulkEditModal.saving = true;
    const ids = bulkEditModal.trackIds;
    try {
      await Promise.all(ids.map((id) => api.editTrack(id, payload)));
      bulkEditModal = null;
      selectedTrackIds = new Set();
      showToast(`Updated ${ids.length} ${ids.length === 1 ? 'track' : 'tracks'}`);
      await loadScreenData(currentScreen, { preserveExisting: true });
    } catch {
      if (bulkEditModal) bulkEditModal.saving = false;
      showToast('Failed to update selected tracks');
    }
  }

  async function submitEncoding(e: Event) {
    e.preventDefault();
    if (!encodingModal) return;
    await api.rescanEncoding(encodingModal.kind, encodingModal.id, encodingModal.encoding);
    encodingModal = null;
    showToast('Encoding re-scan queued');
  }

  async function triggerEntityRescan(kind: 'album' | 'artist', id: number) {
    await api.rescanEntity(kind, id);
    showToast(`Re-scanning ${kind} files and plugins`);
  }

  async function triggerWriteTags(kind: 'track' | 'album' | 'artist', id: number) {
    if (!confirm('Write displayed tags and art into the underlying audio file(s)?')) return;
    await api.writeTags(kind, id);
    showToast('Tag write-back queued');
  }

  function logoCapablePlugins(): PluginInfo[] {
    return adminPlugins.filter((p) => {
      if (!p.capabilities.includes('artist')) return false;
      const prov = p.provides?.artist;
      return Array.isArray(prov) && prov.includes('logo');
    });
  }

  async function openLogoModal(artist: {
    id: number;
    name: string;
    logo_art_id?: number | null;
    show_name_with_logo?: boolean;
  }) {
    logoModal = {
      id: artist.id,
      name: artist.name,
      currentLogoArtId: artist.logo_art_id ?? null,
      showNameWithLogo: artist.show_name_with_logo !== false,
    };
    if (uiConfig?.features.plugins && !adminPluginsLoaded) {
      try {
        adminPlugins = await api.adminPlugins();
        adminPluginsLoaded = true;
      } catch {}
    }
  }

  function artCapablePlugins(kind: 'track' | 'album' | 'artist' | 'playlist'): PluginInfo[] {
    if (kind === 'playlist') return [];
    return adminPlugins.filter((p) => {
      if (!p.capabilities.includes(kind)) return false;
      const prov = p.provides?.[kind];
      return !prov || prov.length === 0 || prov.includes('art');
    });
  }

  function closeArtModal() {
    if (artModal?.pendingSource?.kind === 'file') {
      URL.revokeObjectURL(artModal.pendingSource.objectUrl);
    }
    artModal = null;
  }

  async function openArtModal(
    kind: 'track' | 'album' | 'artist' | 'playlist',
    id: number,
    currentArtId: number | null,
  ) {
    closeArtModal();
    artModal = {
      kind,
      id,
      previewUrl: artUrl(currentArtId, false),
      pendingSource: null,
      urlInput: '',
      candidates: [],
      selectedCandidate: '',
      selectedPlugin: '',
      queryingPlugin: false,
      pluginOptions: [],
      selectedPluginOptionIndex: null,
      pluginPermalink: null,
      pluginResultName: null,
      saving: false,
      error: null,
    };

    if (kind === 'playlist') return;

    try {
      const [candidates, plugins] = await Promise.all([
        kind === 'artist' ? Promise.resolve([]) : api.artCandidates(kind, id),
        uiConfig?.features.plugins && uiConfig?.is_admin && !adminPluginsLoaded
          ? api.adminPlugins()
          : Promise.resolve(adminPlugins),
      ]);
      if (!adminPluginsLoaded && uiConfig?.features.plugins && uiConfig?.is_admin) {
        adminPlugins = plugins;
        adminPluginsLoaded = true;
      }
      if (!artModal || artModal.kind !== kind || artModal.id !== id) return;
      artModal.candidates = candidates;
      const eligible = artCapablePlugins(kind);
      if (eligible.length > 0) {
        artModal.selectedPlugin = eligible[0].name;
      }
    } catch {
      // Ignore optional candidate/plugin load failures
    }
  }

  function onArtFilePicked(ev: Event) {
    if (!artModal) return;
    const input = ev.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;
    if (artModal.pendingSource?.kind === 'file') {
      URL.revokeObjectURL(artModal.pendingSource.objectUrl);
    }
    const objectUrl = URL.createObjectURL(file);
    artModal.previewUrl = objectUrl;
    artModal.pendingSource = { kind: 'file', file, objectUrl };
    artModal.selectedCandidate = '';
    artModal.selectedPluginOptionIndex = null;
    artModal.error = null;
  }

  function onArtUrlInput(val: string) {
    if (!artModal) return;
    artModal.urlInput = val;
    const trimmed = val.trim();
    if (trimmed.startsWith('http://') || trimmed.startsWith('https://')) {
      if (artModal.pendingSource?.kind === 'file') {
        URL.revokeObjectURL(artModal.pendingSource.objectUrl);
      }
      artModal.previewUrl = api.artProxyUrl(trimmed);
      artModal.pendingSource = { kind: 'url', url: trimmed };
      artModal.selectedCandidate = '';
      artModal.selectedPluginOptionIndex = null;
      artModal.error = null;
    }
  }

  function onArtCandidateSelected(cid: string) {
    if (!artModal) return;
    artModal.selectedCandidate = cid;
    if (!cid) return;
    if (artModal.pendingSource?.kind === 'file') {
      URL.revokeObjectURL(artModal.pendingSource.objectUrl);
    }
    artModal.previewUrl = api.artCandidatePreviewUrl(cid);
    artModal.pendingSource = { kind: 'candidate', id: cid };
    artModal.selectedPluginOptionIndex = null;
    artModal.error = null;
  }

  function selectArtPluginOption(index: number) {
    if (!artModal) return;
    const opt = artModal.pluginOptions[index];
    if (!opt) return;
    if (artModal.pendingSource?.kind === 'file') {
      URL.revokeObjectURL(artModal.pendingSource.objectUrl);
    }
    if (opt.url) {
      artModal.previewUrl = api.artProxyUrl(opt.url);
      artModal.pendingSource = { kind: 'url', url: opt.url };
    } else if (opt.data_url) {
      artModal.previewUrl = opt.data_url;
      artModal.pendingSource = { kind: 'data_url', data_url: opt.data_url };
    } else {
      return;
    }
    artModal.selectedCandidate = '';
    artModal.selectedPluginOptionIndex = index;
    artModal.error = null;
  }

  async function queryArtFromPlugin() {
    if (!artModal || !artModal.selectedPlugin || artModal.queryingPlugin) return;
    artModal.queryingPlugin = true;
    artModal.error = null;
    const pluginName = artModal.selectedPlugin;
    const pluginLabel =
      adminPlugins.find((p) => p.name === pluginName)?.display_name || pluginName;
    try {
      const res = await api.queryPluginArt(artModal.kind, artModal.id, pluginName);
      if (!artModal) return;
      const opts = res.options ?? [];
      if (res.found && opts.length > 0) {
        artModal.pluginOptions = opts;
        artModal.pluginPermalink = res.permalink ?? null;
        artModal.pluginResultName = pluginLabel;
        selectArtPluginOption(0);
      } else if (res.found && (res.art_url || res.data_url)) {
        artModal.pluginOptions = [
          {
            url: res.art_url,
            data_url: res.data_url,
            preview_url: null,
            label: null,
            width: null,
            height: null,
            likes: null,
          },
        ];
        artModal.pluginPermalink = res.permalink ?? null;
        artModal.pluginResultName = pluginLabel;
        selectArtPluginOption(0);
      } else {
        artModal.pluginOptions = [];
        artModal.selectedPluginOptionIndex = null;
        artModal.pluginPermalink = null;
        artModal.pluginResultName = null;
        artModal.error = 'No art returned by this plugin.';
      }
    } catch {
      if (artModal) artModal.error = 'Failed to query plugin for art.';
    } finally {
      if (artModal) artModal.queryingPlugin = false;
    }
  }

  async function saveArtModal(e: Event) {
    e.preventDefault();
    if (!artModal || !artModal.pendingSource || artModal.saving) return;
    artModal.saving = true;
    artModal.error = null;
    try {
      const { kind, id, pendingSource } = artModal;
      if (kind === 'playlist') {
        if (pendingSource.kind === 'file') {
          await api.uploadPlaylistArt(id, pendingSource.file);
        } else if (pendingSource.kind === 'url' || pendingSource.kind === 'data_url') {
          await api.savePlaylistArtFromSource(id, pendingSource);
        }
      } else if (pendingSource.kind === 'file') {
        await api.uploadArt(kind, id, pendingSource.file);
      } else {
        await api.saveArtFromSource(kind, id, pendingSource);
      }
      closeArtModal();
      showToast('Art saved');
      await Promise.all([loadScreenData(currentScreen, { preserveExisting: true }), loadTabData()]);
    } catch {
      if (artModal) {
        artModal.error = 'Failed to save art. Check that the selected image or URL is valid.';
        artModal.saving = false;
      }
    }
  }

  function groupByDisc(list: TrackDto[]) {
    const map = new Map<number, { disc: number; subtitle: string | null; tracks: TrackDto[] }>();
    for (const t of list) {
      const d = t.disc_number ?? 1;
      let group = map.get(d);
      if (!group) {
        group = { disc: d, subtitle: t.disc_subtitle?.trim() || null, tracks: [] };
        map.set(d, group);
      } else if (!group.subtitle && t.disc_subtitle?.trim()) {
        group.subtitle = t.disc_subtitle.trim();
      }
      group.tracks.push(t);
    }
    return Array.from(map.values())
      .sort((a, b) => a.disc - b.disc)
      .map((g) => ({
        ...g,
        tracks: g.tracks.sort(
          (a, b) => (a.track_number ?? 9999) - (b.track_number ?? 9999) || a.title.localeCompare(b.title),
        ),
      }));
  }

  onMount(async () => {
    setupMediaSessionHandlers();
    setOnUnauthorized(() => {
      if (uiConfig?.auth_required && uiConfig.is_authenticated) {
        clearPrivateState();
        uiConfig = { ...uiConfig, is_authenticated: false, is_admin: false, username: '', role: 'anonymous' };
        loginError = 'Session expired — please sign in again';
      }
    });
    uiConfig = await api.uiConfig();
    const savedTheme = (localStorage.getItem('upnplay_theme') as any) || uiConfig.default_theme;
    applyTheme(savedTheme);
    viewMode = (localStorage.getItem('upnplay_view') as any) || uiConfig.default_view;
    if (uiConfig.auth_required && !uiConfig.is_authenticated) {
      document.title = `Sign In — ${uiConfig.friendly_name}`;
      return;
    }
    await initializeAppSession();
  });
</script>

<svelte:window
  onclick={() => { contextMenu = null; showHamburger = false; showCastPicker = false; showBulkMenu = false; }}
  onpopstate={onPopState}
/>

<audio
  bind:this={audioEl}
  ontimeupdate={onAudioTimeUpdate}
  onplay={() => {
    isPlaying = true;
    syncMediaSessionState();
  }}
  onpause={() => {
    isPlaying = false;
    syncMediaSessionState();
  }}
  onloadedmetadata={() => {
    if (activeRendererId) return;
    if (audioEl && Number.isFinite(audioEl.duration) && audioEl.duration > 0) {
      duration = audioEl.duration;
    }
    if (audioEl && pendingSeekTime !== null) {
      const target = Math.min(
        pendingSeekTime,
        Number.isFinite(audioEl.duration) && audioEl.duration > 0 ? audioEl.duration - 0.25 : pendingSeekTime,
      );
      pendingSeekTime = null;
      if (target > 0) {
        audioEl.currentTime = target;
        currentTime = target;
      }
    }
    updateMediaSessionPosition();
  }}
  ondurationchange={() => {
    if (activeRendererId) return;
    if (audioEl && Number.isFinite(audioEl.duration) && audioEl.duration > 0) {
      duration = audioEl.duration;
    }
    updateMediaSessionPosition();
  }}
  onseeked={() => {
    if (activeRendererId) return;
    if (audioEl) currentTime = audioEl.currentTime;
    updateMediaSessionPosition();
  }}
  onended={() => {
    if (activeRendererId) return;
    if (queueIndex < queue.length - 1) {
      stepTrack(1);
    } else {
      isPlaying = false;
      syncMediaSessionState();
    }
  }}
  style="display:none"
></audio>

{#if needsAuth}
  <div class="auth-gate">
    <form class="auth-card" onsubmit={handleLogin}>
      <div class="auth-brand">{uiConfig?.friendly_name ?? 'UPnPlay'}</div>
      <p class="auth-sub">Sign in to access this music library.</p>
      {#if !uiConfig?.has_users}
        <p class="auth-error">No users are configured on this server.</p>
      {:else}
        {#if loginError}
          <p class="auth-error">{loginError}</p>
        {/if}
        <input
          placeholder="Username"
          autocomplete="username"
          bind:value={loginUser}
          disabled={loginSubmitting}
          required
        />
        <input
          type="password"
          placeholder="Password"
          autocomplete="current-password"
          bind:value={loginPass}
          disabled={loginSubmitting}
          required
        />
        <button type="submit" class="pill-btn primary full" disabled={loginSubmitting}>
          {loginSubmitting ? 'Signing in...' : 'Sign In'}
        </button>
      {/if}
    </form>
  </div>
{:else if uiConfig}
<div class="shell">
  <div class="sticky-chrome">
  <!-- Top Header -->
  <header class="topbar">
    <div class="topbar-left">
      {#if currentScreen.kind !== 'main'}
        <button class="circle-btn sm" aria-label="Back" onclick={goBack}>
          <Icon name="back" size={16} />
        </button>
      {/if}
      <button class="brand" onclick={() => selectTab(uiConfig?.tabs[0] || 'albums')}>
        {uiConfig?.friendly_name ?? 'UPnPlay'}
      </button>
    </div>

    {#if uiConfig?.features.search}
      <div class="search-wrap">
        <input
          type="search"
          placeholder="Search artists, albums, tracks..."
          bind:value={searchQuery}
          oninput={onSearchInput}
        />
      </div>
    {/if}

    <div class="topbar-right">
      <button
        class="circle-btn sm"
        aria-label="Toggle tiles or rows"
        title="Toggle Tiles / Rows"
        onclick={() => {
          viewMode = viewMode === 'tiles' ? 'rows' : 'tiles';
          localStorage.setItem('upnplay_view', viewMode);
        }}
      >
        <Icon name={viewMode === 'tiles' ? 'list' : 'grid'} size={16} />
      </button>

      <div class="menu-anchor">
        <button
          class="circle-btn sm"
          aria-label="Menu"
          onclick={(e) => { e.stopPropagation(); showHamburger = !showHamburger; }}
        >
          <Icon name="more" size={16} />
        </button>
        {#if showHamburger}
          <div class="popover" transition:fly={{ y: -6, duration: 180 }} onclick={(e) => e.stopPropagation()}>
            {#if !uiConfig?.auth_required || uiConfig?.is_admin}
              <button onclick={async () => { showHamburger = false; await api.refresh(); showToast('Library refresh started'); }}>
                <Icon name="refresh" size={15} />
                <span>Refresh Library</span>
              </button>
            {/if}
            <div class="popover-label">Theme</div>
            <div class="theme-row">
              {#each ['light', 'dark', 'system'] as t}
                <button class:active={theme === t} onclick={() => applyTheme(t as any)}>{t}</button>
              {/each}
            </div>
            {#if uiConfig?.is_authenticated}
              <hr />
              <div class="popover-label">
                Signed in as {uiConfig.username}{#if uiConfig.is_admin} (Admin){/if}
              </div>
              {#if uiConfig.is_admin && uiConfig.features.deduplication}
                <button onclick={() => { showHamburger = false; navigate({ kind: 'duplicates' }); }}>
                  <Icon name="copy" size={15} />
                  <span>Review Duplicates</span>
                </button>
              {/if}
              <button onclick={handleLogout}>
                <Icon name="logout" size={15} />
                <span>Sign Out</span>
              </button>
            {:else if uiConfig?.has_users}
              <hr />
              <div class="popover-label">Anonymous</div>
              <button onclick={() => { showHamburger = false; showLoginModal = true; }}>
                <Icon name="user" size={15} />
                <span>Sign In</span>
              </button>
            {/if}
          </div>
        {/if}
      </div>
    </div>
  </header>

  {#if statusBanner}
    <div class="status-banner" transition:fade={{ duration: 150 }}>{statusBanner}</div>
  {/if}

  <!-- Main Tabs + Global Controls -->
  {#if currentScreen.kind === 'main' && uiConfig}
    <nav class="tabs">
      {#each uiConfig.tabs as tab}
        <button class:active={activeTab === tab} onclick={() => selectTab(tab)}>
          {tab[0].toUpperCase() + tab.slice(1)}
        </button>
      {/each}
    </nav>

    <div class="action-bar">
      <div class="bulk-buttons">
        <button class="circle-btn primary" aria-label="Play" title="Play" onclick={() => bulkPlay(false)}>
          <Icon name="play" size={18} />
        </button>
        <button class="circle-btn" aria-label="Shuffle" title="Shuffle" onclick={() => bulkPlay(true)}>
          <Icon name="shuffle" size={17} />
        </button>
        {#if activeTab !== 'playlists'}
          <button class="action-pill" onclick={bulkAddQueue}>
            <Icon name="queue-add" size={16} />
            <span>Add to queue</span>
          </button>
        {/if}
        {#if uiConfig.features.playlists && (activeTab === 'tracks' || activeTab === 'files' || activeTab === 'favorites')}
          {@const playlistDisabled =
            (activeTab === 'tracks' && selectedFrom(tracks).length === 0) ||
            (activeTab === 'files' && filesSelectedCount() === 0 && (filesListing?.tracks.length ?? 0) === 0)}
          <button
            class="action-pill"
            disabled={playlistDisabled}
            title={playlistDisabled ? 'Select tracks or directories to add to a playlist' : 'Add to playlist'}
            onclick={bulkAddPlaylist}
          >
            <Icon name="playlist-add" size={16} />
            <span>Add to playlist</span>
          </button>
        {/if}
      </div>
    </div>
  {/if}
  </div>

  <!-- Main Content Area -->
  <main class="content">
    {#if searchResults}
      <section in:fade={{ duration: 180 }}>
        <h2>Search Results</h2>
        {#if !searchResults.artists.length && !searchResults.albums.length && !searchResults.playlists.length && !searchResults.tracks.length}
          <p class="detail-sub">No results found.</p>
        {/if}

        {#if searchResults.artists.length}
          <h3>Artists</h3>
          <div class="tile-grid">
            {#each searchResults.artists as ar (ar.id)}
              <ArtistTile
                artist={ar}
                showMenu={hasContextMenuItems('artist')}
                onOpenArtist={() => navigate({ kind: 'artist', id: ar.id })}
                onOpenMenu={(e) => openMenu(e, 'artist', ar)}
              />
            {/each}
          </div>
        {/if}

        {#if searchResults.albums.length}
          <h3>Albums</h3>
          <div class="tile-grid">
            {#each searchResults.albums as al (al.id)}
              <AlbumTile
                album={al}
                hideEmptySub={true}
                showMenu={hasContextMenuItems('album')}
                onOpenAlbum={() => navigate({ kind: 'album', id: al.id })}
                onOpenArtist={(id) => navigate({ kind: 'artist', id })}
                onOpenMenu={(e) => openMenu(e, 'album', al)}
              />
            {/each}
          </div>
        {/if}

        {#if uiConfig?.features.playlists && searchResults.playlists.length}
          <h3>Playlists</h3>
          <div class="tile-grid">
            {#each searchResults.playlists as pl (pl.id)}
              <PlaylistTile
                playlist={pl}
                showMenu={hasContextMenuItems('playlist')}
                onOpenPlaylist={() => navigate({ kind: 'playlist', id: pl.id })}
                onOpenMenu={(e) => openMenu(e, 'playlist', pl)}
              />
            {/each}
          </div>
        {/if}

        {#if searchResults.tracks.length}
          <div class="section-row">
            <h3>Tracks</h3>
            <label class="select-all-control">
              <span>{selectedFrom(searchResults.tracks).length ? `${selectedFrom(searchResults.tracks).length} selected` : 'Select all'}</span>
              <input
                type="checkbox"
                class="track-select-cb"
                checked={allTracksSelected(searchResults.tracks)}
                indeterminate={someTracksSelected(searchResults.tracks)}
                onchange={() => toggleSelectAll(searchResults!.tracks)}
              />
            </label>
          </div>
          {#each searchResults.tracks as tr, idx}
            <TrackRow
              track={tr}
              isPlayingTrack={currentTrack?.id === tr.id}
              {isPlaying}
              showArtists={true}
              subSuffix={`${tr.album_title}${tr.year ? ` | ${tr.year}` : ''}`}
              onOpenArtist={(id) => navigate({ kind: 'artist', id })}
              onOpenAlbum={(id) => navigate({ kind: 'album', id })}
              showFavorite={Boolean(uiConfig?.features.favorites)}
              showCheckbox={selectedTrackIds.size > 0}
              selected={selectedTrackIds.has(tr.id)}
              onPause={togglePlayPause}
              onPlay={() => startQueue(searchResults!.tracks, idx)}
              onToggleFavorite={() => toggleFavorite('track', tr.id, tr.is_favorite)}
              onToggleSelect={(e) => toggleTrackSelect(tr.id, searchResults!.tracks, e)}
              onOpenMenu={(e) => openMenu(e, 'track', tr)}
              onOpenDuplicates={uiConfig?.features.deduplication && uiConfig?.is_admin ? () => openTrackDuplicatesModal(tr) : null}
            />
          {/each}
        {/if}
      </section>

    {:else if currentScreen.kind === 'main'}
      <div in:fade={{ duration: 180 }}>
        {#if activeTab === 'albums'}
          {#if viewMode === 'tiles'}
            <div class="tile-grid">
              {#each albums as al (al.id)}
                <AlbumTile
                  album={al}
                  showMenu={hasContextMenuItems('album')}
                  onOpenAlbum={() => navigate({ kind: 'album', id: al.id })}
                  onOpenArtist={(id) => navigate({ kind: 'artist', id })}
                  onOpenMenu={(e) => openMenu(e, 'album', al)}
                />
              {/each}
            </div>
          {:else}
            {#each albums as al (al.id)}
              <AlbumRow
                album={al}
                showMenu={hasContextMenuItems('album')}
                onOpenAlbum={() => navigate({ kind: 'album', id: al.id })}
                onOpenArtist={(id) => navigate({ kind: 'artist', id })}
                onOpenMenu={(e) => openMenu(e, 'album', al)}
              />
            {/each}
          {/if}

        {:else if activeTab === 'artists'}
          {#if viewMode === 'tiles'}
            <div class="tile-grid">
              {#each artists as ar (ar.id)}
                <ArtistTile
                  artist={ar}
                  showMenu={hasContextMenuItems('artist')}
                  onOpenArtist={() => navigate({ kind: 'artist', id: ar.id })}
                  onOpenMenu={(e) => openMenu(e, 'artist', ar)}
                />
              {/each}
            </div>
          {:else}
            {#each artists as ar (ar.id)}
              <ArtistRow
                artist={ar}
                showMenu={hasContextMenuItems('artist')}
                onOpenArtist={() => navigate({ kind: 'artist', id: ar.id })}
                onOpenMenu={(e) => openMenu(e, 'artist', ar)}
              />
            {/each}
          {/if}

        {:else if activeTab === 'tracks'}
          {#if tracks.length}
            <div class="select-all-bar">
              <label class="select-all-control">
                <span>{selectedFrom(tracks).length ? `${selectedFrom(tracks).length} selected` : 'Select all'}</span>
                <input
                  type="checkbox"
                  class="track-select-cb"
                  checked={allTracksSelected(tracks)}
                  indeterminate={someTracksSelected(tracks)}
                  onchange={() => toggleSelectAll(tracks)}
                />
              </label>
            </div>
          {/if}
          {#each tracks as tr, idx}
            <TrackRow
              track={tr}
              isPlayingTrack={currentTrack?.id === tr.id}
              {isPlaying}
              showArtists={true}
              subSuffix={`${tr.album_title}${tr.year ? ` | ${tr.year}` : ''}`}
              onOpenArtist={(id) => {
                searchQuery = '';
                searchResults = null;
                navigate({ kind: 'artist', id });
              }}
              showFavorite={Boolean(uiConfig?.features.favorites)}
              showCheckbox={selectedTrackIds.size > 0}
              selected={selectedTrackIds.has(tr.id)}
              onPause={togglePlayPause}
              onPlay={() => startQueue(tracks, idx)}
              onToggleFavorite={() => toggleFavorite('track', tr.id, tr.is_favorite)}
              onToggleSelect={(e) => toggleTrackSelect(tr.id, tracks, e)}
              onOpenMenu={(e) => openMenu(e, 'track', tr)}
              onOpenDuplicates={uiConfig?.features.deduplication && uiConfig?.is_admin ? () => openTrackDuplicatesModal(tr) : null}
            />
          {/each}

        {:else if activeTab === 'files'}
          {#if filesListing && filesListing.breadcrumbs.length > 1}
            <nav class="breadcrumbs" aria-label="Directory path">
              {#each filesListing.breadcrumbs as crumb, i}
                {#if i > 0}
                  <span class="crumb-sep"><Icon name="chevron-right" size={14} /></span>
                {/if}
                {#if i === filesListing.breadcrumbs.length - 1}
                  <span class="crumb-current">{crumb.name}</span>
                {:else}
                  <button class="crumb-btn" onclick={() => navigateFiles(crumb.folder_id, crumb.path)}>
                    {crumb.name}
                  </button>
                {/if}
              {/each}
            </nav>
          {/if}
          {#if filesTotalSelectable() > 0}
            {@const filesTrackSel = filesListing ? selectedFrom(filesListing.tracks) : []}
            {@const filesTrackSelCount = filesTrackSel.length}
            <div class="select-all-bar">
              <label class="select-all-control">
                <span>{filesSelectedCount() ? `${filesSelectedCount()} selected` : 'Select all'}</span>
                <input
                  type="checkbox"
                  class="track-select-cb"
                  checked={allFilesSelected()}
                  indeterminate={someFilesSelected()}
                  onchange={toggleSelectAllFiles}
                />
              </label>
              <div class="bulk-menu-wrap">
                <button
                  type="button"
                  class="circle-btn sm"
                  aria-label="Selected track actions"
                  title={filesTrackSelCount ? 'Actions for selected tracks' : 'Select tracks for bulk actions'}
                  disabled={!filesTrackSelCount}
                  onclick={(e) => {
                    e.stopPropagation();
                    showBulkMenu = !showBulkMenu;
                  }}
                >
                  <Icon name="more" size={16} />
                </button>
                {#if showBulkMenu && filesTrackSelCount > 0}
                  <div class="popover bulk-popover" onclick={(e) => e.stopPropagation()}>
                    <button onclick={() => { insertPlayNext(filesTrackSel); showBulkMenu = false; }}>
                      <Icon name="queue-next" size={15} />
                      <span>Play next</span>
                    </button>
                    <button onclick={() => {
                      appendToQueue(filesTrackSel);
                      showBulkMenu = false;
                    }}>
                      <Icon name="queue-add" size={15} />
                      <span>Play last</span>
                    </button>
                    {#if uiConfig?.features.playlists}
                      <button onclick={async () => {
                        playlistModalTrackIds = filesTrackSel.map((t) => t.id);
                        playlists = await api.playlists();
                        showBulkMenu = false;
                        showPlaylistModal = true;
                      }}>
                        <Icon name="playlist-add" size={15} />
                        <span>Add to playlist</span>
                      </button>
                    {/if}
                    {#if uiConfig?.is_admin}
                      <hr />
                      <button onclick={() => openBulkEditModal()}>
                        <Icon name="edit" size={15} />
                        <span>Edit Metadata ({filesTrackSelCount})</span>
                      </button>
                      <button onclick={() => { bulkRenameTracks = filesTrackSel; showBulkMenu = false; }}>
                        <Icon name="edit" size={15} />
                        <span>Rename ({filesTrackSelCount})</span>
                      </button>
                      <button onclick={() => openPruneTwinsModal(filesTrackSel)}>
                        <Icon name="copy" size={15} />
                        <span>Prune Twins ({filesTrackSelCount})</span>
                      </button>
                      {#if recognizePlugins().length > 0}
                        <button onclick={() => { recognizeModalTracks = filesTrackSel; showBulkMenu = false; }}>
                          <Icon name="search" size={15} />
                          <span>Identify Tracks ({filesTrackSelCount})</span>
                        </button>
                      {/if}
                      {#each trackPluginActions() as pa (`${pa.plugin.name}:${pa.action.id}`)}
                        <button
                          title={`External plugin: ${pa.plugin.display_name || pa.plugin.name}`}
                          onclick={() => runBulkTrackPluginAction(pa.plugin, pa.action, filesTrackSel)}
                        >
                          <Icon name="external" size={15} />
                          <span>{pa.action.label}</span>
                        </button>
                      {/each}
                    {/if}
                  </div>
                {/if}
              </div>
            </div>
          {/if}
          {#if filesListing}
            {#each filesListing.directories as dir}
              <div class="row dir-row" onclick={() => navigateFiles(dir.folder_id, dir.path)}>
                <div class="dir-icon-wrap">
                  <Icon name="folder" size={22} />
                </div>
                <div class="row-meta">
                  <div class="row-title">{dir.name}</div>
                  <div class="row-sub tabular">{dir.track_count} track{dir.track_count === 1 ? '' : 's'}</div>
                </div>
                <input
                  type="checkbox"
                  class="track-select-cb"
                  aria-label={`Select directory ${dir.name}`}
                  checked={selectedDirKeys.has(dirKey(dir))}
                  onclick={(e) => e.stopPropagation()}
                  onchange={() => toggleDirSelect(dir)}
                />
                <span class="dir-chevron"><Icon name="chevron-right" size={16} /></span>
              </div>
            {/each}
            {#each filesListing.tracks as tr, idx}
              <TrackRow
                track={tr}
                isPlayingTrack={currentTrack?.id === tr.id}
                {isPlaying}
                showArtists={true}
              subSuffix={`${tr.album_title}${tr.year ? ` | ${tr.year}` : ''}`}
              onOpenArtist={(id) => {
                searchQuery = '';
                searchResults = null;
                navigate({ kind: 'artist', id });
              }}
              onOpenAlbum={(id) => {
                searchQuery = '';
                searchResults = null;
                navigate({ kind: 'album', id });
              }}
                showFavorite={Boolean(uiConfig?.features.favorites)}
                showCheckbox={selectedTrackIds.size > 0}
              selected={selectedTrackIds.has(tr.id)}
              onPause={togglePlayPause}
                onPlay={() => startQueue(filesListing!.tracks, idx)}
                onToggleFavorite={() => toggleFavorite('track', tr.id, tr.is_favorite)}
                onToggleSelect={(e) => toggleTrackSelect(tr.id, filesListing!.tracks, e)}
                onOpenMenu={(e) => openMenu(e, 'track', tr)}
                onOpenDuplicates={uiConfig?.features.deduplication && uiConfig?.is_admin ? () => openTrackDuplicatesModal(tr) : null}
              />
            {/each}
            {#if !filesListing.directories.length && !filesListing.tracks.length}
              <div class="empty-state">No directories or tracks in this location.</div>
            {/if}
          {/if}

        {:else if activeTab === 'playlists'}
          <div class="tile-grid">
            {#each playlists as pl (pl.id)}
              <PlaylistTile
                playlist={pl}
                showMenu={hasContextMenuItems('playlist')}
                onOpenPlaylist={() => navigate({ kind: 'playlist', id: pl.id })}
                onOpenMenu={(e) => openMenu(e, 'playlist', pl)}
              />
            {/each}
          </div>

        {:else if activeTab === 'favorites'}
          {#if favorites.tracks.length}
            <div class="section-row">
              <h3>Favorite Tracks</h3>
              <label class="select-all-control">
                <span>{selectedFrom(favorites.tracks).length ? `${selectedFrom(favorites.tracks).length} selected` : 'Select all'}</span>
                <input
                  type="checkbox"
                  class="track-select-cb"
                  checked={allTracksSelected(favorites.tracks)}
                  indeterminate={someTracksSelected(favorites.tracks)}
                  onchange={() => toggleSelectAll(favorites.tracks)}
                />
              </label>
            </div>
            {#each favorites.tracks as tr, idx}
              <TrackRow
                track={tr}
                isPlayingTrack={currentTrack?.id === tr.id}
                {isPlaying}
                showArtists={true}
              subSuffix={`${tr.album_title}${tr.year ? ` | ${tr.year}` : ''}`}
              onOpenArtist={(id) => {
                searchQuery = '';
                searchResults = null;
                navigate({ kind: 'artist', id });
              }}
                showFavorite={Boolean(uiConfig?.features.favorites)}
                showCheckbox={selectedTrackIds.size > 0}
              selected={selectedTrackIds.has(tr.id)}
              onPause={togglePlayPause}
                onPlay={() => startQueue(favorites.tracks, idx)}
                onToggleFavorite={() => toggleFavorite('track', tr.id, tr.is_favorite)}
                onToggleSelect={(e) => toggleTrackSelect(tr.id, favorites.tracks, e)}
                onOpenMenu={(e) => openMenu(e, 'track', tr)}
                onOpenDuplicates={uiConfig?.features.deduplication && uiConfig?.is_admin ? () => openTrackDuplicatesModal(tr) : null}
              />
            {/each}
          {/if}
          {#if favorites.albums.length}
            <h3>Favorite Albums</h3>
            <div class="tile-grid">
              {#each favorites.albums as al (al.id)}
                <AlbumTile
                  album={al}
                  hideEmptySub={true}
                  onOpenAlbum={() => navigate({ kind: 'album', id: al.id })}
                  onOpenArtist={(id) => navigate({ kind: 'artist', id })}
                />
              {/each}
            </div>
          {/if}
        {/if}
      </div>

    {:else if currentScreen.kind === 'album' && albumDetail && albumDetail.album.id === currentScreen.id}
      {#key albumDetail.album.id}
      {@const discs = groupByDisc(albumDetail.tracks)}
      <section in:fly={{ y: 12, duration: 220 }}>
        <div class="detail-header">
          <div class="art detail-art detail-art-lg">
            {#if albumDetail.album.art_id}<ProgressiveArt artId={albumDetail.album.art_id} alt={albumDetail.album.title} />{:else}<div class="art-ph"><Icon name="music" size={32} /></div>{/if}
          </div>
          <div class="detail-info">
            <h1>{albumDetail.album.title}</h1>
            <p class="detail-sub tabular">
              {#if albumDetail.album.artist_id != null}
                <a
                  class="artist-link"
                  href={`/artists/${albumDetail.album.artist_id}`}
                  onclick={(e) => {
                    e.preventDefault();
                    navigate({ kind: 'artist', id: albumDetail!.album.artist_id! });
                  }}
                >{albumDetail.album.artist_name}</a>
              {:else}
                {albumDetail.album.artist_name}
              {/if} · {albumDetail.album.track_count} tracks · {formatDuration(albumDetail.album.total_duration_ms)}
            </p>
            {#if formatAlbumReleaseLine(albumDetail.album)}
              <p class="detail-sub detail-release tabular">{formatAlbumReleaseLine(albumDetail.album)}</p>
            {/if}
            <div class="bulk-buttons">
              <button class="circle-btn primary" aria-label="Play album" title="Play" onclick={() => bulkPlay(false)}>
                <Icon name="play" size={18} />
              </button>
              <button class="circle-btn" aria-label="Shuffle album" title="Shuffle" onclick={() => bulkPlay(true)}>
                <Icon name="shuffle" size={17} />
              </button>
              {#if uiConfig?.features.favorites}
                <button class="circle-btn" class:active={albumDetail.album.is_favorite} aria-label="Toggle favorite" title={albumDetail.album.is_favorite ? 'Remove favorite' : 'Add to favorites'} onclick={() => toggleFavorite('album', albumDetail!.album.id, albumDetail!.album.is_favorite)}>
                  <Icon name="heart" size={17} filled={albumDetail.album.is_favorite} />
                </button>
              {/if}
              {#if hasContextMenuItems('album')}
                <button class="circle-btn" aria-label="Album options" title="More options" onclick={(e) => openMenu(e, 'album', albumDetail!.album)}>
                  <Icon name="more" size={17} />
                </button>
              {/if}
            </div>
          </div>
        </div>

        {#if albumDetail.label || albumDetail.release_date || albumDetail.genres.length || albumDetail.description || albumDetail.permalinks.length}
          <details class="enriched-meta">
            <summary class="enriched-summary">
              <span>About this album</span>
              <span class="enriched-chevron"><Icon name="chevron-right" size={15} /></span>
            </summary>
            <div class="enriched-body">
            {#if albumDetail.label || albumDetail.release_date}
              <div class="enriched-sub tabular">
                {[albumDetail.label, albumDetail.release_date].filter(Boolean).join(' · ')}
              </div>
            {/if}
            {#if albumDetail.genres.length}
              <div class="genre-chips">
                {#each albumDetail.genres as g}
                  <span class="genre-chip">{g}</span>
                {/each}
              </div>
            {/if}
            {#if albumDetail.description}
              <p class="enriched-text">{albumDetail.description}</p>
            {/if}
            {#if albumDetail.permalinks.length}
              <div class="permalink-row">
                {#each albumDetail.permalinks as link}
                  <a class="permalink-chip" href={link.permalink} target="_blank" rel="noopener noreferrer">
                    {link.plugin_name} ↗
                  </a>
                {/each}
              </div>
            {/if}
            </div>
          </details>
        {/if}

        {#if albumDetail.tracks.length}
          {@const albumSelCount = selectedFrom(albumDetail.tracks).length}
          <div class="select-all-bar">
            <label class="select-all-control">
              <span>{albumSelCount ? `${albumSelCount} selected` : 'Select all'}</span>
              <input
                type="checkbox"
                class="track-select-cb"
                checked={allTracksSelected(albumDetail.tracks)}
                indeterminate={someTracksSelected(albumDetail.tracks)}
                onchange={() => toggleSelectAll(albumDetail!.tracks)}
              />
            </label>
            <div class="bulk-menu-wrap">
              <button
                type="button"
                class="circle-btn sm"
                aria-label="Selected track actions"
                title={albumSelCount ? 'Actions for selected tracks' : 'Select tracks for bulk actions'}
                disabled={!albumSelCount}
                onclick={(e) => {
                  e.stopPropagation();
                  showBulkMenu = !showBulkMenu;
                }}
              >
                <Icon name="more" size={16} />
              </button>
              {#if showBulkMenu && albumSelCount > 0}
                {@const selTracks = selectedFrom(albumDetail.tracks)}
                <div class="popover bulk-popover" onclick={(e) => e.stopPropagation()}>
                  <button onclick={() => { insertPlayNext(selTracks); showBulkMenu = false; }}>
                    <Icon name="queue-next" size={15} />
                    <span>Play next</span>
                  </button>
                  <button onclick={() => {
                    appendToQueue(selTracks);
                    showBulkMenu = false;
                  }}>
                    <Icon name="queue-add" size={15} />
                    <span>Play last</span>
                  </button>
                  {#if uiConfig?.features.playlists}
                    <button onclick={async () => {
                      playlistModalTrackIds = selTracks.map((t) => t.id);
                      playlists = await api.playlists();
                      showBulkMenu = false;
                      showPlaylistModal = true;
                    }}>
                      <Icon name="playlist-add" size={15} />
                      <span>Add to playlist</span>
                    </button>
                  {/if}
                  {#if uiConfig?.is_admin}
                    <hr />
                    <button onclick={() => openBulkEditModal()}>
                      <Icon name="edit" size={15} />
                      <span>Edit Metadata ({albumSelCount})</span>
                    </button>
                    <button onclick={() => { bulkRenameTracks = selTracks; showBulkMenu = false; }}>
                      <Icon name="edit" size={15} />
                      <span>Rename ({albumSelCount})</span>
                    </button>
                    <button onclick={() => openPruneTwinsModal(selTracks)}>
                      <Icon name="copy" size={15} />
                      <span>Prune Twins ({albumSelCount})</span>
                    </button>
                    {#if recognizePlugins().length > 0}
                      <button onclick={() => { recognizeModalTracks = selTracks; showBulkMenu = false; }}>
                        <Icon name="search" size={15} />
                        <span>Identify Tracks ({albumSelCount})</span>
                      </button>
                    {/if}
                    {#each trackPluginActions() as pa (`${pa.plugin.name}:${pa.action.id}`)}
                      <button
                        title={`External plugin: ${pa.plugin.display_name || pa.plugin.name}`}
                        onclick={() => runBulkTrackPluginAction(pa.plugin, pa.action, selTracks)}
                      >
                        <Icon name="external" size={15} />
                        <span>{pa.action.label}</span>
                      </button>
                    {/each}
                  {/if}
                </div>
              {/if}
            </div>
          </div>
        {/if}

        {#each discs as d}
          <div class="disc-section" class:multi-disc={discs.length > 1}>
            {#if discs.length > 1 || d.subtitle}
              <h3 class="disc-header">
                <span>{d.subtitle || `Disc ${d.disc}`}</span>
                {#if uiConfig?.features.admin_ui && uiConfig.is_admin}
                  <button
                    type="button"
                    class="disc-edit-btn"
                    aria-label={`Edit Disc ${d.disc} name`}
                    title={`Edit Disc ${d.disc} name`}
                    onclick={() => {
                      const sub = d.subtitle ?? '';
                      discModal = {
                        albumId: albumDetail!.album.id,
                        disc: d.disc,
                        subtitle: sub,
                        initialSubtitle: sub,
                        saving: false,
                      };
                    }}
                  >
                    <Icon name="edit" size={13} />
                  </button>
                {/if}
              </h3>
            {/if}
            {#each d.tracks as tr, idx}
              {@const flatIdx = albumDetail.tracks.findIndex((x) => x.id === tr.id)}
              <TrackRow
                track={tr}
                compact={true}
                trackNumber={tr.track_number ?? idx + 1}
                isPlayingTrack={currentTrack?.id === tr.id}
                {isPlaying}
                showArtists={tr.artist_name !== albumDetail.album.artist_name || (tr.additional_artists?.length ?? 0) > 0}
                onOpenArtist={(id) => navigate({ kind: 'artist', id })}
                showFavorite={Boolean(uiConfig?.features.favorites)}
                showCheckbox={selectedTrackIds.size > 0}
              selected={selectedTrackIds.has(tr.id)}
              onPause={togglePlayPause}
                onPlay={() => startQueue(albumDetail!.tracks, flatIdx)}
                onToggleFavorite={() => toggleFavorite('track', tr.id, tr.is_favorite)}
                onToggleSelect={(e) => toggleTrackSelect(tr.id, albumDetail!.tracks, e)}
                onOpenMenu={(e) => openMenu(e, 'track', tr)}
                onOpenDuplicates={uiConfig?.features.deduplication && uiConfig?.is_admin ? () => openTrackDuplicatesModal(tr) : null}
              />
            {/each}
          </div>
        {/each}

        {#if albumDetail.other_albums.length}
          <h3 class="section-heading">More from {albumDetail.album.artist_name}</h3>
          <div class="tile-grid">
            {#each albumDetail.other_albums as al (al.id)}
              <AlbumTile
                album={al}
                showArtist={false}
                onOpenAlbum={() => navigate({ kind: 'album', id: al.id })}
              />
            {/each}
          </div>
        {/if}
      </section>
      {/key}

    {:else if currentScreen.kind === 'artist' && artistDetail && artistDetail.artist.id === currentScreen.id}
      {#key artistDetail.artist.id}
      <section in:fly={{ y: 12, duration: 220 }}>
        <div class="detail-header">
          <div class="art detail-art detail-art-lg circle">
            {#if artistDetail.artist.art_id}<ProgressiveArt artId={artistDetail.artist.art_id} alt={artistDetail.artist.name} />{:else}<div class="art-ph"><Icon name="artist" size={32} /></div>{/if}
          </div>
          <div class="detail-info">
            {#if artistDetail.artist.logo_art_id}
              <div class="artist-title-with-logo">
                <img
                  class="artist-logo"
                  src={artUrl(artistDetail.artist.logo_art_id, 'large')}
                  alt={artistDetail.artist.name}
                />
                {#if artistDetail.artist.show_name_with_logo !== false}
                  <h1>{artistDetail.artist.name}</h1>
                {/if}
              </div>
            {:else}
              <h1>{artistDetail.artist.name}</h1>
            {/if}
            <p class="detail-sub tabular">
              {artistDetail.artist.track_count} tracks · {formatDuration(artistDetail.artist.total_duration_ms)}
            </p>
            <div class="bulk-buttons">
              <button class="circle-btn primary" aria-label="Play artist" title="Play" onclick={() => bulkPlay(false)}>
                <Icon name="play" size={18} />
              </button>
              <button class="circle-btn" aria-label="Shuffle artist" title="Shuffle" onclick={() => bulkPlay(true)}>
                <Icon name="shuffle" size={17} />
              </button>
              <button class="action-pill" onclick={bulkAddQueue}>
                <Icon name="queue-add" size={16} />
                <span>Add to queue</span>
              </button>
              {#if uiConfig?.features.playlists}
                <button class="action-pill" onclick={bulkAddPlaylist}>
                  <Icon name="playlist-add" size={16} />
                  <span>Add to playlist</span>
                </button>
              {/if}
              {#if hasContextMenuItems('artist')}
                <button class="circle-btn" aria-label="Artist options" title="More options" onclick={(e) => openMenu(e, 'artist', artistDetail!.artist)}>
                  <Icon name="more" size={17} />
                </button>
              {/if}
            </div>
          </div>
        </div>

        {#if artistDetail.country || artistDetail.active_years || artistDetail.genres.length || artistDetail.bio || artistDetail.permalinks.length}
          <details class="enriched-meta">
            <summary class="enriched-summary">
              <span>About this artist</span>
              <span class="enriched-chevron"><Icon name="chevron-right" size={15} /></span>
            </summary>
            <div class="enriched-body">
            {#if artistDetail.country || artistDetail.active_years}
              <div class="enriched-sub tabular">
                {[artistDetail.country, artistDetail.active_years].filter(Boolean).join(' · ')}
              </div>
            {/if}
            {#if artistDetail.genres.length}
              <div class="genre-chips">
                {#each artistDetail.genres as g}
                  <span class="genre-chip">{g}</span>
                {/each}
              </div>
            {/if}
            {#if artistDetail.bio}
              <p class="enriched-text">{artistDetail.bio}</p>
            {/if}
            {#if artistDetail.permalinks.length}
              <div class="permalink-row">
                {#each artistDetail.permalinks as link}
                  <a class="permalink-chip" href={link.permalink} target="_blank" rel="noopener noreferrer">
                    {link.plugin_name} ↗
                  </a>
                {/each}
              </div>
            {/if}
            </div>
          </details>
        {/if}

        <div class="section-row">
          <h3>Top Tracks</h3>
          <div class="section-row-right">
            {#if artistDetail.top_tracks.length}
              {@const artistTopSelCount = selectedFrom(artistDetail.top_tracks).length}
              <label class="select-all-control">
                <span>{artistTopSelCount ? `${artistTopSelCount} selected` : 'Select all'}</span>
                <input
                  type="checkbox"
                  class="track-select-cb"
                  checked={allTracksSelected(artistDetail.top_tracks)}
                  indeterminate={someTracksSelected(artistDetail.top_tracks)}
                  onchange={() => toggleSelectAll(artistDetail!.top_tracks)}
                />
              </label>
              <div class="bulk-menu-wrap">
                <button
                  type="button"
                  class="circle-btn sm"
                  aria-label="Selected track actions"
                  title={artistTopSelCount ? 'Actions for selected tracks' : 'Select tracks for bulk actions'}
                  disabled={!artistTopSelCount}
                  onclick={(e) => {
                    e.stopPropagation();
                    showBulkMenu = !showBulkMenu;
                  }}
                >
                  <Icon name="more" size={16} />
                </button>
                {#if showBulkMenu && artistTopSelCount > 0}
                  {@const selTracks = selectedFrom(artistDetail.top_tracks)}
                  <div class="popover bulk-popover" onclick={(e) => e.stopPropagation()}>
                    <button onclick={() => { insertPlayNext(selTracks); showBulkMenu = false; }}>
                      <Icon name="queue-next" size={15} />
                      <span>Play next</span>
                    </button>
                    <button onclick={() => {
                      appendToQueue(selTracks);
                      showBulkMenu = false;
                    }}>
                      <Icon name="queue-add" size={15} />
                      <span>Play last</span>
                    </button>
                    {#if uiConfig?.features.playlists}
                      <button onclick={async () => {
                        playlistModalTrackIds = selTracks.map((t) => t.id);
                        playlists = await api.playlists();
                        showBulkMenu = false;
                        showPlaylistModal = true;
                      }}>
                        <Icon name="playlist-add" size={15} />
                        <span>Add to playlist</span>
                      </button>
                    {/if}
                    {#if uiConfig?.is_admin}
                      <hr />
                      <button onclick={() => openBulkEditModal()}>
                        <Icon name="edit" size={15} />
                        <span>Edit Metadata ({artistTopSelCount})</span>
                      </button>
                      <button onclick={() => { bulkRenameTracks = selTracks; showBulkMenu = false; }}>
                        <Icon name="edit" size={15} />
                        <span>Rename ({artistTopSelCount})</span>
                      </button>
                      <button onclick={() => openPruneTwinsModal(selTracks)}>
                        <Icon name="copy" size={15} />
                        <span>Prune Twins ({artistTopSelCount})</span>
                      </button>
                      {#if recognizePlugins().length > 0}
                        <button onclick={() => { recognizeModalTracks = selTracks; showBulkMenu = false; }}>
                          <Icon name="search" size={15} />
                          <span>Identify Tracks ({artistTopSelCount})</span>
                        </button>
                      {/if}
                      {#each trackPluginActions() as pa (`${pa.plugin.name}:${pa.action.id}`)}
                        <button
                          title={`External plugin: ${pa.plugin.display_name || pa.plugin.name}`}
                          onclick={() => runBulkTrackPluginAction(pa.plugin, pa.action, selTracks)}
                        >
                          <Icon name="external" size={15} />
                          <span>{pa.action.label}</span>
                        </button>
                      {/each}
                    {/if}
                  </div>
                {/if}
              </div>
            {/if}
            <button class="pill-btn" onclick={() => navigate({ kind: 'artist_tracks', id: artistDetail!.artist.id, name: artistDetail!.artist.name })}>
              See All
            </button>
          </div>
        </div>
        {#each artistDetail.top_tracks as tr, idx}
          <TrackRow
            track={tr}
            isPlayingTrack={currentTrack?.id === tr.id}
            {isPlaying}
            showArtists={tr.artist_id !== artistDetail.artist.id || (tr.additional_artists?.length ?? 0) > 0}
            subSuffix={tr.album_title}
            subLine={tr.album_title}
            onOpenArtist={(id) => navigate({ kind: 'artist', id })}
            onOpenAlbum={(id) => navigate({ kind: 'album', id })}
            showFavorite={Boolean(uiConfig?.features.favorites)}
            showCheckbox={selectedTrackIds.size > 0}
              selected={selectedTrackIds.has(tr.id)}
              onPause={togglePlayPause}
            onPlay={() => startQueue(artistDetail!.top_tracks, idx)}
            onToggleFavorite={() => toggleFavorite('track', tr.id, tr.is_favorite)}
            onToggleSelect={(e) => toggleTrackSelect(tr.id, artistDetail!.top_tracks, e)}
            onOpenMenu={(e) => openMenu(e, 'track', tr)}
            onOpenDuplicates={uiConfig?.features.deduplication && uiConfig?.is_admin ? () => openTrackDuplicatesModal(tr) : null}
          />
        {/each}

        {#if artistDetail.albums.length}
          <h3 class="section-heading">Albums</h3>
          <div class="tile-grid">
            {#each artistDetail.albums as al (al.id)}
              <AlbumTile
                album={al}
                showArtist={false}
                onOpenAlbum={() => navigate({ kind: 'album', id: al.id })}
              />
            {/each}
          </div>
        {/if}
      </section>
      {/key}

    {:else if currentScreen.kind === 'artist_tracks'}
      <section in:fly={{ y: 12, duration: 220 }}>
        <h2>{currentScreen.name || artistDetail?.artist.name || artistAllTracks[0]?.artist_name || 'Artist'} — All Tracks</h2>
        <div class="action-bar compact-bar">
          <div class="bulk-buttons">
            <button class="circle-btn primary" aria-label="Play" title="Play" onclick={() => bulkPlay(false)}>
              <Icon name="play" size={18} />
            </button>
            <button class="circle-btn" aria-label="Shuffle" title="Shuffle" onclick={() => bulkPlay(true)}>
              <Icon name="shuffle" size={17} />
            </button>
            <button class="action-pill" onclick={bulkAddQueue}>
              <Icon name="queue-add" size={16} />
              <span>Add to queue</span>
            </button>
            {#if uiConfig?.features.playlists}
              <button class="action-pill" onclick={bulkAddPlaylist}>
                <Icon name="playlist-add" size={16} />
                <span>Add to playlist</span>
              </button>
            {/if}
          </div>
          {#if artistAllTracks.length}
            {@const artistAllSelCount = selectedFrom(artistAllTracks).length}
            <div class="section-row-right">
              <label class="select-all-control">
                <span>{artistAllSelCount ? `${artistAllSelCount} selected` : 'Select all'}</span>
                <input
                  type="checkbox"
                  class="track-select-cb"
                  checked={allTracksSelected(artistAllTracks)}
                  indeterminate={someTracksSelected(artistAllTracks)}
                  onchange={() => toggleSelectAll(artistAllTracks)}
                />
              </label>
              <div class="bulk-menu-wrap">
                <button
                  type="button"
                  class="circle-btn sm"
                  aria-label="Selected track actions"
                  title={artistAllSelCount ? 'Actions for selected tracks' : 'Select tracks for bulk actions'}
                  disabled={!artistAllSelCount}
                  onclick={(e) => {
                    e.stopPropagation();
                    showBulkMenu = !showBulkMenu;
                  }}
                >
                  <Icon name="more" size={16} />
                </button>
                {#if showBulkMenu && artistAllSelCount > 0}
                  {@const selTracks = selectedFrom(artistAllTracks)}
                  <div class="popover bulk-popover" onclick={(e) => e.stopPropagation()}>
                    <button onclick={() => { insertPlayNext(selTracks); showBulkMenu = false; }}>
                      <Icon name="queue-next" size={15} />
                      <span>Play next</span>
                    </button>
                    <button onclick={() => {
                      appendToQueue(selTracks);
                      showBulkMenu = false;
                    }}>
                      <Icon name="queue-add" size={15} />
                      <span>Play last</span>
                    </button>
                    {#if uiConfig?.features.playlists}
                      <button onclick={async () => {
                        playlistModalTrackIds = selTracks.map((t) => t.id);
                        playlists = await api.playlists();
                        showBulkMenu = false;
                        showPlaylistModal = true;
                      }}>
                        <Icon name="playlist-add" size={15} />
                        <span>Add to playlist</span>
                      </button>
                    {/if}
                    {#if uiConfig?.is_admin}
                      <hr />
                      <button onclick={() => openBulkEditModal()}>
                        <Icon name="edit" size={15} />
                        <span>Edit Metadata ({artistAllSelCount})</span>
                      </button>
                      <button onclick={() => { bulkRenameTracks = selTracks; showBulkMenu = false; }}>
                        <Icon name="edit" size={15} />
                        <span>Rename ({artistAllSelCount})</span>
                      </button>
                      <button onclick={() => openPruneTwinsModal(selTracks)}>
                        <Icon name="copy" size={15} />
                        <span>Prune Twins ({artistAllSelCount})</span>
                      </button>
                      {#if recognizePlugins().length > 0}
                        <button onclick={() => { recognizeModalTracks = selTracks; showBulkMenu = false; }}>
                          <Icon name="search" size={15} />
                          <span>Identify Tracks ({artistAllSelCount})</span>
                        </button>
                      {/if}
                      {#each trackPluginActions() as pa (`${pa.plugin.name}:${pa.action.id}`)}
                        <button
                          title={`External plugin: ${pa.plugin.display_name || pa.plugin.name}`}
                          onclick={() => runBulkTrackPluginAction(pa.plugin, pa.action, selTracks)}
                        >
                          <Icon name="external" size={15} />
                          <span>{pa.action.label}</span>
                        </button>
                      {/each}
                    {/if}
                  </div>
                {/if}
              </div>
            </div>
          {/if}
        </div>
        {#each artistAllTracks as tr, idx}
          <TrackRow
            track={tr}
            isPlayingTrack={currentTrack?.id === tr.id}
            {isPlaying}
            showArtists={tr.artist_id !== currentScreen.id || (tr.additional_artists?.length ?? 0) > 0}
            subSuffix={tr.album_title}
            subLine={tr.album_title}
            onOpenArtist={(id) => navigate({ kind: 'artist', id })}
            onOpenAlbum={(id) => navigate({ kind: 'album', id })}
            showFavorite={Boolean(uiConfig?.features.favorites)}
            showCheckbox={selectedTrackIds.size > 0}
              selected={selectedTrackIds.has(tr.id)}
              onPause={togglePlayPause}
            onPlay={() => startQueue(artistAllTracks, idx)}
            onToggleFavorite={() => toggleFavorite('track', tr.id, tr.is_favorite)}
            onToggleSelect={(e) => toggleTrackSelect(tr.id, artistAllTracks, e)}
            onOpenMenu={(e) => openMenu(e, 'track', tr)}
            onOpenDuplicates={uiConfig?.features.deduplication && uiConfig?.is_admin ? () => openTrackDuplicatesModal(tr) : null}
          />
        {/each}
      </section>

    {:else if ((currentScreen.kind === 'playlist' && playlistDetail?.playlist.id === currentScreen.id) || (currentScreen.kind === 'shared_playlist' && playlistDetail?.playlist.share_token === currentScreen.token)) && playlistDetail}
      {#key playlistDetail.playlist.id}
      <section in:fly={{ y: 12, duration: 220 }}>
        <div class="detail-header">
          <div class="art detail-art">
            {#if playlistDetail.playlist.art_id}<ProgressiveArt artId={playlistDetail.playlist.art_id} alt={playlistDetail.playlist.title} />{:else}<div class="art-ph"><Icon name="playlist" size={24} /></div>{/if}
          </div>
          <div class="detail-info">
            <h1>{playlistDetail.playlist.title}</h1>
            <p class="detail-sub tabular">
              {#if !playlistDetail.playlist.is_owner}
                Shared by {playlistDetail.playlist.owner_username} ·
              {/if}
              {playlistDetail.playlist.track_count} tracks · {formatDuration(playlistDetail.playlist.total_duration_ms)}
            </p>
            <div class="bulk-buttons">
              <button class="circle-btn primary" aria-label="Play playlist" title="Play" onclick={() => bulkPlay(false)}>
                <Icon name="play" size={18} />
              </button>
              <button class="circle-btn" aria-label="Shuffle playlist" title="Shuffle" onclick={() => bulkPlay(true)}>
                <Icon name="shuffle" size={17} />
              </button>
              <button class="action-pill" onclick={bulkAddQueue}>
                <Icon name="queue-add" size={16} />
                <span>Add to queue</span>
              </button>
              {#if uiConfig?.features.playlists}
                <button class="action-pill" onclick={bulkAddPlaylist}>
                  <Icon name="playlist-add" size={16} />
                  <span>Add to playlist</span>
                </button>
              {/if}
              {#if playlistDetail.playlist.is_owner}
                <button
                  class="action-pill"
                  onclick={() => openShareModal(playlistDetail!.playlist)}
                >
                  <Icon name="share" size={15} />
                  <span>Share</span>
                </button>
                <button
                  class="action-pill"
                  onclick={() => openArtModal('playlist', playlistDetail!.playlist.id, playlistDetail!.playlist.art_id)}
                >
                  <Icon name="image" size={15} />
                  <span>Modify Art</span>
                </button>
                <button class="action-pill danger" onclick={async () => {
                  if (!confirm('Delete this playlist?')) return;
                  await api.deletePlaylist(playlistDetail!.playlist.id);
                  goBack();
                  await loadTabData();
                }}>
                  <Icon name="trash" size={15} />
                  <span>Delete</span>
                </button>
              {/if}
            </div>
          </div>
        </div>
        {#if playlistDetail.tracks.length}
          <div class="select-all-bar">
            <label class="select-all-control">
              <span>{selectedFrom(playlistDetail.tracks).length ? `${selectedFrom(playlistDetail.tracks).length} selected` : 'Select all'}</span>
              <input
                type="checkbox"
                class="track-select-cb"
                checked={allTracksSelected(playlistDetail.tracks)}
                indeterminate={someTracksSelected(playlistDetail.tracks)}
                onchange={() => toggleSelectAll(playlistDetail!.tracks)}
              />
            </label>
          </div>
        {/if}
        {#each playlistDetail.tracks as tr, idx}
          <TrackRow
            track={tr}
            isPlayingTrack={currentTrack?.id === tr.id}
            {isPlaying}
            showArtists={true}
            subSuffix={tr.album_title}
            onOpenArtist={(id) => navigate({ kind: 'artist', id })}
            showTech={false}
            showFavorite={Boolean(uiConfig?.features.favorites)}
            showCheckbox={selectedTrackIds.size > 0}
              selected={selectedTrackIds.has(tr.id)}
              onPause={togglePlayPause}
            onPlay={() => startQueue(playlistDetail!.tracks, idx)}
            onToggleFavorite={() => toggleFavorite('track', tr.id, tr.is_favorite)}
            onToggleSelect={(e) => toggleTrackSelect(tr.id, playlistDetail!.tracks, e)}
            onOpenMenu={(e) => openMenu(e, 'track', tr)}
            onOpenDuplicates={uiConfig?.features.deduplication && uiConfig?.is_admin ? () => openTrackDuplicatesModal(tr) : null}
            onRemove={playlistDetail.playlist.is_owner ? async () => {
              await api.removePlaylistTrack(playlistDetail!.playlist.id, tr.entry_id);
              playlistDetail = await api.playlist(playlistDetail!.playlist.id);
            } : undefined}
          />
        {/each}
      </section>
      {/key}

    {:else if currentScreen.kind === 'duplicates'}
      <section in:fly={{ y: 12, duration: 220 }}>
        <div class="section-row">
          <h2>Duplicate Groups</h2>
          <button
            class="pill-btn"
            onclick={async () => {
              await api.rescanDuplicates();
              showToast('Duplicate re-scan started (ignored pairs are preserved)');
            }}
          >
            <Icon name="refresh" size={15} />
            <span>Re-scan Duplicates</span>
          </button>
        </div>
        <div class="dup-legend">
          <p class="dup-legend-intro">
            Select the copy you want to keep in each group.
          </p>
          <ul class="dup-legend-list">
            <li><strong>Tier</strong> — Audio quality rank (lower is better; configured order, typically 0 = CD lossless, 1 = hi-res lossless, 2 = uncompressed, 3 = lossy).</li>
            <li><strong>Meta</strong> — Tag completeness score (higher is better, 0–9 points for title, artist, album, album artist, year, track #, disc #, disc name, and embedded art).</li>
            <li><strong>Dismiss</strong> — Keep all copies and hide this group from review.</li>
            <li><strong>Keep selected</strong> — Keep the selected copy and move the unselected copies to Trash.</li>
          </ul>
        </div>
        {#if !duplicates.length}
          <p class="detail-sub">No active duplicate groups detected.</p>
        {/if}
        {#each duplicates as grp (grp.id)}
          {@const groupIds = grp.members.map((x) => x.track_id)}
          {@const excludedIds = excludedDupMembers[grp.id] ?? []}
          {@const visibleMembers = grp.members.filter((x) => !excludedIds.includes(x.track_id))}
          {@const excludedMembers = grp.members.filter((x) => excludedIds.includes(x.track_id))}
          {@const effectiveWinnerId =
            grp.winner_track_id != null && !excludedIds.includes(grp.winner_track_id)
              ? grp.winner_track_id
              : (visibleMembers[0]?.track_id ?? null)}
          <div class="dup-card">
            <div class="dup-head">
              <strong>Group #{grp.id} ({grp.status}) — {(grp.similarity_score * 100).toFixed(0)}% title match</strong>
              <div class="bulk-buttons">
                <button class="pill-btn" onclick={async () => {
                  await api.dismissDuplicate(grp.id);
                  duplicates = await api.duplicates();
                }}>Dismiss</button>
                <button
                  class="pill-btn primary"
                  disabled={effectiveWinnerId == null || visibleMembers.length < 2}
                  onclick={async () => {
                    await api.pruneDuplicate(grp.id, effectiveWinnerId ?? undefined, excludedIds);
                    const nextEx = { ...excludedDupMembers };
                    delete nextEx[grp.id];
                    excludedDupMembers = nextEx;
                    duplicates = await api.duplicates();
                    showToast('Unselected duplicates moved to Trash');
                  }}
                >Keep selected</button>
              </div>
            </div>
            {#each visibleMembers as m (m.track_id)}
              {@const isKept = effectiveWinnerId === m.track_id}
              {@const isThisPlaying = currentTrack?.id === m.track_id && isPlaying}
              {@const qualityDetail = m.bitrate_kbps
                ? `${m.bitrate_kbps} kbps`
                : m.sample_rate && m.bit_depth
                  ? `${(m.sample_rate / 1000).toFixed(1)}kHz/${m.bit_depth}b`
                  : '—'}
              <label class="dup-member" class:selected={isKept}>
                <input type="radio" name={`winner-${grp.id}`} checked={isKept} onchange={() => (grp.winner_track_id = m.track_id)} />
                <button
                  type="button"
                  class="circle-btn sm dup-play-btn"
                  class:active={isThisPlaying}
                  aria-label={isThisPlaying ? `Pause ${m.title}` : `Preview ${m.title}`}
                  title={isThisPlaying ? 'Pause preview' : 'Play preview (matches current position)'}
                  onclick={(e) => {
                    e.preventDefault();
                    e.stopPropagation();
                    togglePreviewDuplicate(m, groupIds);
                  }}
                >
                  <Icon name={isThisPlaying ? 'pause' : 'play'} size={14} />
                </button>
                <div class="dup-member-info">
                  <div class="dup-member-title"><strong>{m.title}</strong> — {m.album}</div>
                  <div class="row-sub dup-member-path">{m.media_folder_id}/{m.relative_path}</div>
                </div>
                <div class="dup-tech tabular">
                  <span class="dup-col-codec">{m.codec.toUpperCase()}</span>
                  <span class="dup-col-rate">{qualityDetail}</span>
                  <span class="dup-col-len">{formatDuration(m.duration_ms)}</span>
                  <span class="dup-col-tier">Tier {m.quality_tier}</span>
                  <span class="dup-col-meta">Meta {m.metadata_score}</span>
                </div>
                {#if effectiveWinnerId != null}
                  <span class="dup-status-badge" class:keep={isKept} class:trash={!isKept}>
                    {isKept ? 'Keep' : 'Trash'}
                  </span>
                {/if}
                {#if visibleMembers.length > 1}
                  <button
                    type="button"
                    class="pill-btn sm"
                    title="Temporarily exclude this track from the current prune (not saved)"
                    onclick={(e) => {
                      e.preventDefault();
                      e.stopPropagation();
                      const nextIds = [...excludedIds, m.track_id];
                      excludedDupMembers = { ...excludedDupMembers, [grp.id]: nextIds };
                      if (grp.winner_track_id === m.track_id) {
                        const fallback = grp.members.find((x) => !nextIds.includes(x.track_id));
                        grp.winner_track_id = fallback?.track_id ?? null;
                      }
                    }}
                  >Exclude</button>
                {/if}
              </label>
            {/each}
            {#if excludedMembers.length > 0}
              <div class="dup-excluded-bar">
                <span class="dup-excluded-label">Excluded for now:</span>
                {#each excludedMembers as em (em.track_id)}
                  <button
                    type="button"
                    class="dup-excluded-chip"
                    title="Click to include back in this duplicate group"
                    onclick={() => {
                      excludedDupMembers = {
                        ...excludedDupMembers,
                        [grp.id]: excludedIds.filter((id) => id !== em.track_id),
                      };
                    }}
                  >
                    <span>{em.title} ({em.album})</span>
                    <span class="dup-excluded-undo">↩</span>
                  </button>
                {/each}
              </div>
            {/if}
          </div>
        {/each}
      </section>
    {/if}
  </main>

  <!-- Persistent Mini-Player Bar (always visible so Cast & Queue are accessible even when idle) -->
  <MiniPlayer
    track={currentTrack}
    {isPlaying}
    displayedTime={currentTime}
    {effectiveDuration}
    {volume}
    upnpEnabled={Boolean(uiConfig?.features.upnp_control_point)}
    {renderers}
    {activeRendererId}
    {showCastPicker}
    {showQueueDrawer}
    onTogglePlayPause={togglePlayPause}
    onPrev={() => stepTrack(-1)}
    onNext={() => stepTrack(1)}
    onSeek={commitSeek}
    onVolume={onVolume}
    onOpenAlbum={(albumId) => {
      dupModal = null;
      navigate({ kind: 'album', id: albumId });
    }}
    onOpenArtist={(artistId) => {
      dupModal = null;
      navigate({ kind: 'artist', id: artistId });
    }}
    onToggleCastPicker={async () => {
      const opening = !showCastPicker;
      showCastPicker = opening;
      if (opening) {
        renderers = await api.renderers();
        window.setTimeout(async () => {
          if (!showCastPicker) return;
          try {
            renderers = await api.renderers();
          } catch {
            // ignore
          }
        }, 1200);
      }
    }}
    onSelectRenderer={async (r) => {
      const prevRenderer = activeRendererId;
      const wasPlaying = isPlaying;
      const resumePos =
        !prevRenderer && audioEl && Number.isFinite(audioEl.currentTime)
          ? audioEl.currentTime
          : currentTime;
      persistActiveRenderer(r ? r.id : null);
      showCastPicker = false;
      if (r) {
        audioEl?.pause();
        showToast(`Casting to ${r.friendly_name}`);
        if (currentTrack && queue.length > 0) {
          castSawPlaying = false;
          castTrackStartedAt = Date.now();
          try {
            await api.castPlayQueue(
              r.id,
              queue.map((t) => t.id),
              queueIndex,
            );
            if (resumePos > 1) {
              api.castSeek(r.id, Math.floor(resumePos * 1000)).catch(() => {});
              currentTime = resumePos;
            } else {
              currentTime = 0;
            }
            if (!wasPlaying) {
              api.castAction(r.id, 'pause').catch(() => {});
              isPlaying = false;
            } else {
              isPlaying = true;
            }
            updateMediaSession(currentTrack);
          } catch {
            showToast(`Failed to cast to ${r.friendly_name}`);
          }
        } else {
          // Nothing playing locally — sync active queue & playback state from the renderer
          await syncFromRendererSession(r.id);
        }
      } else if (prevRenderer) {
        api.castAction(prevRenderer, 'pause').catch(() => {});
        isPlaying = false;
        syncMediaSessionState();
      }
    }}
    onToggleQueueDrawer={() => (showQueueDrawer = !showQueueDrawer)}
  />

  <!-- Queue Drawer -->
  {#if showQueueDrawer}
    <QueueDrawer
      {queue}
      {queueIndex}
      {volume}
      onPlayIndex={(i) => startQueue(queue, i)}
      onVolume={onVolume}
      onClose={() => (showQueueDrawer = false)}
    />
  {/if}

  <!-- Context Menu -->
  {#if contextMenu}
    {@const cm = contextMenu}
    <ContextMenu
      x={cm.x}
      y={cm.y}
      kind={cm.kind}
      item={cm.item}
      {uiConfig}
      albumPluginActions={pluginActionsFor('album')}
      bulkPluginActions={cm.kind === 'bulk' ? trackPluginActions() : []}
      onClose={() => (contextMenu = null)}
      onBulkPlayNext={cm.kind === 'bulk' ? () => insertPlayNext(cm.item) : null}
      onBulkPlayLast={cm.kind === 'bulk' ? () => appendToQueue(cm.item as TrackDto[]) : null}
      onBulkAddToPlaylist={cm.kind === 'bulk' ? async () => {
        const sel = cm.item as TrackDto[];
        playlistModalTrackIds = sel.map((t) => t.id);
        playlists = await api.playlists();
        showPlaylistModal = true;
      } : null}
      onBulkEdit={cm.kind === 'bulk' ? () => openBulkEditModal() : null}
      onBulkRename={cm.kind === 'bulk' ? () => { bulkRenameTracks = cm.item as TrackDto[]; } : null}
      onBulkPruneTwins={cm.kind === 'bulk' ? () => openPruneTwinsModal(cm.item as TrackDto[]) : null}
      onRecognizeTracks={recognizePlugins().length > 0
        ? cm.kind === 'bulk'
          ? () => { recognizeModalTracks = cm.item as TrackDto[]; }
          : cm.kind === 'track'
            ? () => { recognizeModalTracks = [cm.item as TrackDto]; }
            : null
        : null}
      onRunTrackPluginAction={cm.kind === 'bulk' ? (plugin, action) => runBulkTrackPluginAction(plugin, action, cm.item as TrackDto[]) : null}
      onTrackPlayNext={() => insertPlayNext([cm.item])}
      onTrackPlayLast={() => appendToQueue([cm.item], 'Added to end of queue')}
      onToggleFavorite={() => toggleFavorite('track', cm.item.id, cm.item.is_favorite)}
      onTrackAddToPlaylist={async () => {
        playlistModalTrackIds = [cm.item.id];
        playlists = await api.playlists();
        showPlaylistModal = true;
      }}
      onOpenArtist={(id) => navigate({ kind: 'artist', id })}
      onOpenAlbum={(id) => navigate({ kind: 'album', id })}
      onPlaylistShare={() => openShareModal(cm.item)}
      onOpenArt={() => openArtModal(cm.kind as any, cm.item.id, cm.item.art_id ?? null)}
      onOpenLogo={cm.kind === 'artist' ? () => openLogoModal(cm.item) : null}
      onTrackInfo={cm.kind === 'track' ? async () => {
        trackInfoModal = { info: null, loading: true, error: null };
        try {
          const info = await api.trackInfo(cm.item.id);
          trackInfoModal = { info, loading: false, error: null };
        } catch {
          trackInfoModal = { info: null, loading: false, error: 'Failed to load track info.' };
        }
      } : null}
      onAlbumPlayNext={async () => {
        const tracksToAdd = await resolveAlbumTracks(cm.item.id);
        insertPlayNext(tracksToAdd);
      }}
      onAlbumPlayLast={async () => {
        const tracksToAdd = await resolveAlbumTracks(cm.item.id);
        if (tracksToAdd.length) {
          appendToQueue(tracksToAdd);
        }
      }}
      onAlbumAddToPlaylist={async () => {
        const tracksToAdd = await resolveAlbumTracks(cm.item.id);
        if (!tracksToAdd.length) return;
        playlistModalTrackIds = tracksToAdd.map((t) => t.id);
        playlists = await api.playlists();
        showPlaylistModal = true;
      }}
      onMergeAlbums={cm.kind === 'album' ? () => openMergeAlbumsModal(cm.item) : null}
      onEdit={() => openEditModal(cm.kind as any, cm.item)}
      onRescan={() => triggerEntityRescan(cm.kind as 'album' | 'artist', cm.item.id)}
      onRescanEncoding={() => {
        encodingModal = { kind: cm.kind as any, id: cm.item.id, encoding: 'koi8-r' };
      }}
      onWriteTags={() => triggerWriteTags(cm.kind as any, cm.item.id)}
      onRunAlbumPluginAction={(plugin, action) =>
        triggerAlbumPluginAction(cm.item.id, plugin, action)}
      onDelete={() => openDeleteModal(cm.kind as 'track' | 'album', cm.item)}
    />
  {/if}

  <!-- Sign In Modal -->
  {#if showLoginModal}
    <LoginModal
      bind:username={loginUser}
      bind:password={loginPass}
      onSubmit={handleLogin}
      onClose={() => (showLoginModal = false)}
    />
  {/if}

  <!-- Share Playlist Modal -->
  {#if shareModal}
    <SharePlaylistModal
      title={shareModal.title}
      token={shareModal.token}
      loading={shareModal.loading}
      onCopy={copyShareLink}
      onRegenerate={regenerateShareLink}
      onRevoke={revokeShareLink}
      onClose={() => (shareModal = null)}
    />
  {/if}

  <!-- Add to Playlist Modal -->
  {#if showPlaylistModal}
    <PlaylistPickerModal
      {playlists}
      bind:newPlaylistTitle={newPlaylistTitle}
      onSelectPlaylist={async (pl) => {
        await api.addPlaylistTracks(pl.id, playlistModalTrackIds);
        showPlaylistModal = false;
        showToast(`Added to ${pl.title}`);
      }}
      onCreatePlaylist={async (e) => {
        e.preventDefault();
        if (!newPlaylistTitle.trim()) return;
        const { id } = await api.createPlaylist(newPlaylistTitle);
        await api.addPlaylistTracks(id, playlistModalTrackIds);
        newPlaylistTitle = '';
        showPlaylistModal = false;
        showToast('Created playlist');
        await loadTabData();
      }}
      onClose={() => (showPlaylistModal = false)}
    />
  {/if}

  <!-- Edit Metadata Modal -->
  {#if editModal}
    <EditMetadataModal
      bind:modal={editModal}
      {artists}
      {adminPlugins}
      isDirty={isEditModalDirty()}
      onAddAdditionalArtist={addEditAdditionalArtist}
      onRemoveAdditionalArtist={removeEditAdditionalArtist}
      onSubmit={submitEdit}
      onClose={() => (editModal = null)}
    />
  {/if}

  <!-- Plugin Album Sync Preview Modal -->
  {#if pluginTrackSyncModal}
    <PluginTrackSyncModal
      actionLabel={pluginTrackSyncModal.actionLabel}
      pluginDisplayName={pluginTrackSyncModal.pluginDisplayName}
      loading={pluginTrackSyncModal.loading}
      applying={pluginTrackSyncModal.applying}
      error={pluginTrackSyncModal.error}
      preview={pluginTrackSyncModal.preview}
      applyAlbumMetadata={pluginTrackSyncModal.applyAlbumMetadata}
      selectedTrackIds={pluginTrackSyncModal.selectedTrackIds}
      onToggleAlbumMetadata={togglePluginSyncAlbumMetadata}
      onToggleTrack={togglePluginSyncTrack}
      onApply={applyPluginTrackSync}
      onClose={() => (pluginTrackSyncModal = null)}
    />
  {/if}

  <!-- Bulk Edit Metadata Modal -->
  {#if bulkEditModal}
    <BulkDiscModal
      trackCount={bulkEditModal.trackIds.length}
      artists={artists}
      bind:titleSource={bulkEditModal.titleSource}
      bind:displayTitleSource={bulkEditModal.displayTitleSource}
      bind:artist={bulkEditModal.artist}
      bind:album={bulkEditModal.album}
      bind:discNumber={bulkEditModal.discNumber}
      bind:discTotal={bulkEditModal.discTotal}
      saving={bulkEditModal.saving}
      onSubmit={submitBulkEdit}
      onClose={() => (bulkEditModal = null)}
    />
  {/if}

  <!-- Delete Confirmation Modal -->
  {#if deleteModal}
    <DeleteConfirmModal
      kind={deleteModal.kind}
      name={deleteModal.name}
      trackCount={deleteModal.trackCount}
      bind:confirmInput={deleteModal.confirmInput}
      deleting={deleteModal.deleting}
      onSubmit={submitDelete}
      onClose={() => (deleteModal = null)}
    />
  {/if}

  <!-- Merge Confirmation Modal -->
  {#if mergeConfirmModal}
    <MergeConfirmModal
      entityType={mergeConfirmModal.entityType}
      targetName={mergeConfirmModal.targetName}
      merging={mergeConfirmModal.merging}
      onConfirmMerge={confirmMerge}
      onKeepSeparate={mergeConfirmModal.entityType === 'album' ? keepAsSeparateVariant : null}
      onClose={() => (mergeConfirmModal = null)}
    />
  {/if}

  <!-- Merge Albums Modal -->
  {#if mergeAlbumsModal}
    <MergeAlbumsModal
      albumTitle={mergeAlbumsModal.albumTitle}
      initialAlbumId={mergeAlbumsModal.albumId}
      candidates={mergeAlbumsModal.candidates}
      loading={mergeAlbumsModal.loading}
      error={mergeAlbumsModal.error}
      merging={mergeAlbumsModal.merging}
      onSubmit={submitMergeAlbums}
      onClose={() => (mergeAlbumsModal = null)}
    />
  {/if}

  <!-- Artist Logo Modal -->
  {#if logoModal}
    <ArtistLogoModal
      artistId={logoModal.id}
      artistName={logoModal.name}
      currentLogoArtId={logoModal.currentLogoArtId}
      initialShowNameWithLogo={logoModal.showNameWithLogo}
      logoPlugins={logoCapablePlugins()}
      onSaved={async (msg) => {
        logoModal = null;
        showToast(msg);
        await loadScreenData(currentScreen, { preserveExisting: true });
        await loadTabData();
      }}
      onClose={() => (logoModal = null)}
    />
  {/if}

  <!-- Track Info Modal -->
  {#if trackInfoModal}
    <TrackInfoModal
      info={trackInfoModal.info}
      loading={trackInfoModal.loading}
      error={trackInfoModal.error}
      {formatDuration}
      onClose={() => (trackInfoModal = null)}
    />
  {/if}

  <!-- Bulk Rename Modal -->
  {#if bulkRenameTracks}
    <BulkRenameModal
      tracks={bulkRenameTracks}
      onDone={async (count) => {
        bulkRenameTracks = null;
        selectedTrackIds = new Set();
        lastSelectedTrackId = null;
        showToast(`Renamed ${count} track${count === 1 ? '' : 's'}`);
        await loadScreenData(currentScreen, { preserveExisting: true });
        await loadTabData();
      }}
      onClose={() => (bulkRenameTracks = null)}
    />
  {/if}

  <!-- Audio Recognition Modal -->
  {#if recognizeModalTracks}
    <RecognizeTracksModal
      tracks={recognizeModalTracks}
      plugins={recognizePlugins()}
      onDone={async (count) => {
        recognizeModalTracks = null;
        selectedTrackIds = new Set();
        lastSelectedTrackId = null;
        showToast(`Updated ${count} identified track${count === 1 ? '' : 's'}`);
        await loadScreenData(currentScreen, { preserveExisting: true });
        await loadTabData();
      }}
      onClose={() => (recognizeModalTracks = null)}
    />
  {/if}

  <!-- Bulk Track Album Lookup Modal -->
  {#if bulkTrackAlbumModal}
    <BulkTrackAlbumSyncModal
      pluginLabel={bulkTrackAlbumModal.pluginLabel}
      actionLabel={bulkTrackAlbumModal.actionLabel}
      loading={bulkTrackAlbumModal.loading}
      error={bulkTrackAlbumModal.error}
      preview={bulkTrackAlbumModal.preview}
      onDone={async (count) => {
        bulkTrackAlbumModal = null;
        showToast(`Updated album for ${count} track${count === 1 ? '' : 's'}`);
        await loadScreenData(currentScreen, { preserveExisting: true });
        await loadTabData();
      }}
      onClose={() => (bulkTrackAlbumModal = null)}
    />
  {/if}

  <!-- Prune Digital Twins Modal -->
  {#if pruneTwinsModal}
    <PruneTwinsModal
      selectedCount={pruneTwinsModal.selectedCount}
      loading={pruneTwinsModal.loading}
      error={pruneTwinsModal.error}
      preview={pruneTwinsModal.preview}
      onDone={async (deletedCount) => {
        pruneTwinsModal = null;
        selectedTrackIds = new Set();
        lastSelectedTrackId = null;
        showToast(`Pruned ${deletedCount} digital twin${deletedCount === 1 ? '' : 's'}`);
        await loadScreenData(currentScreen, { preserveExisting: true });
        await loadTabData();
      }}
      onClose={() => (pruneTwinsModal = null)}
    />
  {/if}

  <!-- Modify Art Modal -->
  {#if artModal}
    <ArtModal
      bind:modal={artModal}
      artPlugins={artCapablePlugins(artModal.kind)}
      pluginsEnabled={Boolean(uiConfig?.features.plugins)}
      isDirty={isArtModalDirty()}
      onFilePicked={onArtFilePicked}
      onUrlInput={onArtUrlInput}
      onCandidateSelected={onArtCandidateSelected}
      onQueryPlugin={queryArtFromPlugin}
      onSelectPluginOption={selectArtPluginOption}
      onSave={saveArtModal}
      onClose={closeArtModal}
    />
  {/if}

  <!-- Track Duplicates Modal -->
  {#if dupModal}
    <TrackDuplicatesModal
      trackTitle={dupModal.trackTitle}
      groups={dupModal.groups}
      loading={dupModal.loading}
      busyKey={dupModal.busyKey}
      currentTrackId={currentTrack?.id ?? null}
      {isPlaying}
      onTogglePreview={togglePreviewDuplicate}
      onOpenArtist={(id) => { dupModal = null; navigate({ kind: 'artist', id }); }}
      onOpenAlbum={(id) => { dupModal = null; navigate({ kind: 'album', id }); }}
      onKeep={dupModalKeep}
      onRestore={dupModalRestore}
      onDuplicate={dupModalDuplicate}
      onClose={() => (dupModal = null)}
    />
  {/if}

  <!-- Edit Disc Name Modal -->
  {#if discModal}
    <DiscNameModal
      disc={discModal.disc}
      bind:subtitle={discModal.subtitle}
      initialSubtitle={discModal.initialSubtitle}
      saving={discModal.saving}
      onSubmit={submitDiscEdit}
      onClose={() => (discModal = null)}
    />
  {/if}

  <!-- Re-scan Encoding Modal -->
  {#if encodingModal}
    <EncodingModal
      bind:encoding={encodingModal.encoding}
      onSubmit={submitEncoding}
      onClose={() => (encodingModal = null)}
    />
  {/if}

  {#if toastMsg}
    <div class="toast" transition:fly={{ y: 20, duration: 180 }}>{toastMsg}</div>
  {/if}
</div>
{/if}

<style>
  .auth-gate {
    min-height: 100vh;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
  }
  .auth-card {
    width: 100%;
    max-width: 360px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 18px;
    padding: 28px 24px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    box-shadow: 0 20px 48px rgba(0, 0, 0, 0.28);
  }
  .auth-brand {
    font-size: 1.35rem;
    font-weight: 700;
    letter-spacing: -0.02em;
  }
  .auth-sub {
    margin: 0 0 4px;
    font-size: 0.9rem;
    color: var(--text-secondary);
  }
  .auth-error {
    margin: 0;
    padding: 8px 10px;
    border-radius: 10px;
    font-size: 0.85rem;
    background: rgba(239, 68, 68, 0.14);
    color: #f87171;
    border: 1px solid rgba(239, 68, 68, 0.3);
  }
  .auth-card input {
    width: 100%;
    padding: 10px 12px;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface-alt);
    color: var(--text-primary);
    font: inherit;
    box-sizing: border-box;
  }
  .auth-card input:focus {
    outline: none;
    border-color: var(--accent);
  }
  .shell {
    min-height: 100vh;
    padding-bottom: 92px;
    max-width: 1120px;
    margin: 0 auto;
  }
  @media (max-width: 680px) {
    .shell {
      padding-bottom: calc(196px + env(safe-area-inset-bottom, 0px));
    }
  }
  .sticky-chrome {
    position: sticky;
    top: 0;
    z-index: 20;
    background: var(--bg-canvas);
  }
  .topbar {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px 16px;
    background: var(--bg-canvas);
    border-bottom: 1px solid var(--border-subtle);
  }
  .topbar-left, .topbar-right {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .brand {
    background: none;
    border: none;
    font-family: var(--font-display);
    font-size: 1.25rem;
    font-weight: 700;
    cursor: pointer;
    letter-spacing: -0.02em;
  }
  .search-wrap {
    flex: 1;
  }
  .search-wrap input {
    width: 100%;
    padding: 8px 14px;
    border-radius: 9999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    outline: none;
  }
  .search-wrap input:focus {
    border-color: var(--accent);
  }
  .status-banner {
    background: var(--accent-soft);
    color: var(--accent);
    padding: 6px 16px;
    font-size: 0.85rem;
    font-weight: 600;
  }
  .tabs {
    display: flex;
    gap: 6px;
    padding: 10px 16px 0;
    overflow-x: auto;
    border-bottom: 1px solid var(--border-subtle);
  }
  .tabs button {
    background: none;
    border: none;
    padding: 8px 14px 10px;
    font-weight: 600;
    color: var(--text-secondary);
    border-bottom: 2px solid transparent;
    cursor: pointer;
    transition: color 160ms ease, border-color 160ms ease;
  }
  .tabs button.active {
    color: var(--accent);
    border-bottom-color: var(--accent);
  }
  .action-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 12px 16px;
    gap: 12px;
    flex-wrap: wrap;
    border-bottom: 1px solid var(--border-subtle);
  }
  .action-bar.compact-bar {
    padding: 4px 0 12px;
    border-bottom: none;
  }
  .select-all-bar {
    display: flex;
    justify-content: flex-end;
    align-items: center;
    gap: 6px;
    padding: 4px 10px 6px;
  }
  .bulk-menu-wrap {
    position: relative;
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
  }
  .bulk-popover {
    right: 0;
    left: auto;
    top: calc(100% + 6px);
    min-width: 190px;
  }
  .section-row-right {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .select-all-control {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: 0.82rem;
    color: var(--text-secondary);
    cursor: pointer;
    user-select: none;
  }
  :global(.action-pill:disabled) {
    opacity: 0.45;
    cursor: not-allowed;
    pointer-events: none;
  }
  .bulk-buttons, .sort-controls {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .sort-controls select {
    height: 34px;
    padding: 0 34px 0 14px;
    border-radius: 9999px;
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-surface);
    background-position: right 10px center;
  }
  .content {
    padding: 8px 16px 24px;
  }
  .tile-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 16px;
  }
  @media (min-width: 700px) {
    .tile-grid {
      grid-template-columns: repeat(auto-fill, minmax(175px, 1fr));
    }
  }
  .tile {
    cursor: pointer;
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    -webkit-tap-highlight-color: transparent;
  }
  .tile.centered {
    text-align: center;
    align-items: center;
  }
  .art {
    position: relative;
    background: var(--bg-surface-alt);
    border: 1px solid var(--border-subtle);
    overflow: visible;
    display: flex;
    align-items: center;
    justify-content: center;
    min-height: 0;
  }
  .art img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    border-radius: inherit;
  }
  .art.circle .tile-menu-btn {
    top: 4px;
    right: 4px;
  }
  .art.square {
    width: 100%;
    aspect-ratio: 1;
    border-radius: 14px;
  }
  .art.circle {
    width: 100%;
    aspect-ratio: 1;
    border-radius: 9999px;
  }
  .art.thumb {
    width: 50px;
    height: 50px;
    border-radius: 10px;
    flex-shrink: 0;
  }
  .art.thumb.circle {
    border-radius: 9999px;
  }
  .art.detail-art {
    width: 175px;
    height: 175px;
    border-radius: 14px;
    flex-shrink: 0;
  }
  .art.detail-art.detail-art-lg {
    width: 264px;
    height: 264px;
    border-radius: 18px;
  }
  .art.detail-art.circle {
    border-radius: 9999px;
  }
  .art-ph {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
  }
  .tile-count-badge {
    position: absolute;
    top: 8px;
    left: 8px;
    width: 30px;
    height: 30px;
    border-radius: 9999px;
    background: rgba(24, 21, 18, 0.58);
    color: #fff;
    font-size: 0.78rem;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    pointer-events: none;
    user-select: none;
    -webkit-user-select: none;
  }
  .tile-menu-btn {
    position: absolute;
    top: 8px;
    right: 8px;
    width: 30px;
    height: 30px;
    border-radius: 9999px;
    border: none;
    background: rgba(24, 21, 18, 0.58);
    color: #fff;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    -webkit-tap-highlight-color: transparent;
    user-select: none;
    -webkit-user-select: none;
  }
  .tile-title {
    font-size: 1.15rem;
    font-weight: 700;
    margin-top: 4px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 100%;
  }
  .tile-sub {
    font-size: 0.85rem;
    font-weight: 400;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 100%;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 10px;
    border-radius: 12px;
    cursor: pointer;
    transition: background-color 150ms ease;
  }
  .row:hover {
    background: var(--bg-hover);
  }
  .row.playing {
    background: var(--accent-soft);
  }
  .row-meta {
    flex: 1;
    min-width: 0;
  }
  .row-title {
    font-size: 1.05rem;
    font-weight: 700;
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .row-sub {
    font-size: 0.82rem;
    font-weight: 400;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .track-num {
    width: 28px;
    text-align: center;
    color: var(--text-secondary);
    font-weight: 600;
  }
  .dup-badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 3px 6px;
    border-radius: 9999px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .detail-header {
    display: flex;
    gap: 22px;
    align-items: stretch;
    margin-bottom: 18px;
  }
  .detail-info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    padding: 4px 0;
  }
  .detail-info .bulk-buttons {
    margin-top: auto;
    padding-top: 12px;
  }
  @media (max-width: 640px) {
    .detail-header {
      flex-direction: column;
      align-items: center;
      text-align: center;
    }
    .detail-info {
      align-items: center;
      padding: 0;
    }
    .detail-info .bulk-buttons {
      margin-top: 0;
      padding-top: 4px;
    }
    .art.detail-art {
      width: 75vw;
      max-width: 360px;
      height: auto;
      aspect-ratio: 1;
      margin: 0 auto;
    }
    .detail-header .bulk-buttons {
      justify-content: center;
    }
    .artist-title-with-logo {
      flex-direction: column;
      align-items: center;
      text-align: center;
      gap: 8px;
    }
    .artist-logo {
      margin: 0 auto;
    }
  }
  .detail-info h1 {
    margin: 0 0 4px;
    font-size: 1.7rem;
  }
  .artist-title-with-logo {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 14px;
    margin: 0 0 6px;
  }
  .artist-title-with-logo h1 {
    margin: 0;
  }
  .artist-logo {
    max-height: 72px;
    max-width: min(320px, 100%);
    object-fit: contain;
    display: block;
  }
  .detail-sub {
    margin: 0 0 12px;
    color: var(--text-secondary);
    font-weight: 400;
  }
  .artist-link {
    color: var(--text-primary);
    text-decoration: none;
    font-weight: 500;
  }
  .artist-link:hover {
    text-decoration: underline;
  }
  .player-art-link {
    cursor: pointer;
    text-decoration: none;
    transition: transform 140ms ease;
  }
  .player-art-link:hover {
    transform: scale(1.04);
  }
  .player-artist-link {
    color: inherit;
    text-decoration: none;
  }
  .player-artist-link:hover {
    color: var(--text-primary);
    text-decoration: underline;
  }
  .disc-section.multi-disc + .disc-section.multi-disc {
    margin-top: 24px;
  }
  .disc-header {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 16px 0 8px;
    padding-bottom: 6px;
    border-bottom: 1px solid var(--border);
    font-size: 0.9rem;
    font-weight: 600;
    color: var(--text-secondary);
  }
  .disc-edit-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    padding: 0;
    border: none;
    border-radius: 9999px;
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
    opacity: 0.7;
    transition: opacity 0.15s, background 0.15s, color 0.15s;
  }
  .disc-edit-btn:hover {
    opacity: 1;
    background: var(--surface-hover, rgba(128, 128, 128, 0.16));
    color: var(--text-primary);
  }
  .section-heading {
    margin: 20px 0 8px;
    font-size: 1rem;
    color: var(--text-secondary);
  }
  .section-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .pill-btn {
    padding: 6px 14px;
    border-radius: 9999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    cursor: pointer;
    font-weight: 600;
  }
  .pill-btn.primary {
    background: var(--accent);
    color: var(--accent-fg);
    border-color: transparent;
  }
  .pill-btn.danger {
    background: var(--danger);
    color: #fff;
    border-color: transparent;
  }
  .pill-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
  .pill-btn.full {
    width: 100%;
    box-sizing: border-box;
  }
  .player-bar {
    position: fixed;
    left: 0;
    right: 0;
    bottom: 0;
    z-index: 60;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
    align-items: center;
    gap: 12px;
    padding: 10px 16px;
    background: var(--bg-surface);
    border-top: 1px solid var(--border-subtle);
    box-shadow: var(--shadow-soft);
    cursor: pointer;
    user-select: none;
    touch-action: none;
  }
  .player-bar.seeking {
    cursor: grabbing;
  }
  .menu-anchor {
    position: relative;
  }
  .theme-row {
    display: flex;
    gap: 4px;
    padding: 2px 6px;
  }
  .theme-row button {
    flex: 1;
    text-align: center;
    text-transform: capitalize;
    font-size: 0.8rem;
  }
  .enriched-meta {
    margin: 0 0 18px;
    border-radius: 14px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }
  .enriched-summary {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 10px 14px;
    font-size: 0.88rem;
    font-weight: 600;
    color: var(--text-secondary);
    cursor: pointer;
    list-style: none;
    user-select: none;
    -webkit-user-select: none;
    -webkit-tap-highlight-color: transparent;
  }
  .enriched-summary::-webkit-details-marker {
    display: none;
  }
  .enriched-summary:hover {
    color: var(--text-primary);
  }
  .enriched-chevron {
    display: inline-flex;
    transition: transform 160ms ease;
  }
  .enriched-meta[open] .enriched-chevron {
    transform: rotate(90deg);
  }
  .enriched-body {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 0 14px 12px;
  }
  .enriched-sub {
    font-size: 0.85rem;
    color: var(--text-secondary);
  }
  .genre-chips,
  .permalink-row {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .genre-chip {
    font-size: 0.75rem;
    padding: 3px 10px;
    border-radius: 9999px;
    background: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }
  .enriched-text {
    margin: 0;
    font-size: 0.88rem;
    line-height: 1.5;
    color: var(--text-primary);
    white-space: pre-line;
  }
  .permalink-chip {
    font-size: 0.75rem;
    font-weight: 600;
    text-transform: capitalize;
    padding: 3px 10px;
    border-radius: 9999px;
    background: var(--accent-soft);
    color: var(--accent);
    text-decoration: none;
  }
  .permalink-chip:hover {
    text-decoration: underline;
  }
  .dup-legend {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 14px;
    padding: 12px 16px;
    margin-bottom: 14px;
    font-size: 0.86rem;
    color: var(--text-secondary);
  }
  .dup-legend-intro {
    margin: 0 0 6px;
    color: var(--text-primary);
    font-weight: 500;
  }
  .dup-legend-list {
    margin: 0;
    padding-left: 18px;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .dup-legend-list strong {
    color: var(--text-primary);
  }
  .dup-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 14px;
    padding: 14px;
    margin-bottom: 12px;
  }
  .dup-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    margin-bottom: 10px;
    flex-wrap: wrap;
  }
  .dup-member {
    display: flex;
    gap: 10px;
    align-items: center;
    padding: 8px 10px;
    border-radius: 10px;
    border: 1px solid transparent;
    cursor: pointer;
    transition: background-color 140ms ease, border-color 140ms ease;
  }
  .dup-member.selected {
    background: var(--accent-soft);
    border-color: var(--accent);
  }
  .dup-play-btn {
    flex-shrink: 0;
  }
  .dup-member-info {
    flex: 1;
    min-width: 0;
  }
  .dup-member-title,
  .dup-member-path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .dup-tech {
    display: grid;
    grid-template-columns: 52px 88px 46px 48px 54px;
    gap: 8px;
    align-items: center;
    text-align: right;
    font-size: 0.82rem;
    color: var(--text-secondary);
    flex-shrink: 0;
  }
  .dup-col-codec {
    font-weight: 600;
    color: var(--text-primary);
  }
  .dup-status-badge {
    font-size: 0.72rem;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.03em;
    padding: 2px 8px;
    border-radius: 9999px;
    flex-shrink: 0;
    min-width: 50px;
    text-align: center;
  }
  .dup-status-badge.keep {
    background: var(--accent);
    color: var(--accent-fg);
  }
  .dup-status-badge.trash {
    background: rgba(184, 68, 53, 0.14);
    color: var(--danger);
  }
  .dup-excluded-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    margin-top: 6px;
    padding: 6px 8px;
    border-radius: 8px;
    background: var(--bg-canvas);
    border: 1px dashed var(--border-subtle);
    font-size: 0.78rem;
  }
  .dup-excluded-label {
    color: var(--text-secondary);
    font-weight: 600;
  }
  .dup-excluded-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 8px;
    border-radius: 9999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 0.76rem;
    cursor: pointer;
  }
  .dup-excluded-chip:hover {
    border-color: var(--accent);
    color: var(--accent);
  }
  .dup-excluded-undo {
    font-weight: 700;
  }
  @media (max-width: 720px) {
    .dup-member {
      flex-wrap: wrap;
    }
    .dup-tech {
      width: 100%;
      grid-template-columns: repeat(5, auto);
      justify-content: flex-end;
      text-align: right;
      padding-left: 66px;
    }
  }
  .vol-wrap {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .toast {
    position: fixed;
    bottom: 84px;
    left: 50%;
    transform: translateX(-50%);
    background: var(--text-primary);
    color: var(--bg-canvas);
    padding: 8px 16px;
    border-radius: 9999px;
    font-size: 0.85rem;
    font-weight: 600;
    z-index: 60;
    box-shadow: var(--shadow-soft);
  }
  .breadcrumbs {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px;
    padding: 4px 6px 10px;
    font-size: 0.9rem;
    color: var(--text-secondary);
  }
  .crumb-btn {
    border: none;
    background: transparent;
    color: var(--text-secondary);
    padding: 3px 6px;
    border-radius: 6px;
    cursor: pointer;
    font: inherit;
  }
  .crumb-btn:hover {
    color: var(--text-primary);
    background: var(--bg-hover);
  }
  .crumb-current {
    color: var(--text-primary);
    font-weight: 600;
    padding: 3px 6px;
  }
  .crumb-sep {
    display: inline-flex;
    align-items: center;
    opacity: 0.55;
  }
  .dir-row {
    border-bottom: 1px solid var(--border-subtle);
    border-radius: 10px;
  }
  .dir-icon-wrap {
    width: 50px;
    height: 50px;
    border-radius: 10px;
    background: var(--bg-surface-alt);
    border: 1px solid var(--border-subtle);
    color: var(--accent);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }
  .dir-chevron {
    width: 32px;
    height: 32px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    opacity: 0.7;
    flex-shrink: 0;
  }
  .empty-state {
    padding: 32px 16px;
    text-align: center;
    color: var(--text-secondary);
    font-size: 0.95rem;
  }
</style>

<script lang="ts">
  import { onMount } from 'svelte';
  import { fade, fly } from 'svelte/transition';
  import Icon from './lib/Icon.svelte';
  import MiniPlayer from './lib/MiniPlayer.svelte';
  import ProgressiveArt from './lib/ProgressiveArt.svelte';
  import TrackRow from './lib/TrackRow.svelte';
  import {
    ApiError,
    api,
    artUrl,
    formatDuration,
    formatTech,
    formatTrackArtists,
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
  let selectedDirKeys = $state<Set<string>>(new Set());

  // Player & Cast state
  let audioEl: HTMLAudioElement | undefined = $state();
  let queue = $state<TrackDto[]>([]);
  let queueIndex = $state<number>(0);
  let isPlaying = $state<boolean>(false);
  let currentTime = $state<number>(0);
  let duration = $state<number>(0);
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
    kind: 'track' | 'album' | 'artist' | 'playlist';
    item: any;
  } | null>(null);
  let adminPlugins = $state<PluginInfo[]>([]);
  let adminPluginsLoaded = $state<boolean>(false);
  let editModal = $state<{
    kind: 'track' | 'album' | 'artist';
    id: number;
    title: string;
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
  } | null>(null);
  let backdropDownTarget: EventTarget | null = null;
  let mergeConfirmModal = $state<{
    entityType: 'album' | 'artist';
    targetId: number;
    targetName: string;
    sourceId: number;
    payload: Record<string, unknown>;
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
  let bulkEditModal = $state<{
    trackIds: number[];
    discNumber: string;
    saving: boolean;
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
  let artModal = $state<{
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
        artModal ||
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
        const fallbackTab =
          screen.kind === 'album'
            ? 'albums'
            : screen.kind === 'artist' || screen.kind === 'artist_tracks'
              ? 'artists'
              : 'playlists';
        const allowedTabs = uiConfig?.tabs ?? [];
        const nextTab = allowedTabs.includes(fallbackTab) ? fallbackTab : allowedTabs[0] || 'albums';
        await navigate({ kind: 'main' }, { replace: true, tab: nextTab });
        return;
      }
      throw err;
    }

    if (seq === screenLoadSeq) {
      updateDocumentTitle(screen, activeTab);
    }
  }

  async function navigate(
    screen: Screen,
    opts: { replace?: boolean; tab?: string; filesFolder?: string | null; filesPath?: string } = {},
  ) {
    contextMenu = null;
    selectedTrackIds = new Set();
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
    contextMenu = null;
    showHamburger = false;
    showCastPicker = false;
    selectedTrackIds = new Set();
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
    if (!searchQuery.trim()) {
      searchResults = null;
      return;
    }
    searchTimer = window.setTimeout(async () => {
      searchResults = await api.search(searchQuery);
    }, 200);
  }

  // Dual Playback Engine (Browser HTML5 Audio + UPnP Control Point)
  async function startQueue(list: TrackDto[], startIdx = 0, shuffle = false) {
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

    if (activeRendererId) {
      await api.castPlayQueue(
        activeRendererId,
        items.map((t) => t.id),
        startIdx
      );
      isPlaying = true;
      currentTime = 0;
      duration = items[startIdx].duration_ms / 1000;
      updateMediaSession(items[startIdx]);
    } else if (audioEl) {
      audioEl.src = `/stream/${items[startIdx].id}`;
      currentTime = 0;
      duration = items[startIdx].duration_ms / 1000;
      await audioEl.play();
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
      title: t.title,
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

  async function togglePreviewDuplicate(m: DuplicateMemberDto) {
    if (currentTrack?.id === m.track_id) {
      await togglePlayPause();
      return;
    }
    const previewTrack: TrackDto = {
      id: m.track_id,
      title: m.title,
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
    await startQueue([previewTrack], 0, false);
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

  async function dupModalKeep(groupId: number, trackId: number) {
    if (!dupModal || dupModal.busyKey) return;
    dupModal.busyKey = `keep-${groupId}-${trackId}`;
    try {
      await api.pruneDuplicate(groupId, trackId);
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
      await api.castAction(activeRendererId, isPlaying ? 'pause' : 'play');
      isPlaying = !isPlaying;
      syncMediaSessionState();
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
      await api.castAction(activeRendererId, delta > 0 ? 'next' : 'prev');
      isPlaying = true;
      updateMediaSession(queue[next]);
    } else if (audioEl) {
      audioEl.src = `/stream/${queue[next].id}`;
      await audioEl.play();
      isPlaying = true;
      updateMediaSession(queue[next]);
    }
  }

  let lastMediaPosSync = 0;

  function onAudioTimeUpdate() {
    if (!audioEl || !currentTrack) return;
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
      api.castSeek(activeRendererId, Math.floor(target * 1000));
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

  function toggleTrackSelect(id: number) {
    const next = new Set(selectedTrackIds);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    selectedTrackIds = next;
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
    showToast(
      list.length === 1
        ? 'Playing next'
        : `Playing ${list.length} tracks next`,
    );
  }

  async function bulkAddQueue() {
    const list = await resolveVisibleTracks();
    if (!list.length) {
      showToast('No tracks to add');
      return;
    }
    queue = [...queue, ...list];
    showToast(`Added ${list.length} track${list.length === 1 ? '' : 's'} to queue`);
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

  function hasContextMenuItems(kind: 'track' | 'album' | 'artist' | 'playlist'): boolean {
    if (kind === 'track' || kind === 'album') return true;
    if (kind === 'playlist') return Boolean(uiConfig?.features.playlists);
    return Boolean(uiConfig?.is_admin);
  }

  function openMenu(e: MouseEvent, kind: 'track' | 'album' | 'artist' | 'playlist', item: any) {
    e.stopPropagation();
    if (!hasContextMenuItems(kind)) return;
    if (contextMenu && contextMenu.kind === kind && contextMenu.item?.id === item?.id) {
      contextMenu = null;
      return;
    }
    showHamburger = false;
    showCastPicker = false;
    contextMenu = {
      x: Math.min(e.clientX, window.innerWidth - 220),
      y: Math.min(e.clientY, window.innerHeight - 320),
      kind,
      item,
    };
  }

  async function reloadAfterAuthChange() {
    selectedTrackIds = new Set();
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

  function disconnectWebSocket() {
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
        if (msg.type === 'job_started') statusBanner = `Running ${msg.job}...`;
        else if (msg.type === 'job_progress') statusBanner = msg.message;
        else if (msg.type === 'job_completed') {
          statusBanner = null;
          showToast(msg.message);
        } else if (msg.type === 'library_updated') {
          loadTabData().catch(() => {});
          if (currentScreen.kind !== 'main') {
            loadScreenData(currentScreen, { preserveExisting: true }).catch(() => {});
          }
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
      api.renderers().then((r) => (renderers = r)).catch(() => {});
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

  function extractReleaseYear(al: AlbumDto): string | number | null {
    if (al.year != null) return al.year;
    const rd = al.release_date?.trim();
    if (!rd) return null;
    const m = rd.match(/\b(\d{4})\b/);
    return m ? m[1] : rd;
  }

  function formatAlbumSub(al: AlbumDto): string {
    return [extractReleaseYear(al), al.release_country, al.label]
      .filter((v) => v != null && String(v).trim() !== '')
      .join(' · ');
  }

  function formatAlbumReleaseLine(al: AlbumDto): string {
    return [extractReleaseYear(al), al.release_country, al.label, al.catalog_number, al.release_format]
      .filter((v) => v != null && String(v).trim() !== '')
      .join(' · ');
  }

  function editModalFieldsSnapshot(m: {
    title: string;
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

  function onBackdropPointerDown(e: PointerEvent) {
    backdropDownTarget = e.target;
  }

  function handleBackdropClick(e: MouseEvent, onClose: () => void, isDirty = false) {
    const startedOnBackdrop = backdropDownTarget === e.currentTarget;
    backdropDownTarget = null;
    if (!startedOnBackdrop || e.target !== e.currentTarget) return;
    if (isDirty) return;
    onClose();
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
      if (kind === 'album' && currentScreen.kind === 'album' && currentScreen.id === sourceId) {
        await navigate({ kind: 'album', id: res.id }, { replace: true });
        return;
      }
      if (kind === 'artist' && currentScreen.kind === 'artist' && currentScreen.id === sourceId) {
        await navigate({ kind: 'artist', id: res.id }, { replace: true });
        return;
      }
      if (
        kind === 'artist' &&
        currentScreen.kind === 'artist_tracks' &&
        currentScreen.id === sourceId
      ) {
        await navigate(
          { kind: 'artist_tracks', id: res.id, name: targetName || currentScreen.name },
          { replace: true },
        );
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
      await api.editTrack(modal.id, {
        title: modal.title.trim() || undefined,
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
        await navigate({ kind: 'main' }, { replace: true });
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
        selectedTrackIds: preselected,
      };
    } catch {
      if (!pluginTrackSyncModal || pluginTrackSyncModal.albumId !== albumId) return;
      pluginTrackSyncModal = {
        ...pluginTrackSyncModal,
        loading: false,
        error: `Failed to fetch tracklist from ${pluginDisplayName}. Check plugin configuration and try again.`,
      };
    }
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
    const { albumId, preview, selectedTrackIds, pluginDisplayName } = pluginTrackSyncModal;
    const updates = preview.matches
      .filter((m) => m.matched && selectedTrackIds.has(m.track_id))
      .map((m) => ({
        track_id: m.track_id,
        title: m.proposed_title,
        disc_number: m.proposed_disc_number,
        track_number: m.proposed_track_number,
        disc_subtitle: m.proposed_disc_subtitle,
      }));
    if (!updates.length) return;
    pluginTrackSyncModal.applying = true;
    try {
      const res = await api.applyAlbumTrackUpdates(albumId, updates);
      pluginTrackSyncModal = null;
      showToast(
        `Updated ${res.updated} ${res.updated === 1 ? 'track' : 'tracks'} from ${pluginDisplayName}`,
      );
      await loadScreenData(currentScreen, { preserveExisting: true });
    } catch {
      if (pluginTrackSyncModal) pluginTrackSyncModal.applying = false;
      showToast('Failed to apply track updates');
    }
  }

  function openBulkEditModal() {
    const trackIds = Array.from(selectedTrackIds);
    if (!trackIds.length) return;
    bulkEditModal = { trackIds, discNumber: '', saving: false };
  }

  async function submitBulkEdit(e: Event) {
    e.preventDefault();
    if (!bulkEditModal || bulkEditModal.saving) return;
    const raw = String(bulkEditModal.discNumber ?? '').trim();
    const disc = Number(raw);
    if (!Number.isInteger(disc) || disc < 1) {
      showToast('Enter a valid disc number (1 or higher)');
      return;
    }
    bulkEditModal.saving = true;
    const ids = bulkEditModal.trackIds;
    try {
      await Promise.all(ids.map((id) => api.editTrack(id, { disc_number: disc })));
      bulkEditModal = null;
      selectedTrackIds = new Set();
      showToast(`Moved ${ids.length} ${ids.length === 1 ? 'track' : 'tracks'} to Disk ${disc}`);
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
    artModal.error = null;
  }

  async function queryArtFromPlugin() {
    if (!artModal || !artModal.selectedPlugin || artModal.queryingPlugin) return;
    artModal.queryingPlugin = true;
    artModal.error = null;
    try {
      const res = await api.queryPluginArt(artModal.kind, artModal.id, artModal.selectedPlugin);
      if (!artModal) return;
      if (res.found && res.art_url) {
        if (artModal.pendingSource?.kind === 'file') {
          URL.revokeObjectURL(artModal.pendingSource.objectUrl);
        }
        artModal.previewUrl = api.artProxyUrl(res.art_url);
        artModal.pendingSource = { kind: 'url', url: res.art_url };
        artModal.selectedCandidate = '';
      } else if (res.found && res.data_url) {
        if (artModal.pendingSource?.kind === 'file') {
          URL.revokeObjectURL(artModal.pendingSource.objectUrl);
        }
        artModal.previewUrl = res.data_url;
        artModal.pendingSource = { kind: 'data_url', data_url: res.data_url };
        artModal.selectedCandidate = '';
      } else {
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
  onclick={() => { contextMenu = null; showHamburger = false; showCastPicker = false; }}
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
    if (audioEl && Number.isFinite(audioEl.duration) && audioEl.duration > 0) {
      duration = audioEl.duration;
    }
    updateMediaSessionPosition();
  }}
  ondurationchange={() => {
    if (audioEl && Number.isFinite(audioEl.duration) && audioEl.duration > 0) {
      duration = audioEl.duration;
    }
    updateMediaSessionPosition();
  }}
  onseeked={() => {
    if (audioEl) currentTime = audioEl.currentTime;
    updateMediaSessionPosition();
  }}
  onended={() => {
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
            {#if uiConfig?.features.admin_ui}
              {#if uiConfig.is_admin && selectedTrackIds.size > 0}
                <hr />
                <button onclick={() => {
                  openBulkEditModal();
                  showHamburger = false;
                }}>
                  <Icon name="edit" size={15} />
                  <span>Mark as Disk # ({selectedTrackIds.size})</span>
                </button>
              {/if}
              {#if uiConfig.is_admin && ((currentScreen.kind === 'album' && albumDetail) || (currentScreen.kind === 'artist' && artistDetail))}
                {@const activeKind = currentScreen.kind === 'album' ? 'album' : 'artist'}
                {@const activeItem = currentScreen.kind === 'album' ? albumDetail!.album : artistDetail!.artist}
                <hr />
                <div class="popover-label">{activeKind === 'album' ? 'This Album' : 'This Artist'}</div>
                <button onclick={() => {
                  openEditModal(activeKind, activeItem);
                  showHamburger = false;
                }}>
                  <Icon name="edit" size={15} />
                  <span>Edit metadata</span>
                </button>
                <button onclick={() => { openArtModal(activeKind, activeItem.id, activeItem.art_id); showHamburger = false; }}>
                  <Icon name="image" size={15} />
                  <span>Modify Art</span>
                </button>
                <button onclick={() => { triggerEntityRescan(activeKind, activeItem.id); showHamburger = false; }}>
                  <Icon name="refresh" size={15} />
                  <span>Re-scan</span>
                </button>
                {#if activeKind === 'album'}
                  <button onclick={() => { encodingModal = { kind: 'album', id: activeItem.id, encoding: 'koi8-r' }; showHamburger = false; }}>
                    <Icon name="charset" size={15} />
                    <span>Re-scan encoding</span>
                  </button>
                {/if}
                {#if uiConfig.features.tag_writeback}
                  <button onclick={() => { triggerWriteTags(activeKind, activeItem.id); showHamburger = false; }}>
                    <Icon name="save" size={15} />
                    <span>Write tags to file</span>
                  </button>
                {/if}
                {#if activeKind === 'album' && pluginActionsFor('album').length}
                  <hr />
                  {#each pluginActionsFor('album') as { plugin, action } (`${plugin.name}:${action.id}`)}
                    <button
                      class="ext-menu-item"
                      title={`External plugin: ${plugin.display_name || plugin.name}`}
                      onclick={() => {
                        showHamburger = false;
                        triggerAlbumPluginAction(activeItem.id, plugin, action);
                      }}
                    >
                      <Icon name="external" size={15} />
                      <span class="ext-menu-label">{action.label}</span>
                      <span class="ext-badge">Ext</span>
                    </button>
                  {/each}
                {/if}
              {/if}
            {/if}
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
        {#if searchResults.albums.length}
          <h3>Albums</h3>
          <div class="tile-grid">
            {#each searchResults.albums as al (al.id)}
              <div class="tile" onclick={() => { searchQuery = ''; searchResults = null; navigate({ kind: 'album', id: al.id }); }}>
                <div class="art square">
                  {#if al.art_id}<img src={artUrl(al.art_id)} alt={al.title} loading="lazy" />{:else}<div class="art-ph"><Icon name="music" size={24} /></div>{/if}
                  <span class="tile-count-badge tabular" title={`${al.track_count} ${al.track_count === 1 ? 'track' : 'tracks'}`}>{al.track_count}</span>
                </div>
                <div class="tile-title">{al.title}</div>
                <div class="tile-sub">
                  {#if al.artist_id != null}
                    <a
                      class="artist-link"
                      href={`/artists/${al.artist_id}`}
                      onclick={(e) => {
                        e.preventDefault();
                        e.stopPropagation();
                        searchQuery = '';
                        searchResults = null;
                        navigate({ kind: 'artist', id: al.artist_id! });
                      }}
                    >{al.artist_name}</a>
                  {:else}
                    {al.artist_name}
                  {/if}
                </div>
                {#if formatAlbumSub(al)}<div class="tile-sub tabular">{formatAlbumSub(al)}</div>{/if}
              </div>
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
              onOpenArtist={(id) => {
                searchQuery = '';
                searchResults = null;
                navigate({ kind: 'artist', id });
              }}
              showFavorite={Boolean(uiConfig?.features.favorites)}
              selected={selectedTrackIds.has(tr.id)}
              onPlay={() => startQueue(searchResults!.tracks, idx)}
              onToggleFavorite={() => toggleFavorite('track', tr.id, tr.is_favorite)}
              onToggleSelect={() => toggleTrackSelect(tr.id)}
              onOpenMenu={(e) => openMenu(e, 'track', tr)}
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
                <div class="tile" onclick={() => navigate({ kind: 'album', id: al.id })}>
                  <div class="art square">
                    {#if al.art_id}<img src={artUrl(al.art_id)} alt={al.title} loading="lazy" />{:else}<div class="art-ph"><Icon name="music" size={24} /></div>{/if}
                    <span class="tile-count-badge tabular" title={`${al.track_count} ${al.track_count === 1 ? 'track' : 'tracks'}`}>{al.track_count}</span>
                    {#if hasContextMenuItems('album')}
                      <button class="tile-menu-btn" onclick={(e) => openMenu(e, 'album', al)}><Icon name="more" size={16} /></button>
                    {/if}
                  </div>
                  <div class="tile-title">{al.title}</div>
                  <div class="tile-sub">
                    {#if al.artist_id != null}
                      <a
                        class="artist-link"
                        href={`/artists/${al.artist_id}`}
                        onclick={(e) => {
                          e.preventDefault();
                          e.stopPropagation();
                          navigate({ kind: 'artist', id: al.artist_id! });
                        }}
                      >{al.artist_name}</a>
                    {:else}
                      {al.artist_name}
                    {/if}
                  </div>
                  <div class="tile-sub tabular">{formatAlbumSub(al)}</div>
                </div>
              {/each}
            </div>
          {:else}
            {#each albums as al (al.id)}
              <div class="row" onclick={() => navigate({ kind: 'album', id: al.id })}>
                <div class="art thumb">
                  {#if al.art_id}<img src={artUrl(al.art_id, 'tiny')} alt="" loading="lazy" />{:else}<div class="art-ph"><Icon name="music" size={24} /></div>{/if}
                </div>
                <div class="row-meta">
                  <div class="row-title">{al.title}</div>
                  <div class="row-sub">
                    {#if al.artist_id != null}
                      <a
                        class="artist-link"
                        href={`/artists/${al.artist_id}`}
                        onclick={(e) => {
                          e.preventDefault();
                          e.stopPropagation();
                          navigate({ kind: 'artist', id: al.artist_id! });
                        }}
                      >{al.artist_name}</a>
                    {:else}
                      {al.artist_name}
                    {/if}
                  </div>
                  <div class="row-sub tabular">{formatAlbumSub(al)}</div>
                </div>
                {#if hasContextMenuItems('album')}
                  <button class="circle-btn sm" onclick={(e) => openMenu(e, 'album', al)}><Icon name="more" size={16} /></button>
                {/if}
              </div>
            {/each}
          {/if}

        {:else if activeTab === 'artists'}
          {#if viewMode === 'tiles'}
            <div class="tile-grid">
              {#each artists as ar (ar.id)}
                <div class="tile centered" onclick={() => navigate({ kind: 'artist', id: ar.id })}>
                  <div class="art circle">
                    {#if ar.art_id}<img src={artUrl(ar.art_id)} alt={ar.name} loading="lazy" />{:else}<div class="art-ph"><Icon name="artist" size={24} /></div>{/if}
                    {#if hasContextMenuItems('artist')}
                      <button class="tile-menu-btn" onclick={(e) => openMenu(e, 'artist', ar)}><Icon name="more" size={16} /></button>
                    {/if}
                  </div>
                  <div class="tile-title">{ar.name}</div>
                  <div class="tile-sub tabular">{ar.album_count} albums</div>
                  <div class="tile-sub tabular">{ar.track_count} tracks</div>
                </div>
              {/each}
            </div>
          {:else}
            {#each artists as ar (ar.id)}
              <div class="row" onclick={() => navigate({ kind: 'artist', id: ar.id })}>
                <div class="art thumb circle">
                  {#if ar.art_id}<img src={artUrl(ar.art_id, 'tiny')} alt="" loading="lazy" />{:else}<div class="art-ph"><Icon name="artist" size={24} /></div>{/if}
                </div>
                <div class="row-meta">
                  <div class="row-title">{ar.name}</div>
                  <div class="row-sub tabular">{ar.album_count} albums</div>
                  <div class="row-sub tabular">{ar.track_count} tracks</div>
                </div>
                {#if hasContextMenuItems('artist')}
                  <button class="circle-btn sm" onclick={(e) => openMenu(e, 'artist', ar)}><Icon name="more" size={16} /></button>
                {/if}
              </div>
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
              selected={selectedTrackIds.has(tr.id)}
              onPlay={() => startQueue(tracks, idx)}
              onToggleFavorite={() => toggleFavorite('track', tr.id, tr.is_favorite)}
              onToggleSelect={() => toggleTrackSelect(tr.id)}
              onOpenMenu={(e) => openMenu(e, 'track', tr)}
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
                showFavorite={Boolean(uiConfig?.features.favorites)}
                selected={selectedTrackIds.has(tr.id)}
                onPlay={() => startQueue(filesListing!.tracks, idx)}
                onToggleFavorite={() => toggleFavorite('track', tr.id, tr.is_favorite)}
                onToggleSelect={() => toggleTrackSelect(tr.id)}
                onOpenMenu={(e) => openMenu(e, 'track', tr)}
              />
            {/each}
            {#if !filesListing.directories.length && !filesListing.tracks.length}
              <div class="empty-state">No directories or tracks in this location.</div>
            {/if}
          {/if}

        {:else if activeTab === 'playlists'}
          <div class="tile-grid">
            {#each playlists as pl (pl.id)}
              <div class="tile" onclick={() => navigate({ kind: 'playlist', id: pl.id })}>
                <div class="art square">
                  {#if pl.art_id}<img src={artUrl(pl.art_id)} alt={pl.title} loading="lazy" />{:else}<div class="art-ph"><Icon name="playlist" size={24} /></div>{/if}
                  {#if hasContextMenuItems('playlist')}
                    <button class="tile-menu-btn" onclick={(e) => openMenu(e, 'playlist', pl)}><Icon name="more" size={16} /></button>
                  {/if}
                </div>
                <div class="tile-title">{pl.title}</div>
                <div class="tile-sub tabular">{pl.track_count} tracks | {formatDuration(pl.total_duration_ms)}</div>
              </div>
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
                selected={selectedTrackIds.has(tr.id)}
                onPlay={() => startQueue(favorites.tracks, idx)}
                onToggleFavorite={() => toggleFavorite('track', tr.id, tr.is_favorite)}
                onToggleSelect={() => toggleTrackSelect(tr.id)}
                onOpenMenu={(e) => openMenu(e, 'track', tr)}
              />
            {/each}
          {/if}
          {#if favorites.albums.length}
            <h3>Favorite Albums</h3>
            <div class="tile-grid">
              {#each favorites.albums as al (al.id)}
                <div class="tile" onclick={() => navigate({ kind: 'album', id: al.id })}>
                  <div class="art square">
                    {#if al.art_id}<img src={artUrl(al.art_id)} alt="" />{:else}<div class="art-ph"><Icon name="music" size={24} /></div>{/if}
                    <span class="tile-count-badge tabular" title={`${al.track_count} ${al.track_count === 1 ? 'track' : 'tracks'}`}>{al.track_count}</span>
                  </div>
                  <div class="tile-title">{al.title}</div>
                  <div class="tile-sub">
                    {#if al.artist_id != null}
                      <a
                        class="artist-link"
                        href={`/artists/${al.artist_id}`}
                        onclick={(e) => {
                          e.preventDefault();
                          e.stopPropagation();
                          navigate({ kind: 'artist', id: al.artist_id! });
                        }}
                      >{al.artist_name}</a>
                    {:else}
                      {al.artist_name}
                    {/if}
                  </div>
                </div>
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
          <div class="art detail-art">
            {#if albumDetail.album.art_id}<ProgressiveArt artId={albumDetail.album.art_id} alt={albumDetail.album.title} />{:else}<div class="art-ph"><Icon name="music" size={24} /></div>{/if}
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
          <div class="select-all-bar">
            <label class="select-all-control">
              <span>{selectedFrom(albumDetail.tracks).length ? `${selectedFrom(albumDetail.tracks).length} selected` : 'Select all'}</span>
              <input
                type="checkbox"
                class="track-select-cb"
                checked={allTracksSelected(albumDetail.tracks)}
                indeterminate={someTracksSelected(albumDetail.tracks)}
                onchange={() => toggleSelectAll(albumDetail!.tracks)}
              />
            </label>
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
                selected={selectedTrackIds.has(tr.id)}
                onPlay={() => startQueue(albumDetail!.tracks, flatIdx)}
                onToggleFavorite={() => toggleFavorite('track', tr.id, tr.is_favorite)}
                onToggleSelect={() => toggleTrackSelect(tr.id)}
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
              <div class="tile" onclick={() => navigate({ kind: 'album', id: al.id })}>
                <div class="art square">
                  {#if al.art_id}<img src={artUrl(al.art_id)} alt={al.title} loading="lazy" />{:else}<div class="art-ph"><Icon name="music" size={24} /></div>{/if}
                  <span class="tile-count-badge tabular" title={`${al.track_count} ${al.track_count === 1 ? 'track' : 'tracks'}`}>{al.track_count}</span>
                </div>
                <div class="tile-title">{al.title}</div>
                <div class="tile-sub tabular">{formatAlbumSub(al)}</div>
              </div>
            {/each}
          </div>
        {/if}
      </section>
      {/key}

    {:else if currentScreen.kind === 'artist' && artistDetail && artistDetail.artist.id === currentScreen.id}
      {#key artistDetail.artist.id}
      <section in:fly={{ y: 12, duration: 220 }}>
        <div class="detail-header">
          <div class="art detail-art circle">
            {#if artistDetail.artist.art_id}<ProgressiveArt artId={artistDetail.artist.art_id} alt={artistDetail.artist.name} />{:else}<div class="art-ph"><Icon name="artist" size={24} /></div>{/if}
          </div>
          <div class="detail-info">
            <h1>{artistDetail.artist.name}</h1>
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
              <label class="select-all-control">
                <span>{selectedFrom(artistDetail.top_tracks).length ? `${selectedFrom(artistDetail.top_tracks).length} selected` : 'Select all'}</span>
                <input
                  type="checkbox"
                  class="track-select-cb"
                  checked={allTracksSelected(artistDetail.top_tracks)}
                  indeterminate={someTracksSelected(artistDetail.top_tracks)}
                  onchange={() => toggleSelectAll(artistDetail!.top_tracks)}
                />
              </label>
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
            showFavorite={Boolean(uiConfig?.features.favorites)}
            selected={selectedTrackIds.has(tr.id)}
            onPlay={() => startQueue(artistDetail!.top_tracks, idx)}
            onToggleFavorite={() => toggleFavorite('track', tr.id, tr.is_favorite)}
            onToggleSelect={() => toggleTrackSelect(tr.id)}
            onOpenMenu={(e) => openMenu(e, 'track', tr)}
          />
        {/each}

        {#if artistDetail.albums.length}
          <h3 class="section-heading">Albums</h3>
          <div class="tile-grid">
            {#each artistDetail.albums as al (al.id)}
              <div class="tile" onclick={() => navigate({ kind: 'album', id: al.id })}>
                <div class="art square">
                  {#if al.art_id}<img src={artUrl(al.art_id)} alt={al.title} loading="lazy" />{:else}<div class="art-ph"><Icon name="music" size={24} /></div>{/if}
                  <span class="tile-count-badge tabular" title={`${al.track_count} ${al.track_count === 1 ? 'track' : 'tracks'}`}>{al.track_count}</span>
                </div>
                <div class="tile-title">{al.title}</div>
                <div class="tile-sub tabular">{formatAlbumSub(al)}</div>
              </div>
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
            <label class="select-all-control">
              <span>{selectedFrom(artistAllTracks).length ? `${selectedFrom(artistAllTracks).length} selected` : 'Select all'}</span>
              <input
                type="checkbox"
                class="track-select-cb"
                checked={allTracksSelected(artistAllTracks)}
                indeterminate={someTracksSelected(artistAllTracks)}
                onchange={() => toggleSelectAll(artistAllTracks)}
              />
            </label>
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
            showFavorite={Boolean(uiConfig?.features.favorites)}
            selected={selectedTrackIds.has(tr.id)}
            onPlay={() => startQueue(artistAllTracks, idx)}
            onToggleFavorite={() => toggleFavorite('track', tr.id, tr.is_favorite)}
            onToggleSelect={() => toggleTrackSelect(tr.id)}
            onOpenMenu={(e) => openMenu(e, 'track', tr)}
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
            selected={selectedTrackIds.has(tr.id)}
            onPlay={() => startQueue(playlistDetail!.tracks, idx)}
            onToggleFavorite={() => toggleFavorite('track', tr.id, tr.is_favorite)}
            onToggleSelect={() => toggleTrackSelect(tr.id)}
            onOpenMenu={(e) => openMenu(e, 'track', tr)}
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
        <h2>Duplicate Groups</h2>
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
                  disabled={grp.winner_track_id == null}
                  onclick={async () => {
                    await api.pruneDuplicate(grp.id, grp.winner_track_id ?? undefined);
                    duplicates = await api.duplicates();
                    showToast('Unselected duplicates moved to Trash');
                  }}
                >Keep selected</button>
              </div>
            </div>
            {#each grp.members as m (m.track_id)}
              {@const isKept = grp.winner_track_id === m.track_id}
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
                  title={isThisPlaying ? 'Pause preview' : 'Play preview'}
                  onclick={(e) => {
                    e.preventDefault();
                    e.stopPropagation();
                    togglePreviewDuplicate(m);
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
                {#if grp.winner_track_id != null}
                  <span class="dup-status-badge" class:keep={isKept} class:trash={!isKept}>
                    {isKept ? 'Keep' : 'Trash'}
                  </span>
                {/if}
              </label>
            {/each}
          </div>
        {/each}
      </section>
    {/if}
  </main>

  <!-- Persistent Mini-Player Bar -->
  {#if currentTrack}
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
        renderers = await api.renderers();
        showCastPicker = !showCastPicker;
      }}
      onSelectRenderer={(r) => {
        activeRendererId = r ? r.id : null;
        showCastPicker = false;
        if (r) showToast(`Casting to ${r.friendly_name}`);
      }}
      onToggleQueueDrawer={() => (showQueueDrawer = !showQueueDrawer)}
    />
  {/if}

  <!-- Queue Drawer -->
  {#if showQueueDrawer}
    <div class="modal-backdrop" onclick={() => (showQueueDrawer = false)}>
      <div class="drawer" transition:fly={{ y: 60, duration: 220 }} onclick={(e) => e.stopPropagation()}>
        <div class="section-row">
          <h3>Queue ({queue.length})</h3>
          <div class="vol-wrap">
            <Icon name="volume" size={16} />
            <input type="range" min="0" max="100" value={volume} oninput={onVolume} />
          </div>
          <button class="circle-btn sm" aria-label="Close queue" onclick={() => (showQueueDrawer = false)}>
            <Icon name="close" size={15} />
          </button>
        </div>
        {#each queue as t, i}
          <div class="row compact" class:playing={i === queueIndex} onclick={() => startQueue(queue, i)}>
            <div class="track-num tabular">{i + 1}</div>
            <div class="row-meta">
              <div class="row-title">{t.title}</div>
              <div class="row-sub">{formatTrackArtists(t)}</div>
            </div>
          </div>
        {/each}
      </div>
    </div>
  {/if}

  <!-- Context Menu -->
  {#if contextMenu}
    <div class="popover floating" style={`left:${contextMenu.x}px;top:${contextMenu.y}px`} onclick={(e) => e.stopPropagation()}>
      {#if contextMenu.kind === 'track'}
        <button onclick={() => { queue.splice(queueIndex + 1, 0, contextMenu!.item); queue = [...queue]; contextMenu = null; showToast('Playing next'); }}>Play next</button>
        <button onclick={() => { queue = [...queue, contextMenu!.item]; contextMenu = null; showToast('Added to end of queue'); }}>Play last</button>
        {#if uiConfig?.features.favorites}
          <button onclick={() => { toggleFavorite('track', contextMenu!.item.id, contextMenu!.item.is_favorite); contextMenu = null; }}>
            {contextMenu.item.is_favorite ? 'Remove favorite' : 'Add to favorites'}
          </button>
        {/if}
        {#if uiConfig?.features.playlists}
          <button onclick={async () => { playlistModalTrackIds = [contextMenu!.item.id]; playlists = await api.playlists(); showPlaylistModal = true; contextMenu = null; }}>Add to playlist</button>
        {/if}
        {#if contextMenu.item.artist_id}
          <button onclick={() => { navigate({ kind: 'artist', id: contextMenu!.item.artist_id }); }}>
            {(contextMenu.item.additional_artists?.length ?? 0) > 0
              ? `View ${contextMenu.item.artist_name}`
              : 'View Artist'}
          </button>
        {/if}
        {#each contextMenu.item.additional_artists ?? [] as extra (extra.id)}
          <button onclick={() => { navigate({ kind: 'artist', id: extra.id }); }}>
            View {extra.name}
          </button>
        {/each}
        {#if contextMenu.item.album_id}
          <button onclick={() => { navigate({ kind: 'album', id: contextMenu!.item.album_id }); }}>View Album</button>
        {/if}
      {/if}

      {#if contextMenu.kind === 'playlist' && contextMenu.item.is_owner}
        <button onclick={() => { openShareModal(contextMenu!.item); contextMenu = null; }}>
          <Icon name="share" size={15} />
          <span>Share</span>
        </button>
        <button onclick={() => { openArtModal('playlist', contextMenu!.item.id, contextMenu!.item.art_id ?? null); contextMenu = null; }}>
          <Icon name="image" size={15} />
          <span>Modify Art</span>
        </button>
      {/if}

      {#if contextMenu.kind === 'album'}
        <button onclick={async () => {
          const id = contextMenu!.item.id;
          contextMenu = null;
          insertPlayNext(await resolveAlbumTracks(id));
        }}>
          <Icon name="queue-next" size={15} />
          <span>Play next</span>
        </button>
        <button onclick={async () => {
          const id = contextMenu!.item.id;
          contextMenu = null;
          const list = await resolveAlbumTracks(id);
          if (!list.length) {
            showToast('No tracks to add');
            return;
          }
          queue = [...queue, ...list];
          showToast(`Added ${list.length} track${list.length === 1 ? '' : 's'} to queue`);
        }}>
          <Icon name="queue-add" size={15} />
          <span>Play last</span>
        </button>
        {#if uiConfig?.features.playlists}
          <button onclick={async () => {
            const id = contextMenu!.item.id;
            contextMenu = null;
            const list = await resolveAlbumTracks(id);
            if (!list.length) {
              showToast('No tracks to add');
              return;
            }
            playlistModalTrackIds = list.map((t) => t.id);
            playlists = await api.playlists();
            showPlaylistModal = true;
          }}>
            <Icon name="playlist-add" size={15} />
            <span>Add to playlist</span>
          </button>
        {/if}
      {/if}

      {#if uiConfig?.is_admin && contextMenu.kind !== 'playlist'}
        {#if contextMenu.kind === 'track' || contextMenu.kind === 'album'}<hr />{/if}
        {#if contextMenu.kind === 'track' && selectedTrackIds.size > 1 && selectedTrackIds.has(contextMenu.item.id)}
          <button onclick={() => {
            openBulkEditModal();
            contextMenu = null;
          }}>
            <Icon name="edit" size={15} />
            <span>Mark as Disk # ({selectedTrackIds.size})</span>
          </button>
        {/if}
        <button onclick={() => {
          openEditModal(contextMenu!.kind as any, contextMenu!.item);
          contextMenu = null;
        }}>
          <Icon name="edit" size={15} />
          <span>Edit metadata</span>
        </button>
        <button onclick={() => { openArtModal(contextMenu!.kind as any, contextMenu!.item.id, contextMenu!.item.art_id ?? null); contextMenu = null; }}>
          <Icon name="image" size={15} />
          <span>Modify Art</span>
        </button>
        {#if contextMenu.kind === 'album' || contextMenu.kind === 'artist'}
          <button onclick={() => { triggerEntityRescan(contextMenu!.kind as 'album' | 'artist', contextMenu!.item.id); contextMenu = null; }}>
            <Icon name="refresh" size={15} />
            <span>Re-scan</span>
          </button>
        {/if}
        {#if contextMenu.kind === 'track' || contextMenu.kind === 'album'}
          <button onclick={() => { encodingModal = { kind: contextMenu!.kind as any, id: contextMenu!.item.id, encoding: 'koi8-r' }; contextMenu = null; }}>
            <Icon name="charset" size={15} />
            <span>Re-scan encoding</span>
          </button>
        {/if}
        {#if uiConfig.features.tag_writeback}
          <button onclick={() => { triggerWriteTags(contextMenu!.kind as any, contextMenu!.item.id); contextMenu = null; }}>
            <Icon name="save" size={15} />
            <span>Write tags to file</span>
          </button>
        {/if}
        {#if contextMenu.kind === 'album' && pluginActionsFor('album').length}
          <hr />
          {#each pluginActionsFor('album') as { plugin, action } (`${plugin.name}:${action.id}`)}
            <button
              class="ext-menu-item"
              title={`External plugin: ${plugin.display_name || plugin.name}`}
              onclick={() => {
                const aid = contextMenu!.item.id;
                contextMenu = null;
                triggerAlbumPluginAction(aid, plugin, action);
              }}
            >
              <Icon name="external" size={15} />
              <span class="ext-menu-label">{action.label}</span>
              <span class="ext-badge">Ext</span>
            </button>
          {/each}
        {/if}
        {#if contextMenu.kind === 'track' || contextMenu.kind === 'album'}
          <hr />
          <button
            class="danger"
            onclick={() => {
              openDeleteModal(contextMenu!.kind as 'track' | 'album', contextMenu!.item);
              contextMenu = null;
            }}
          >
            <Icon name="trash" size={15} />
            <span>Delete</span>
          </button>
        {/if}
      {/if}
    </div>
  {/if}

  <!-- Sign In Modal -->
  {#if showLoginModal}
    <div class="modal-backdrop" onclick={() => (showLoginModal = false)}>
      <form class="modal" onclick={(e) => e.stopPropagation()} onsubmit={handleLogin}>
        <div class="modal-header">
          <h3>Sign In</h3>
          <button type="button" class="circle-btn sm" aria-label="Close" onclick={() => (showLoginModal = false)}>
            <Icon name="close" size={15} />
          </button>
        </div>
        <input placeholder="Username" bind:value={loginUser} required />
        <input type="password" placeholder="Password" bind:value={loginPass} required />
        <div class="modal-actions">
          <button type="button" class="pill-btn" onclick={() => (showLoginModal = false)}>Cancel</button>
          <button type="submit" class="pill-btn primary">Sign In</button>
        </div>
      </form>
    </div>
  {/if}

  <!-- Share Playlist Modal -->
  {#if shareModal}
    <div class="modal-backdrop" onclick={() => (shareModal = null)}>
      <div class="modal" onclick={(e) => e.stopPropagation()}>
        <div class="modal-header">
          <h3>Share "{shareModal.title}"</h3>
          <button type="button" class="circle-btn sm" aria-label="Close" onclick={() => (shareModal = null)}>
            <Icon name="close" size={15} />
          </button>
        </div>
        {#if shareModal.loading}
          <p class="detail-sub">Generating secret link…</p>
        {:else if shareModal.token}
          <p class="detail-sub">Anyone with this secret link can view and play this playlist.</p>
          <input
            readonly
            value={`${window.location.origin}/playlists/shared/${encodeURIComponent(shareModal.token)}`}
            onclick={(e) => (e.currentTarget as HTMLInputElement).select()}
          />
          <div class="modal-actions">
            <button type="button" class="pill-btn danger" onclick={revokeShareLink}>Revoke</button>
            <button type="button" class="pill-btn" onclick={regenerateShareLink}>Regenerate</button>
            <button type="button" class="pill-btn primary" onclick={() => copyShareLink(shareModal!.token!)}>Copy link</button>
          </div>
        {/if}
      </div>
    </div>
  {/if}

  <!-- Add to Playlist Modal -->
  {#if showPlaylistModal}
    <div
      class="modal-backdrop"
      onpointerdown={onBackdropPointerDown}
      onclick={(e) => handleBackdropClick(e, () => (showPlaylistModal = false), newPlaylistTitle.trim() !== '')}
    >
      <div class="modal" onclick={(e) => e.stopPropagation()}>
        <div class="modal-header">
          <h3>Add to Playlist</h3>
          <button type="button" class="circle-btn sm" aria-label="Close" onclick={() => (showPlaylistModal = false)}>
            <Icon name="close" size={15} />
          </button>
        </div>
        {#if playlists.length}
          <div class="playlist-picker-list">
            {#each playlists as pl}
              <button class="pill-btn full" onclick={async () => {
                await api.addPlaylistTracks(pl.id, playlistModalTrackIds);
                showPlaylistModal = false;
                showToast(`Added to ${pl.title}`);
              }}>{pl.title}</button>
            {/each}
          </div>
          <hr class="modal-sep" />
        {/if}
        <form class="modal-form" onsubmit={async (e) => {
          e.preventDefault();
          if (!newPlaylistTitle.trim()) return;
          const { id } = await api.createPlaylist(newPlaylistTitle);
          await api.addPlaylistTracks(id, playlistModalTrackIds);
          newPlaylistTitle = '';
          showPlaylistModal = false;
          showToast('Created playlist');
          await loadTabData();
        }}>
          <input placeholder="New playlist title..." bind:value={newPlaylistTitle} />
          <button type="submit" class="pill-btn primary full">Create & Add</button>
        </form>
      </div>
    </div>
  {/if}

  <!-- Edit Metadata Modal -->
  {#if editModal}
    <div
      class="modal-backdrop"
      onpointerdown={onBackdropPointerDown}
      onclick={(e) => handleBackdropClick(e, () => (editModal = null), isEditModalDirty())}
    >
      <form class="modal" onclick={(e) => e.stopPropagation()} onsubmit={submitEdit}>
        <div class="modal-header">
          <h3>Edit {editModal.kind}</h3>
          <button type="button" class="circle-btn sm" aria-label="Close" onclick={() => (editModal = null)}>
            <Icon name="close" size={15} />
          </button>
        </div>
        <input placeholder={editModal.kind === 'artist' ? 'Artist name' : 'Title'} bind:value={editModal.title} required />
        {#if editModal.kind === 'album'}
          <input placeholder="Album artist" bind:value={editModal.artist} />
          <div class="modal-row">
            <input placeholder="Year" bind:value={editModal.year} />
            <select bind:value={editModal.release_format} aria-label="Release format">
              <option value="">Format (unspecified)</option>
              <option value="CD">CD</option>
              <option value="LP">LP</option>
              <option value="Digital">Digital</option>
            </select>
          </div>
          <input placeholder="Country (e.g. Germany, US, Japan)" bind:value={editModal.release_country} />
          <input placeholder="Label (e.g. Harvest, Mercury)" bind:value={editModal.label} />
          <input placeholder="Catalog # (e.g. CDP 7 46025 2)" bind:value={editModal.catalog_number} />
        {:else if editModal.kind === 'track'}
          <input placeholder="Main artist" bind:value={editModal.artist} list="known-artists-list" />
          <div class="extra-artists-field">
            <span class="extra-artists-label">Additional artists</span>
            {#if editModal.additional_artists.length}
              <div class="extra-artist-chips">
                {#each editModal.additional_artists as extraName, idx (extraName + idx)}
                  <span class="extra-artist-chip">
                    <span>{extraName}</span>
                    <button
                      type="button"
                      class="chip-remove"
                      aria-label={`Remove ${extraName}`}
                      onclick={() => removeEditAdditionalArtist(idx)}
                    >×</button>
                  </span>
                {/each}
              </div>
            {/if}
            <div class="extra-artist-add-row">
              <input
                placeholder="Add contributing artist (e.g. Meja, Deadmau5)"
                list="known-artists-list"
                bind:value={editModal.newAdditionalArtist}
                onkeydown={(ev) => {
                  if (ev.key === 'Enter') {
                    ev.preventDefault();
                    addEditAdditionalArtist();
                  }
                }}
              />
              <button
                type="button"
                class="pill-btn sm"
                disabled={!editModal.newAdditionalArtist.trim()}
                onclick={addEditAdditionalArtist}
              >Add</button>
            </div>
            <datalist id="known-artists-list">
              {#each artists as ar (ar.id)}
                <option value={ar.name}></option>
              {/each}
            </datalist>
          </div>
          <input placeholder="Album" bind:value={editModal.album} />
          <input placeholder="Year" bind:value={editModal.year} />
          <div class="modal-row">
            <input placeholder="Disc #" bind:value={editModal.disc_number} />
            <input placeholder="Track #" bind:value={editModal.track_number} />
          </div>
          <input placeholder="Disc subtitle (e.g. Music for Loving)" bind:value={editModal.disc_subtitle} />
        {/if}
        {#if adminPlugins.some((p) => (p.inputs?.[editModal!.kind]?.length ?? 0) > 0)}
          <hr class="modal-sep" />
          <div class="plugin-inputs-section">
            <div class="plugin-section-title">External Providers</div>
            {#each adminPlugins.filter((p) => (p.inputs?.[editModal!.kind]?.length ?? 0) > 0) as plugin}
              <div class="plugin-group">
                <div class="plugin-group-header">
                  <span>{plugin.display_name || plugin.name}</span>
                  {#if editModal.pluginPermalinks[plugin.name]}
                    <a
                      class="plugin-link"
                      href={editModal.pluginPermalinks[plugin.name]!}
                      target="_blank"
                      rel="noopener noreferrer"
                    >
                      Open ↗
                    </a>
                  {/if}
                </div>
                {#each plugin.inputs?.[editModal.kind] ?? [] as field}
                  {@const resolvedVal = editModal.pluginResolved[plugin.name]?.[field.key]}
                  <label class="plugin-field">
                    <span class="plugin-field-label">{field.label}</span>
                    <input
                      type={field.kind === 'url' ? 'url' : 'text'}
                      placeholder={field.placeholder ?? ''}
                      value={editModal.pluginInputs[plugin.name]?.[field.key] ?? ''}
                      oninput={(ev) => {
                        if (!editModal) return;
                        if (!editModal.pluginInputs[plugin.name]) editModal.pluginInputs[plugin.name] = {};
                        editModal.pluginInputs[plugin.name][field.key] = (ev.currentTarget as HTMLInputElement).value;
                      }}
                    />
                    {#if resolvedVal && !(editModal.pluginInputs[plugin.name]?.[field.key] ?? '').trim()}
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
          <button type="button" class="pill-btn" onclick={() => (editModal = null)}>Cancel</button>
          <button type="submit" class="pill-btn primary">Save</button>
        </div>
      </form>
    </div>
  {/if}

  <!-- Plugin Track Sync Preview Modal -->
  {#if pluginTrackSyncModal}
    <div
      class="modal-backdrop"
      onpointerdown={onBackdropPointerDown}
      onclick={(e) =>
        handleBackdropClick(
          e,
          () => (pluginTrackSyncModal = null),
          Boolean(pluginTrackSyncModal?.applying),
        )}
    >
      <div class="modal wide" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
        <div class="modal-header">
          <div>
            <h3>{pluginTrackSyncModal.actionLabel}</h3>
            <div class="modal-sub">
              External plugin: {pluginTrackSyncModal.pluginDisplayName}
              {#if pluginTrackSyncModal.preview?.permalink}
                · <a
                    class="plugin-link"
                    href={pluginTrackSyncModal.preview.permalink}
                    target="_blank"
                    rel="noopener noreferrer"
                  >View source ↗</a>
              {/if}
            </div>
          </div>
          <button
            type="button"
            class="circle-btn sm"
            aria-label="Close"
            disabled={pluginTrackSyncModal.applying}
            onclick={() => (pluginTrackSyncModal = null)}
          >
            <Icon name="close" size={15} />
          </button>
        </div>

        {#if pluginTrackSyncModal.loading}
          <p class="modal-desc">Fetching tracklist from {pluginTrackSyncModal.pluginDisplayName}…</p>
        {:else if pluginTrackSyncModal.error}
          <p class="modal-desc error-text">{pluginTrackSyncModal.error}</p>
        {:else if pluginTrackSyncModal.preview}
          {@const preview = pluginTrackSyncModal.preview}
          {@const matchedCount = preview.matches.filter((m) => m.matched).length}
          {#if preview.remote_track_count === 0}
            <p class="modal-desc">No matching tracklist was found on {pluginTrackSyncModal.pluginDisplayName}.</p>
          {:else}
            <p class="modal-desc">
              Matched <strong>{matchedCount}</strong> of <strong>{preview.matches.length}</strong> local tracks
              against {preview.remote_track_count} tracks from {pluginTrackSyncModal.pluginDisplayName}.
            </p>
            <div class="sync-match-list">
              {#each preview.matches as m (m.track_id)}
                <label class="sync-match-row" class:unmatched={!m.matched}>
                  <input
                    type="checkbox"
                    disabled={!m.matched || pluginTrackSyncModal.applying}
                    checked={pluginTrackSyncModal.selectedTrackIds.has(m.track_id)}
                    onchange={() => togglePluginSyncTrack(m.track_id)}
                  />
                  <div class="sync-match-body">
                    <div class="sync-match-line current">
                      <span class="sync-pos tabular">D{m.current_disc_number ?? '–'}·#{m.current_track_number ?? '–'}</span>
                      <span class="sync-title">{m.current_title}</span>
                    </div>
                    {#if m.matched}
                      <div class="sync-match-line proposed" class:changed={m.changed}>
                        <span class="sync-pos tabular">→ D{m.proposed_disc_number ?? '–'}·#{m.proposed_track_number ?? '–'}</span>
                        <span class="sync-title">{m.proposed_title}</span>
                      </div>
                    {:else}
                      <div class="sync-match-line unmatched-label">No match found</div>
                    {/if}
                  </div>
                  <div class="sync-match-right tabular">
                    {#if m.matched}
                      <span class="sync-score" class:unchanged={!m.changed}>
                        {m.changed ? `${Math.round(m.similarity * 100)}%` : 'Same'}
                      </span>
                    {:else}
                      <span class="sync-score unchanged">—</span>
                    {/if}
                  </div>
                </label>
              {/each}
            </div>
          {/if}
        {/if}

        <div class="modal-actions">
          <button
            type="button"
            class="pill-btn"
            disabled={pluginTrackSyncModal.applying}
            onclick={() => (pluginTrackSyncModal = null)}
          >
            Cancel
          </button>
          {#if pluginTrackSyncModal.preview && pluginTrackSyncModal.preview.remote_track_count > 0}
            <button
              type="button"
              class="pill-btn primary"
              disabled={pluginTrackSyncModal.applying || pluginTrackSyncModal.selectedTrackIds.size === 0}
              onclick={applyPluginTrackSync}
            >
              {pluginTrackSyncModal.applying
                ? 'Applying…'
                : `Apply (${pluginTrackSyncModal.selectedTrackIds.size})`}
            </button>
          {/if}
        </div>
      </div>
    </div>
  {/if}

  <!-- Bulk Mark as Disk # Modal -->
  {#if bulkEditModal}
    {@const discTrimmed = String(bulkEditModal.discNumber ?? '').trim()}
    <div
      class="modal-backdrop"
      onpointerdown={onBackdropPointerDown}
      onclick={(e) =>
        handleBackdropClick(
          e,
          () => (bulkEditModal = null),
          Boolean(discTrimmed || bulkEditModal?.saving),
        )}
    >
      <form class="modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()} onsubmit={submitBulkEdit}>
        <div class="modal-header">
          <h3>Mark as Disk # ({bulkEditModal.trackIds.length})</h3>
          <button
            type="button"
            class="circle-btn sm"
            aria-label="Close"
            disabled={bulkEditModal.saving}
            onclick={() => (bulkEditModal = null)}
          >
            <Icon name="close" size={15} />
          </button>
        </div>
        <p class="modal-desc">
          Move {bulkEditModal.trackIds.length} selected {bulkEditModal.trackIds.length === 1 ? 'track' : 'tracks'} to:
        </p>
        <input
          type="number"
          min="1"
          step="1"
          placeholder="Disk # (e.g. 1, 2)"
          required
          disabled={bulkEditModal.saving}
          bind:value={bulkEditModal.discNumber}
        />
        <div class="modal-actions">
          <button
            type="button"
            class="pill-btn"
            disabled={bulkEditModal.saving}
            onclick={() => (bulkEditModal = null)}
          >
            Cancel
          </button>
          <button
            type="submit"
            class="pill-btn primary"
            disabled={bulkEditModal.saving || !discTrimmed}
          >
            {bulkEditModal.saving ? 'Saving…' : 'Save'}
          </button>
        </div>
      </form>
    </div>
  {/if}

  <!-- Delete Confirmation Modal -->
  {#if deleteModal}
    {@const nameMatches = deleteModal.confirmInput.trim() === deleteModal.name.trim()}
    <div
      class="modal-backdrop"
      onpointerdown={onBackdropPointerDown}
      onclick={(e) =>
        handleBackdropClick(
          e,
          () => (deleteModal = null),
          Boolean(deleteModal?.confirmInput.trim() || deleteModal?.deleting),
        )}
    >
      <form class="modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()} onsubmit={submitDelete}>
        <div class="modal-header">
          <h3>Delete {deleteModal.kind}</h3>
          <button
            type="button"
            class="circle-btn sm"
            aria-label="Close"
            disabled={deleteModal.deleting}
            onclick={() => (deleteModal = null)}
          >
            <Icon name="close" size={15} />
          </button>
        </div>
        <p class="modal-desc">
          This will permanently delete <strong>{deleteModal.trackCount} {deleteModal.trackCount === 1 ? 'track' : 'tracks'}</strong> from disk.
          Enter <strong>{deleteModal.name}</strong> to confirm:
        </p>
        <input
          placeholder={deleteModal.name}
          autocomplete="off"
          disabled={deleteModal.deleting}
          bind:value={deleteModal.confirmInput}
        />
        <div class="modal-actions">
          <button
            type="button"
            class="pill-btn"
            disabled={deleteModal.deleting}
            onclick={() => (deleteModal = null)}
          >
            Cancel
          </button>
          <button
            type="submit"
            class="pill-btn danger"
            disabled={!nameMatches || deleteModal.deleting}
          >
            {deleteModal.deleting ? 'Deleting…' : 'Confirm'}
          </button>
        </div>
      </form>
    </div>
  {/if}

  <!-- Merge Confirmation Modal -->
  {#if mergeConfirmModal}
    <div
      class="modal-backdrop"
      onpointerdown={onBackdropPointerDown}
      onclick={(e) => handleBackdropClick(e, () => (mergeConfirmModal = null), Boolean(mergeConfirmModal?.merging))}
    >
      <div class="modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
        <div class="modal-header">
          <h3>Merge {mergeConfirmModal.entityType}</h3>
          <button
            type="button"
            class="circle-btn sm"
            aria-label="Close"
            disabled={mergeConfirmModal.merging}
            onclick={() => (mergeConfirmModal = null)}
          >
            <Icon name="close" size={15} />
          </button>
        </div>
        <p class="modal-desc">
          There is already {mergeConfirmModal.entityType} {mergeConfirmModal.targetName}, do you want to merge the contents?
        </p>
        <div class="modal-actions">
          <button
            type="button"
            class="pill-btn"
            disabled={mergeConfirmModal.merging}
            onclick={() => (mergeConfirmModal = null)}
          >
            Cancel
          </button>
          {#if mergeConfirmModal.entityType === 'album'}
            <button
              type="button"
              class="pill-btn"
              disabled={mergeConfirmModal.merging}
              onclick={keepAsSeparateVariant}
            >
              Keep as separate variants
            </button>
          {/if}
          <button
            type="button"
            class="pill-btn primary"
            disabled={mergeConfirmModal.merging}
            onclick={confirmMerge}
          >
            {mergeConfirmModal.merging ? 'Merging…' : 'Yes'}
          </button>
        </div>
      </div>
    </div>
  {/if}

  <!-- Modify Art Modal -->
  {#if artModal}
    {@const artPlugins = artCapablePlugins(artModal.kind)}
    <div
      class="modal-backdrop"
      onpointerdown={onBackdropPointerDown}
      onclick={(e) => handleBackdropClick(e, closeArtModal, isArtModalDirty())}
    >
      <form class="modal" onclick={(e) => e.stopPropagation()} onsubmit={saveArtModal}>
        <div class="modal-header">
          <h3>Modify Art</h3>
          <button type="button" class="circle-btn sm" aria-label="Close" onclick={closeArtModal}>
            <Icon name="close" size={15} />
          </button>
        </div>

        <div class="art-preview-box" class:circle={artModal.kind === 'artist'}>
          {#if artModal.previewUrl}
            <img
              src={artModal.previewUrl}
              alt="Art preview"
              onerror={() => {
                if (artModal) artModal.error = 'Could not load preview image.';
              }}
            />
          {:else}
            <div class="art-ph">
              <Icon name={artModal.kind === 'artist' ? 'artist' : 'music'} size={36} />
            </div>
          {/if}
        </div>

        {#if artModal.error}
          <div class="modal-error">{artModal.error}</div>
        {/if}

        <label class="art-option">
          <span class="plugin-field-label">Upload file</span>
          <input type="file" accept="image/*" onchange={onArtFilePicked} />
        </label>

        <label class="art-option">
          <span class="plugin-field-label">Paste image URL</span>
          <input
            type="url"
            placeholder="https://..."
            value={artModal.urlInput}
            oninput={(ev) => onArtUrlInput((ev.currentTarget as HTMLInputElement).value)}
          />
        </label>

        {#if artModal.kind !== 'artist'}
          <label class="art-option">
            <span class="plugin-field-label">Existing images (tags &amp; directory)</span>
            <select
              value={artModal.selectedCandidate}
              disabled={artModal.candidates.length === 0}
              onchange={(ev) => onArtCandidateSelected((ev.currentTarget as HTMLSelectElement).value)}
            >
              <option value="">
                {artModal.candidates.length ? 'Select an existing image...' : 'No embedded or folder images found'}
              </option>
              {#each artModal.candidates as c}
                <option value={c.id}>{c.label}</option>
              {/each}
            </select>
          </label>
        {/if}

        {#if uiConfig?.features.plugins && artPlugins.length > 0}
          <div class="art-option">
            <span class="plugin-field-label">Query plugin for art</span>
            <div class="art-plugin-row">
              <select bind:value={artModal.selectedPlugin}>
                {#each artPlugins as p}
                  <option value={p.name}>{p.display_name || p.name}</option>
                {/each}
              </select>
              <button
                type="button"
                class="pill-btn"
                disabled={artModal.queryingPlugin || !artModal.selectedPlugin}
                onclick={queryArtFromPlugin}
              >
                {artModal.queryingPlugin ? 'Querying...' : 'Query'}
              </button>
            </div>
          </div>
        {/if}

        <div class="modal-actions">
          <button type="button" class="pill-btn" onclick={closeArtModal}>Cancel</button>
          <button
            type="submit"
            class="pill-btn primary"
            disabled={!artModal.pendingSource || artModal.saving}
          >
            {artModal.saving ? 'Saving...' : 'Save'}
          </button>
        </div>
      </form>
    </div>
  {/if}

  <!-- Track Duplicates Modal -->
  {#if dupModal}
    <div
      class="modal-backdrop"
      onpointerdown={onBackdropPointerDown}
      onclick={(e) => handleBackdropClick(e, () => (dupModal = null), Boolean(dupModal?.busyKey))}
    >
      <div class="modal dup-modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
        <div class="modal-header">
          <h3>Duplicates — {dupModal.trackTitle}</h3>
          <button
            type="button"
            class="circle-btn sm"
            aria-label="Close"
            disabled={Boolean(dupModal.busyKey)}
            onclick={() => (dupModal = null)}
          >
            <Icon name="close" size={15} />
          </button>
        </div>

        {#if dupModal.loading}
          <p class="detail-sub">Loading duplicate copies…</p>
        {:else if !dupModal.groups.length}
          <p class="detail-sub">No duplicate groups found for this track.</p>
        {:else}
          {#each dupModal.groups as grp (grp.id)}
            {@const isCleared = grp.status === 'pruned' || grp.status === 'dismissed'}
            {@const activeCount = grp.members.filter((x) => !x.is_placeholder).length}
            <div class="dup-modal-group">
              <div class="dup-modal-group-head">
                <span class="dup-modal-group-title">
                  Group #{grp.id} · {isCleared ? `Cleared (${grp.status})` : `${(grp.similarity_score * 100).toFixed(0)}% match`}
                </span>
              </div>
              {#each grp.members as m (m.track_id)}
                {@const isThisPlaying = currentTrack?.id === m.track_id && isPlaying}
                {@const qualityDetail = m.bitrate_kbps
                  ? `${m.bitrate_kbps} kbps`
                  : m.sample_rate && m.bit_depth
                    ? `${(m.sample_rate / 1000).toFixed(1)}kHz/${m.bit_depth}b`
                    : '—'}
                <div class="dup-modal-row" class:placeholder={m.is_placeholder}>
                  <div class="art thumb">
                    {#if m.art_id}
                      <img src={artUrl(m.art_id, 'tiny')} alt="" loading="lazy" />
                    {:else}
                      <div class="art-ph"><Icon name="music" size={20} /></div>
                    {/if}
                  </div>
                  <button
                    type="button"
                    class="circle-btn sm dup-play-btn"
                    class:active={isThisPlaying}
                    aria-label={isThisPlaying ? `Pause ${m.title}` : `Play ${m.title}`}
                    title={isThisPlaying ? 'Pause' : 'Play'}
                    onclick={() => togglePreviewDuplicate(m)}
                  >
                    <Icon name={isThisPlaying ? 'pause' : 'play'} size={14} />
                  </button>
                  <div class="dup-member-info">
                    <div class="dup-member-title">
                      <strong>{m.title}</strong>
                      {#if m.is_placeholder}
                        <span class="dup-link-tag">Link</span>
                      {/if}
                    </div>
                    <div class="row-sub dup-member-path">
                      {#if m.artist_id != null}
                        <a
                          class="player-artist-link"
                          href={`/artists/${m.artist_id}`}
                          onclick={(e) => {
                            e.preventDefault();
                            e.stopPropagation();
                            dupModal = null;
                            navigate({ kind: 'artist', id: m.artist_id! });
                          }}
                        >{m.artist}</a>
                      {:else}
                        {m.artist}
                      {/if}
                      ·
                      {#if m.album_id != null}
                        <a
                          class="player-artist-link"
                          href={`/albums/${m.album_id}`}
                          onclick={(e) => {
                            e.preventDefault();
                            e.stopPropagation();
                            dupModal = null;
                            navigate({ kind: 'album', id: m.album_id! });
                          }}
                        >{m.album}</a>
                      {:else}
                        {m.album}
                      {/if}
                    </div>
                    <div class="row-sub tabular dup-member-path">
                      {m.codec.toUpperCase()} · {qualityDetail} · {formatDuration(m.duration_ms)} · Tier {m.quality_tier} · Meta {m.metadata_score}
                    </div>
                    <div class="row-sub dup-member-path">{m.media_folder_id}/{m.relative_path}</div>
                  </div>
                  <div class="dup-modal-action">
                    {#if m.is_placeholder}
                      {#if m.trash_exists}
                        <button
                          type="button"
                          class="pill-btn sm"
                          disabled={Boolean(dupModal.busyKey)}
                          onclick={() => dupModalRestore(grp.id, m.track_id)}
                        >
                          {dupModal.busyKey === `restore-${grp.id}-${m.track_id}` ? 'Restoring…' : 'Restore'}
                        </button>
                      {:else}
                        <button
                          type="button"
                          class="pill-btn sm"
                          disabled={Boolean(dupModal.busyKey)}
                          onclick={() => dupModalDuplicate(grp.id, m.track_id)}
                        >
                          {dupModal.busyKey === `dup-${grp.id}-${m.track_id}` ? 'Copying…' : 'Duplicate'}
                        </button>
                      {/if}
                    {:else if activeCount > 1}
                      <button
                        type="button"
                        class="pill-btn primary sm"
                        disabled={Boolean(dupModal.busyKey)}
                        onclick={() => dupModalKeep(grp.id, m.track_id)}
                      >
                        {dupModal.busyKey === `keep-${grp.id}-${m.track_id}` ? 'Saving…' : 'Keep'}
                      </button>
                    {:else}
                      <span class="dup-status-badge keep">Active</span>
                    {/if}
                  </div>
                </div>
              {/each}
            </div>
          {/each}
        {/if}

        <div class="modal-actions">
          <button
            type="button"
            class="pill-btn"
            disabled={Boolean(dupModal.busyKey)}
            onclick={() => (dupModal = null)}
          >Close</button>
        </div>
      </div>
    </div>
  {/if}

  <!-- Edit Disc Name Modal -->
  {#if discModal}
    <div
      class="modal-backdrop"
      onpointerdown={onBackdropPointerDown}
      onclick={(e) =>
        handleBackdropClick(
          e,
          () => (discModal = null),
          Boolean(discModal && (discModal.saving || discModal.subtitle !== discModal.initialSubtitle)),
        )}
    >
      <form class="modal" onclick={(e) => e.stopPropagation()} onsubmit={submitDiscEdit}>
        <div class="modal-header">
          <h3>Disc {discModal.disc}</h3>
          <button type="button" class="circle-btn sm" aria-label="Close" onclick={() => (discModal = null)}>
            <Icon name="close" size={15} />
          </button>
        </div>
        <input
          placeholder="Disc name (e.g. Music for Loving)"
          bind:value={discModal.subtitle}
        />
        <div class="modal-actions">
          <button type="button" class="pill-btn" onclick={() => (discModal = null)}>Cancel</button>
          <button type="submit" class="pill-btn primary" disabled={discModal.saving}>
            {discModal.saving ? 'Saving...' : 'Save'}
          </button>
        </div>
      </form>
    </div>
  {/if}

  <!-- Re-scan Encoding Modal -->
  {#if encodingModal}
    <div
      class="modal-backdrop"
      onpointerdown={onBackdropPointerDown}
      onclick={(e) => handleBackdropClick(e, () => (encodingModal = null))}
    >
      <form class="modal" onclick={(e) => e.stopPropagation()} onsubmit={submitEncoding}>
        <div class="modal-header">
          <h3>Re-scan Tag Encoding</h3>
          <button type="button" class="circle-btn sm" aria-label="Close" onclick={() => (encodingModal = null)}>
            <Icon name="close" size={15} />
          </button>
        </div>
        <select bind:value={encodingModal.encoding}>
          <option value="koi8-r">KOI8-R (Cyrillic)</option>
          <option value="windows-1251">Windows-1251 (Cyrillic)</option>
          <option value="shift_jis">Shift-JIS (Japanese)</option>
          <option value="gbk">GBK (Chinese)</option>
          <option value="iso-8859-2">ISO-8859-2 (Central European)</option>
        </select>
        <div class="modal-actions">
          <button type="button" class="pill-btn" onclick={() => (encodingModal = null)}>Cancel</button>
          <button type="submit" class="pill-btn primary">Re-scan</button>
        </div>
      </form>
    </div>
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
    padding: 4px 10px 6px;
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
    font-weight: 300;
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
    font-weight: 300;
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
    gap: 18px;
    align-items: center;
    margin-bottom: 18px;
    flex-wrap: wrap;
  }
  @media (max-width: 640px) {
    .detail-header {
      flex-direction: column;
      align-items: center;
      text-align: center;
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
  }
  .detail-info h1 {
    margin: 0 0 4px;
    font-size: 1.7rem;
  }
  .detail-sub {
    margin: 0 0 12px;
    color: var(--text-secondary);
    font-weight: 300;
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
  .player-progress-bg {
    position: absolute;
    left: 0;
    top: 0;
    bottom: 0;
    background: var(--accent-soft);
    pointer-events: none;
    z-index: 0;
    transition: width 120ms linear;
  }
  .player-bar.seeking .player-progress-bg {
    transition: none;
  }
  .player-info,
  .player-controls,
  .player-extra {
    position: relative;
    z-index: 1;
  }
  .player-info {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }
  .player-title-row {
    display: flex;
    align-items: baseline;
    gap: 10px;
    min-width: 0;
  }
  .player-title {
    font-size: 1rem;
    font-weight: 700;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  .player-timer {
    font-size: 0.78rem;
    font-weight: 500;
    color: var(--text-secondary);
    white-space: nowrap;
    flex-shrink: 0;
  }
  .player-controls {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
  }
  .player-extra {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    justify-content: center;
    gap: 5px;
  }
  .player-vol-wrap {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--text-secondary);
  }
  .player-vol {
    width: 84px;
    height: 4px;
    margin: 0;
    accent-color: var(--accent);
    cursor: pointer;
  }
  .player-extra-btns {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  @media (max-width: 680px) {
    .player-bar {
      grid-template-columns: minmax(0, 1fr) auto;
    }
    .player-extra {
      display: none;
    }
  }
  .menu-anchor {
    position: relative;
  }
  .popover {
    position: absolute;
    right: 0;
    top: 46px;
    min-width: 200px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 14px;
    box-shadow: var(--shadow-soft);
    padding: 6px;
    z-index: 40;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .popover.up {
    top: auto;
    bottom: 46px;
  }
  .popover.floating {
    position: fixed;
    right: auto;
  }
  .popover button {
    display: flex;
    align-items: center;
    gap: 8px;
    background: none;
    border: none;
    text-align: left;
    padding: 8px 10px;
    border-radius: 8px;
    cursor: pointer;
  }
  .popover button:hover, .popover button.active {
    background: var(--bg-hover);
  }
  .popover button.danger {
    color: var(--danger);
  }
  .popover button.ext-menu-item {
    justify-content: flex-start;
  }
  .ext-menu-label {
    flex: 1;
    min-width: 0;
  }
  .ext-badge {
    font-size: 0.68rem;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 9999px;
    background: var(--bg-surface-alt);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    margin-left: 4px;
    flex-shrink: 0;
  }
  .modal.wide {
    width: min(680px, 94vw);
    max-width: 680px;
  }
  .modal-sub {
    font-size: 0.78rem;
    color: var(--text-secondary);
    margin-top: 2px;
  }
  .error-text {
    color: var(--danger);
  }
  .sync-match-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-height: 52vh;
    overflow-y: auto;
    padding-right: 2px;
  }
  .sync-match-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface-alt);
    cursor: pointer;
  }
  .sync-match-row input[type='checkbox'] {
    width: 18px;
    height: 18px;
    flex: 0 0 18px;
    margin: 0;
    accent-color: var(--accent);
    cursor: pointer;
  }
  .sync-match-row.unmatched {
    opacity: 0.6;
    cursor: default;
  }
  .sync-match-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .sync-match-line {
    display: flex;
    align-items: baseline;
    gap: 6px;
    font-size: 0.84rem;
    min-width: 0;
  }
  .sync-match-line.current {
    color: var(--text-secondary);
  }
  .sync-match-line.proposed.changed {
    color: var(--text-primary);
    font-weight: 600;
  }
  .sync-match-line.unmatched-label {
    font-size: 0.78rem;
    color: var(--text-secondary);
    font-style: italic;
  }
  .sync-pos {
    font-size: 0.76rem;
    color: var(--text-secondary);
    flex-shrink: 0;
  }
  .sync-title {
    overflow-wrap: anywhere;
  }
  .sync-match-right {
    flex-shrink: 0;
  }
  .sync-score {
    font-size: 0.74rem;
    font-weight: 600;
    padding: 2px 7px;
    border-radius: 9999px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .sync-score.unchanged {
    background: transparent;
    color: var(--text-secondary);
  }
  .popover hr {
    border: none;
    border-top: 1px solid var(--border-subtle);
    margin: 4px 0;
  }
  .popover-label {
    font-size: 0.75rem;
    color: var(--text-secondary);
    padding: 4px 10px;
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
  .modal-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(24, 21, 18, 0.58);
    backdrop-filter: blur(4px);
    -webkit-backdrop-filter: blur(4px);
    overscroll-behavior: contain;
    touch-action: none;
    z-index: 50;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 16px 16px 88px;
  }
  .modal, .drawer {
    width: 100%;
    max-width: 420px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 18px;
    padding: 16px 18px 18px;
    box-shadow: var(--shadow-soft);
    display: flex;
    flex-direction: column;
    gap: 10px;
    max-height: 80vh;
    overflow-y: auto;
    overscroll-behavior: contain;
    touch-action: pan-y;
    box-sizing: border-box;
  }
  .modal-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 2px;
  }
  .modal-header h3 {
    margin: 0;
    font-size: 1.05rem;
    font-weight: 700;
  }
  .playlist-picker-list,
  .modal-form {
    display: flex;
    flex-direction: column;
    gap: 10px;
    width: 100%;
  }
  .modal-sep {
    border: none;
    border-top: 1px solid var(--border-subtle);
    margin: 2px 0;
    width: 100%;
  }
  .modal input:not([type='checkbox']):not([type='radio']), .modal select {
    width: 100%;
    box-sizing: border-box;
    padding: 9px 12px;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-canvas);
  }
  .modal select {
    padding-right: 34px;
    background-position: right 10px center;
  }
  .modal-row {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }
  .extra-artists-field {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .extra-artists-label {
    font-size: 0.78rem;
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
  .modal-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 6px;
  }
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
  .art-option {
    display: flex;
    flex-direction: column;
    gap: 4px;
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
  .modal-error {
    font-size: 0.8rem;
    color: #dc2626;
    text-align: center;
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
  .plugin-link {
    font-size: 0.75rem;
    font-weight: 500;
    color: var(--accent);
    text-decoration: none;
  }
  .plugin-link:hover {
    text-decoration: underline;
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
  .dup-modal {
    max-width: 680px;
  }
  .dup-modal-group {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .dup-modal-group-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .dup-modal-group-title {
    font-size: 0.82rem;
    font-weight: 600;
    color: var(--text-secondary);
    text-transform: uppercase;
    letter-spacing: 0.03em;
  }
  .dup-modal-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    border-radius: 12px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-canvas);
  }
  .dup-modal-row.placeholder {
    opacity: 0.85;
  }
  .dup-link-tag {
    display: inline-block;
    margin-left: 6px;
    font-size: 0.7rem;
    font-weight: 600;
    text-transform: uppercase;
    padding: 1px 6px;
    border-radius: 9999px;
    background: var(--bg-surface-alt);
    color: var(--text-secondary);
    vertical-align: middle;
  }
  .dup-modal-action {
    flex-shrink: 0;
  }
  .pill-btn.sm {
    padding: 5px 12px;
    font-size: 0.82rem;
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

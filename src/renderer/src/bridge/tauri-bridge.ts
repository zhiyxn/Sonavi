import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type {
  ApplicationInfo,
  NativePlayerApi,
  NativePlayerSnapshot,
  SonaviApi,
  UpdateCheckResult
} from '../../../shared/application'
import type {
  ConnectionSuccessResult,
  ConnectionTestInput,
  ConnectionTestResult,
  SavedConnectionProfile
} from '../../../shared/connection'
import type {
  CoverCacheInfo,
  DesktopCommand,
  DesktopPlaybackStatus,
  DesktopPreferences,
  RefreshQueuePlaybackRequest,
  RestoredPausedQueue,
  SavePausedQueueRequest
} from '../../../shared/desktop'
import type {
  AlbumDetail,
  AlbumPage,
  AlbumPageRequest,
  ArtistDetail,
  ArtistLibrary,
  CancelSearchRequest,
  CreatePlaylistRequest,
  DeletePlaylistRequest,
  LibraryResult,
  MutationSuccess,
  PlaylistDetail,
  PlaylistSummary,
  SearchRequest,
  SearchResultPage,
  SetStarredRequest,
  StarredLibrary,
  TrackSummary,
  UpdatePlaylistRequest
} from '../../../shared/library'
import type {
  ExportDiagnosticsResult,
  NetworkDiagnosticEntry,
  NetworkSettings,
  NetworkSettingsUpdateResult,
  PlaybackBufferDiagnosticRequest,
  TranscodeSeekRequest,
  TranscodeSeekResult
} from '../../../shared/network'
import type {
  LyricsPayload,
  LyricsRequest,
  PlaybackReportRequest,
  PlaybackReportSuccess,
  PlaybackResult
} from '../../../shared/playback'

const DESKTOP_COMMANDS = new Set<DesktopCommand>([
  'toggle-playback',
  'next',
  'previous',
  'pause-for-system',
  'network-resumed',
  'prepare-to-quit'
])

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
}

function createTauriNativePlayer(): NativePlayerApi {
  const api: NativePlayerApi = {
    getSnapshot: () => invoke<NativePlayerSnapshot>('player_get_snapshot'),
    onSnapshot: (listener: (snapshot: NativePlayerSnapshot) => void) => {
      let disposed = false
      let unlisten: (() => void) | null = null
      void listen<NativePlayerSnapshot>('sonavi://player-snapshot', (event) => {
        if (!disposed) listener(event.payload)
      }).then((fn) => {
        if (disposed) fn()
        else unlisten = fn
      })
      return () => {
        disposed = true
        unlisten?.()
        unlisten = null
      }
    },
    replaceQueue: (request) => invoke<NativePlayerSnapshot>('player_replace_queue', { request }),
    restoreQueue: (request) => invoke<NativePlayerSnapshot>('player_restore_queue', { request }),
    appendToQueue: (request) => invoke<NativePlayerSnapshot>('player_append_to_queue', { request }),
    playEntry: (queueEntryId: string) =>
      invoke<NativePlayerSnapshot>('player_play_entry', { queueEntryId }),
    next: () => invoke<NativePlayerSnapshot>('player_next'),
    previous: () => invoke<NativePlayerSnapshot>('player_previous'),
    removeEntry: (queueEntryId: string) =>
      invoke<NativePlayerSnapshot>('player_remove_entry', { queueEntryId }),
    moveEntry: (queueEntryId: string, targetIndex: number) =>
      invoke<NativePlayerSnapshot>('player_move_entry', {
        request: { queueEntryId, targetIndex }
      }),
    clearQueue: () => invoke<NativePlayerSnapshot>('player_clear_queue'),
    toggle: () => invoke<NativePlayerSnapshot>('player_toggle'),
    pause: () => invoke<NativePlayerSnapshot>('player_pause'),
    seek: (seconds: number) => invoke<NativePlayerSnapshot>('player_seek', { seconds }),
    retry: () => invoke<NativePlayerSnapshot>('player_retry'),
    setVolume: (volume: number) => invoke<NativePlayerSnapshot>('player_set_volume', { volume }),
    toggleOrder: () => invoke<NativePlayerSnapshot>('player_toggle_order'),
    cycleRepeat: () => invoke<NativePlayerSnapshot>('player_cycle_repeat'),
    refreshQueueTracks: (tracks: TrackSummary[]) =>
      invoke<boolean>('player_refresh_queue_tracks', { tracks })
  }
  return Object.freeze(api)
}

export function createTauriSonaviApi(): SonaviApi {
  return Object.freeze({
    application: Object.freeze({
      getInfo: () => invoke<ApplicationInfo>('get_application_info'),
      openProjectHomepage: () => invoke<boolean>('open_project_homepage'),
      checkForUpdates: () => invoke<UpdateCheckResult>('check_for_updates'),
      openReleasesPage: () => invoke<boolean>('open_releases_page'),
      openUpdateDownload: () => invoke<boolean>('open_update_download')
    }),
    connection: Object.freeze({
      test: (input: ConnectionTestInput) =>
        invoke<ConnectionTestResult>('connection_test', { input }),
      restore: () => invoke<ConnectionSuccessResult | null>('connection_restore'),
      listSaved: () => invoke<SavedConnectionProfile[]>('connection_list_saved'),
      connectSaved: (profileId: string) =>
        invoke<ConnectionTestResult>('connection_connect_saved', { profileId }),
      deleteSaved: (profileId: string) =>
        invoke<boolean>('connection_delete_saved', { profileId }),
      disconnect: (sessionId: string) => invoke<boolean>('connection_disconnect', { sessionId }),
      forget: (sessionId: string) => invoke<boolean>('connection_forget', { sessionId })
    }),
    library: Object.freeze({
      listAlbums: (request: AlbumPageRequest) =>
        invoke<LibraryResult<AlbumPage>>('library_list_albums', { request }),
      getAlbum: (sessionId: string, albumId: string) =>
        invoke<LibraryResult<AlbumDetail>>('library_get_album', { sessionId, albumId }),
      listArtists: (sessionId: string) =>
        invoke<LibraryResult<ArtistLibrary>>('library_list_artists', { sessionId }),
      getArtist: (sessionId: string, artistId: string) =>
        invoke<LibraryResult<ArtistDetail>>('library_get_artist', { sessionId, artistId }),
      search: (request: SearchRequest) =>
        invoke<LibraryResult<SearchResultPage>>('library_search', { request }),
      cancelSearch: (request: CancelSearchRequest) =>
        invoke<boolean>('library_cancel_search', { request }),
      listStarred: (sessionId: string) =>
        invoke<LibraryResult<StarredLibrary>>('library_list_starred', { sessionId }),
      setStarred: (request: SetStarredRequest) =>
        invoke<LibraryResult<MutationSuccess>>('library_set_starred', { request }),
      listPlaylists: (sessionId: string) =>
        invoke<LibraryResult<PlaylistSummary[]>>('library_list_playlists', { sessionId }),
      getPlaylist: (sessionId: string, playlistId: string) =>
        invoke<LibraryResult<PlaylistDetail>>('library_get_playlist', { sessionId, playlistId }),
      createPlaylist: (request: CreatePlaylistRequest) =>
        invoke<LibraryResult<MutationSuccess>>('library_create_playlist', { request }),
      updatePlaylist: (request: UpdatePlaylistRequest) =>
        invoke<LibraryResult<MutationSuccess>>('library_update_playlist', { request }),
      deletePlaylist: (request: DeletePlaylistRequest) =>
        invoke<LibraryResult<MutationSuccess>>('library_delete_playlist', { request })
    }),
    playback: Object.freeze({
      getLyrics: (request: LyricsRequest) =>
        invoke<PlaybackResult<LyricsPayload>>('playback_get_lyrics', { request }),
      report: (request: PlaybackReportRequest) =>
        invoke<PlaybackResult<PlaybackReportSuccess>>('playback_report', { request })
    }),
    network: Object.freeze({
      getSettings: () => invoke<NetworkSettings>('network_get_settings'),
      updateSettings: (settings: NetworkSettings) =>
        invoke<NetworkSettingsUpdateResult>('network_update_settings', { settings }),
      listDiagnostics: () => invoke<NetworkDiagnosticEntry[]>('network_list_diagnostics'),
      exportDiagnostics: () => invoke<ExportDiagnosticsResult>('network_export_diagnostics'),
      reportPlaybackBuffer: (request: PlaybackBufferDiagnosticRequest) =>
        invoke<void>('network_report_playback_buffer', { request }),
      createTranscodeSeek: (request: TranscodeSeekRequest) =>
        invoke<TranscodeSeekResult>('network_create_transcode_seek', { request })
    }),
    desktop: Object.freeze({
      getPreferences: () => invoke<DesktopPreferences>('desktop_get_preferences'),
      updatePreferences: (preferences: DesktopPreferences) =>
        invoke<DesktopPreferences>('desktop_update_preferences', { preferences }),
      updatePlaybackStatus: (status: DesktopPlaybackStatus) =>
        invoke<boolean>('desktop_update_playback_status', { status }),
      onCommand: (listener: (command: DesktopCommand) => void) => {
        let disposed = false
        let unlisten: (() => void) | null = null
        void listen<string>('sonavi://desktop-command', (event) => {
          if (!disposed && DESKTOP_COMMANDS.has(event.payload as DesktopCommand)) {
            listener(event.payload as DesktopCommand)
          }
        }).then((fn) => {
          if (disposed) fn()
          else unlisten = fn
        })
        return () => {
          disposed = true
          unlisten?.()
          unlisten = null
        }
      },
      savePausedQueue: (request: SavePausedQueueRequest) =>
        invoke<boolean>('desktop_save_paused_queue', { request }),
      restorePausedQueue: (sessionId: string) =>
        invoke<RestoredPausedQueue | null>('desktop_restore_paused_queue', { sessionId }),
      refreshQueuePlayback: (request: RefreshQueuePlaybackRequest) =>
        invoke<TrackSummary[] | null>('desktop_refresh_queue_playback', { request }),
      clearPausedQueue: () => invoke<boolean>('desktop_clear_paused_queue'),
      completeQuitPreparation: () => invoke<boolean>('desktop_complete_quit_preparation'),
      restartApplication: () => invoke<boolean>('desktop_restart_application'),
      getCoverCacheInfo: (sessionId: string) =>
        invoke<CoverCacheInfo>('desktop_get_cover_cache_info', { sessionId }),
      clearCoverCache: (sessionId: string) =>
        invoke<CoverCacheInfo>('desktop_clear_cover_cache', { sessionId })
    }),
    nativePlayer: createTauriNativePlayer()
  })
}

export function installTauriBridgeIfNeeded(): void {
  if (isTauriRuntime() && !('sonavi' in window)) {
    Object.defineProperty(window, 'sonavi', {
      value: createTauriSonaviApi(),
      writable: false,
      configurable: false
    })
  }
}

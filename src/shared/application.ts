import type { ConnectionApi } from './connection'
import type { LibraryApi, TrackSummary } from './library'
import type { PlaybackApi } from './playback'
import type { NetworkApi } from './network'
import type { DesktopApi } from './desktop'

export interface NativePlaybackScope {
  sessionId: string
  serverId: string
  accountId: string
}

export interface NativeQueueEntry {
  queueEntryId: string
  trackId: string
  scope: NativePlaybackScope
  track: TrackSummary
}

export type NativeAudioEngineState =
  | 'idle'
  | 'loading'
  | 'playing'
  | 'paused'
  | 'buffering'
  | 'seeking'
  | 'ended'
  | 'error'

export interface NativePlayerSnapshot {
  state: NativeAudioEngineState
  currentTime: number
  duration: number
  volume: number
  errorMessage: string
  generationId: number
  queue: NativeQueueEntry[]
  currentEntryId: string | null
  playbackOrder: 'sequential' | 'shuffle'
  repeatMode: 'off' | 'all' | 'one'
  playbackHistory: string[]
  canGoNext: boolean
  scrobbleError: string
}

export interface NativePlayerApi {
  getSnapshot: () => Promise<NativePlayerSnapshot>
  onSnapshot: (listener: (snapshot: NativePlayerSnapshot) => void) => () => void
  replaceQueue: (request: {
    tracks: TrackSummary[]
    startIndex: number
    scope: NativePlaybackScope
    autoplay?: boolean
  }) => Promise<NativePlayerSnapshot | void>
  restoreQueue: (request: {
    tracks: TrackSummary[]
    startIndex: number
    scope: NativePlaybackScope
    playbackOrder: 'sequential' | 'shuffle'
    repeatMode: 'off' | 'all' | 'one'
  }) => Promise<NativePlayerSnapshot | void>
  appendToQueue: (request: {
    tracks: TrackSummary[]
    scope: NativePlaybackScope
  }) => Promise<NativePlayerSnapshot | void>
  playEntry: (queueEntryId: string) => Promise<NativePlayerSnapshot | void>
  next: () => Promise<NativePlayerSnapshot | void>
  previous: () => Promise<NativePlayerSnapshot | void>
  removeEntry: (queueEntryId: string) => Promise<NativePlayerSnapshot | void>
  moveEntry: (queueEntryId: string, targetIndex: number) => Promise<NativePlayerSnapshot | void>
  clearQueue: () => Promise<NativePlayerSnapshot | void>
  toggle: () => Promise<NativePlayerSnapshot | void>
  pause: () => Promise<NativePlayerSnapshot | void>
  seek: (seconds: number) => Promise<NativePlayerSnapshot | void>
  retry: () => Promise<NativePlayerSnapshot | void>
  setVolume: (volume: number) => Promise<NativePlayerSnapshot | void>
  toggleOrder: () => Promise<NativePlayerSnapshot | void>
  cycleRepeat: () => Promise<NativePlayerSnapshot | void>
  refreshQueueTracks: (tracks: TrackSummary[]) => Promise<boolean>
}

export const APPLICATION_INFO_CHANNEL = 'sonavi:application:get-info' as const
export const OPEN_PROJECT_HOMEPAGE_CHANNEL = 'sonavi:application:open-project-homepage' as const
export const CHECK_FOR_UPDATES_CHANNEL = 'sonavi:application:check-for-updates' as const
export const OPEN_RELEASES_PAGE_CHANNEL = 'sonavi:application:open-releases-page' as const
export const OPEN_UPDATE_DOWNLOAD_CHANNEL = 'sonavi:application:open-update-download' as const

export type UpdateCheckResult =
  | { status: 'available'; version: string; downloadAvailable: boolean }
  | { status: 'up-to-date' }

export type SupportedPlatform = 'windows' | 'macos' | 'unsupported'

export interface ApplicationInfo {
  name: 'Sonavi'
  version: string
  platform: SupportedPlatform
  platformLabel: string
  shortcutModifier: 'Ctrl' | 'Cmd'
  closeBehavior: 'hide-window' | 'quit'
  canHideToBackground: boolean
}

export interface SonaviApi {
  application: {
    getInfo: () => Promise<ApplicationInfo>
    openProjectHomepage: () => Promise<boolean>
    checkForUpdates: () => Promise<UpdateCheckResult>
    openReleasesPage: () => Promise<boolean>
    openUpdateDownload: () => Promise<boolean>
  }
  connection: ConnectionApi
  library: LibraryApi
  playback: PlaybackApi
  network: NetworkApi
  desktop: DesktopApi
  nativePlayer?: NativePlayerApi
}

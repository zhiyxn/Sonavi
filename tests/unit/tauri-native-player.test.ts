import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { NativePlayerApi, NativePlayerSnapshot } from '../../src/shared/application'
import type { TrackSummary } from '../../src/shared/library'
import { usePlayerStore } from '../../src/renderer/src/stores/player'

function makeTrack(id: string): TrackSummary {
  return {
    id,
    title: `Track ${id}`,
    artist: 'Artist',
    album: 'Album',
    duration: 210,
    contentType: 'audio/flac',
    streamUrl: `sonavi-media://media/token_${id}`,
    playback: {
      streamMode: 'original',
      seekMode: 'native',
      reason: 'original'
    },
    starred: false
  }
}

describe('usePlayerStore with Tauri nativePlayer backend', () => {
  const originalSonavi = window.sonavi

  beforeEach(() => {
    setActivePinia(createPinia())
  })

  afterEach(() => {
    Object.defineProperty(window, 'sonavi', {
      value: originalSonavi,
      configurable: true,
      writable: true
    })
  })

  it('hydrates active playback state from Rust backend and delegates commands without HTMLAudioElement', async () => {
    const track = makeTrack('t1')
    const hydratedSnapshot: NativePlayerSnapshot = {
      state: 'playing',
      currentTime: 42.5,
      duration: 210,
      volume: 0.75,
      errorMessage: '',
      generationId: 3,
      queue: [
        {
          queueEntryId: 'qe-1',
          trackId: 't1',
          scope: { sessionId: 'sess-1', serverId: 'https://srv', accountId: 'acc-1' },
          track
        }
      ],
      currentEntryId: 'qe-1',
      playbackOrder: 'sequential',
      repeatMode: 'all',
      canGoNext: true,
      playbackHistory: ['qe-1'],
      scrobbleError: ''
    }

    const listenerHolder: { fn: ((snapshot: NativePlayerSnapshot) => void) | null } = { fn: null }
    const nativePlayer: NativePlayerApi = {
      getSnapshot: vi.fn().mockResolvedValue(hydratedSnapshot),
      onSnapshot: vi.fn((listener) => {
        listenerHolder.fn = listener
        return () => {
          listenerHolder.fn = null
        }
      }),
      replaceQueue: vi.fn().mockResolvedValue(undefined),
      restoreQueue: vi.fn().mockResolvedValue(undefined),
      appendToQueue: vi.fn().mockResolvedValue(undefined),
      playEntry: vi.fn().mockResolvedValue(undefined),
      next: vi.fn().mockResolvedValue(undefined),
      previous: vi.fn().mockResolvedValue(undefined),
      removeEntry: vi.fn().mockResolvedValue(undefined),
      moveEntry: vi.fn().mockResolvedValue(undefined),
      clearQueue: vi.fn().mockResolvedValue(undefined),
      toggle: vi.fn().mockResolvedValue(undefined),
      pause: vi.fn().mockResolvedValue(undefined),
      seek: vi.fn().mockResolvedValue(undefined),
      retry: vi.fn().mockResolvedValue(undefined),
      setVolume: vi.fn().mockResolvedValue(undefined),
      toggleOrder: vi.fn().mockResolvedValue(undefined),
      cycleRepeat: vi.fn().mockResolvedValue(undefined),
      refreshQueueTracks: vi.fn().mockResolvedValue(true)
    }

    Object.defineProperty(window, 'sonavi', {
      value: { nativePlayer },
      configurable: true,
      writable: true
    })

    const store = usePlayerStore()
    await store.hydrated

    expect(store.state).toBe('playing')
    expect(store.currentTime).toBe(42.5)
    expect(store.volume).toBe(0.75)
    expect(store.track?.id).toBe('t1')
    expect(store.repeatMode).toBe('all')

    listenerHolder.fn?.({
      ...hydratedSnapshot,
      playbackOrder: 'shuffle',
      queue: [
        ...hydratedSnapshot.queue,
        { ...hydratedSnapshot.queue[0]!, queueEntryId: 'qe-2', trackId: 't2', track: makeTrack('t2') }
      ]
    })
    expect(store.canGoNext).toBe(true)
    listenerHolder.fn?.({ ...hydratedSnapshot, generationId: 2, state: 'idle', canGoNext: false })
    expect(store.state).toBe('playing')
    expect(store.canGoNext).toBe(true)

    store.toggle()
    await store.seek(90)
    store.setVolume(0.5)
    await store.next()

    expect(nativePlayer.toggle).toHaveBeenCalledTimes(1)
    expect(nativePlayer.seek).toHaveBeenCalledWith(90)
    expect(nativePlayer.setVolume).toHaveBeenCalledWith(0.5)
    expect(nativePlayer.next).toHaveBeenCalledTimes(1)

    listenerHolder.fn?.({
      ...hydratedSnapshot,
      state: 'paused',
      currentTime: 90,
      scrobbleError: '播放记录暂时未同步；音乐播放不受影响。'
    })

    expect(store.state).toBe('paused')
    expect(store.currentTime).toBe(90)
    expect(store.scrobbleError).toBe('播放记录暂时未同步；音乐播放不受影响。')
  })

  it('keeps volume optimistic during rapid dragging, coalesces IPC calls, and ignores stale snapshots', async () => {
    const track = makeTrack('t1')
    const baseSnapshot: NativePlayerSnapshot = {
      state: 'playing',
      currentTime: 10,
      duration: 210,
      volume: 0.75,
      errorMessage: '',
      generationId: 1,
      queue: [
        {
          queueEntryId: 'qe-1',
          trackId: 't1',
          scope: { sessionId: 'sess-1', serverId: 'https://srv', accountId: 'acc-1' },
          track
        }
      ],
      currentEntryId: 'qe-1',
      playbackOrder: 'sequential',
      repeatMode: 'off',
      canGoNext: false,
      playbackHistory: ['qe-1'],
      scrobbleError: ''
    }

    const listenerHolder: { fn: ((snapshot: NativePlayerSnapshot) => void) | null } = { fn: null }
    const pendingResolvers: Array<(snapshot: NativePlayerSnapshot) => void> = []
    const setVolumeMock = vi.fn((vol: number) => {
      void vol
      return new Promise<NativePlayerSnapshot>((resolve) => {
        pendingResolvers.push(resolve)
      })
    })
    const nativePlayer: NativePlayerApi = {
      getSnapshot: vi.fn().mockResolvedValue(baseSnapshot),
      onSnapshot: vi.fn((listener) => {
        listenerHolder.fn = listener
        return () => {
          listenerHolder.fn = null
        }
      }),
      replaceQueue: vi.fn().mockResolvedValue(undefined),
      restoreQueue: vi.fn().mockResolvedValue(undefined),
      appendToQueue: vi.fn().mockResolvedValue(undefined),
      playEntry: vi.fn().mockResolvedValue(undefined),
      next: vi.fn().mockResolvedValue(undefined),
      previous: vi.fn().mockResolvedValue(undefined),
      removeEntry: vi.fn().mockResolvedValue(undefined),
      moveEntry: vi.fn().mockResolvedValue(undefined),
      clearQueue: vi.fn().mockResolvedValue(undefined),
      toggle: vi.fn().mockResolvedValue(undefined),
      pause: vi.fn().mockResolvedValue(undefined),
      seek: vi.fn().mockResolvedValue(undefined),
      retry: vi.fn().mockResolvedValue(undefined),
      setVolume: setVolumeMock,
      toggleOrder: vi.fn().mockResolvedValue(undefined),
      cycleRepeat: vi.fn().mockResolvedValue(undefined),
      refreshQueueTracks: vi.fn().mockResolvedValue(true)
    }

    Object.defineProperty(window, 'sonavi', {
      value: { nativePlayer },
      configurable: true,
      writable: true
    })

    const store = usePlayerStore()
    await store.hydrated
    expect(store.volume).toBe(0.75)

    // Rapid drag sequence while first IPC is still in flight
    store.setVolume(0.2)
    expect(store.volume).toBe(0.2)
    expect(setVolumeMock).toHaveBeenCalledTimes(1)
    expect(setVolumeMock).toHaveBeenLastCalledWith(0.2)

    // Stale playback tick arrives mid-drag; time updates but volume must not bounce back
    listenerHolder.fn?.({ ...baseSnapshot, currentTime: 11, volume: 0.75 })
    expect(store.currentTime).toBe(11)
    expect(store.volume).toBe(0.2)

    // Subsequent drag moves coalesce while first call is in flight
    store.setVolume(0.4)
    store.setVolume(0.6)
    store.setVolume(0.8)
    expect(store.volume).toBe(0.8)
    expect(setVolumeMock).toHaveBeenCalledTimes(1)

    // Resolving the first IPC (0.2) must NOT snap volume back and must flush the latest target (0.8)
    pendingResolvers.shift()?.({ ...baseSnapshot, currentTime: 11.5, volume: 0.2 })
    await Promise.resolve()
    await Promise.resolve()

    expect(store.volume).toBe(0.8)
    expect(setVolumeMock).toHaveBeenCalledTimes(2)
    expect(setVolumeMock).toHaveBeenLastCalledWith(0.8)

    // Resolve final IPC (0.8)
    pendingResolvers.shift()?.({ ...baseSnapshot, currentTime: 12, volume: 0.8 })
    await Promise.resolve()
    await Promise.resolve()
    expect(store.volume).toBe(0.8)

    // Late-arriving event from earlier 0.2 call must still not pull volume backwards
    listenerHolder.fn?.({ ...baseSnapshot, currentTime: 12.2, volume: 0.2 })
    expect(store.currentTime).toBe(12.2)
    expect(store.volume).toBe(0.8)
  })

  it('guards against stale progress snapshots immediately after native seek while allowing settled progress', async () => {
    const track1 = makeTrack('t1')
    const track2 = makeTrack('t2')
    const baseSnapshot: NativePlayerSnapshot = {
      state: 'playing',
      currentTime: 10,
      duration: 210,
      volume: 0.8,
      errorMessage: '',
      generationId: 2,
      queue: [
        {
          queueEntryId: 'qe-1',
          trackId: 't1',
          scope: { sessionId: 'sess-1', serverId: 'https://srv', accountId: 'acc-1' },
          track: track1
        },
        {
          queueEntryId: 'qe-2',
          trackId: 't2',
          scope: { sessionId: 'sess-1', serverId: 'https://srv', accountId: 'acc-1' },
          track: track2
        }
      ],
      currentEntryId: 'qe-1',
      playbackOrder: 'sequential',
      repeatMode: 'off',
      canGoNext: true,
      playbackHistory: ['qe-1'],
      scrobbleError: ''
    }

    const listenerHolder: { fn: ((snapshot: NativePlayerSnapshot) => void) | null } = { fn: null }
    const seekResolver: { fn: ((snapshot: NativePlayerSnapshot) => void) | null } = { fn: null }
    const nativePlayer: NativePlayerApi = {
      getSnapshot: vi.fn().mockResolvedValue(baseSnapshot),
      onSnapshot: vi.fn((listener) => {
        listenerHolder.fn = listener
        return () => {
          listenerHolder.fn = null
        }
      }),
      replaceQueue: vi.fn().mockResolvedValue(undefined),
      restoreQueue: vi.fn().mockResolvedValue(undefined),
      appendToQueue: vi.fn().mockResolvedValue(undefined),
      playEntry: vi.fn().mockResolvedValue(undefined),
      next: vi.fn().mockResolvedValue(undefined),
      previous: vi.fn().mockResolvedValue(undefined),
      removeEntry: vi.fn().mockResolvedValue(undefined),
      moveEntry: vi.fn().mockResolvedValue(undefined),
      clearQueue: vi.fn().mockResolvedValue(undefined),
      toggle: vi.fn().mockResolvedValue(undefined),
      pause: vi.fn().mockResolvedValue(undefined),
      seek: vi.fn(
        () =>
          new Promise<NativePlayerSnapshot>((resolve) => {
            seekResolver.fn = resolve
          })
      ),
      retry: vi.fn().mockResolvedValue(undefined),
      setVolume: vi.fn().mockResolvedValue(undefined),
      toggleOrder: vi.fn().mockResolvedValue(undefined),
      cycleRepeat: vi.fn().mockResolvedValue(undefined),
      refreshQueueTracks: vi.fn().mockResolvedValue(true)
    }

    Object.defineProperty(window, 'sonavi', {
      value: { nativePlayer },
      configurable: true,
      writable: true
    })

    const store = usePlayerStore()
    await store.hydrated
    expect(store.currentTime).toBe(10)

    const seekPromise = store.seek(90)
    expect(store.currentTime).toBe(90)

    // Pre-seek progress tick arrives before seek IPC resolves
    listenerHolder.fn?.({ ...baseSnapshot, currentTime: 10.4 })
    expect(store.currentTime).toBe(90)

    // Seek IPC resolves with target position
    seekResolver.fn?.({ ...baseSnapshot, currentTime: 90 })
    await seekPromise
    expect(store.currentTime).toBe(90)

    // Late-arriving pre-seek progress tick after seek IPC resolves must not snap thumb back
    listenerHolder.fn?.({ ...baseSnapshot, currentTime: 10.6, state: 'buffering' })
    expect(store.state).toBe('buffering')
    expect(store.currentTime).toBe(90)

    // Settled progress near target advances smoothly
    listenerHolder.fn?.({ ...baseSnapshot, currentTime: 90.4, state: 'playing' })
    expect(store.state).toBe('playing')
    expect(store.currentTime).toBe(90.4)

    // Switching to another track immediately clears the seek guard
    listenerHolder.fn?.({ ...baseSnapshot, currentEntryId: 'qe-2', generationId: 3, currentTime: 0.2 })
    expect(store.currentEntryId).toBe('qe-2')
    expect(store.currentTime).toBe(0.2)
  })
})

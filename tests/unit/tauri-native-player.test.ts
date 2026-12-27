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
})

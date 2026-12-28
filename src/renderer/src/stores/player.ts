import { defineStore } from 'pinia'
import { computed, markRaw, ref } from 'vue'
import type { NativePlayerSnapshot } from '../../../shared/application'
import type { TrackSummary } from '../../../shared/library'
import { HtmlAudioEngine, isActivePlaybackState } from '../services/audio-engine/html-audio-engine'
import type { AudioEngineSnapshot, AudioEngineState } from '../services/audio-engine/types'
import { createTranscodeSeek } from '../services/network'

export type PlaybackOrder = 'sequential' | 'shuffle'
export type RepeatMode = 'off' | 'all' | 'one'

export interface PlaybackScope {
  sessionId: string
  serverId: string
  accountId: string
}

export interface QueueEntry {
  queueEntryId: string
  trackId: string
  scope: PlaybackScope
  track: TrackSummary
}

function createQueueEntry(track: TrackSummary, scope: PlaybackScope): QueueEntry {
  return {
    queueEntryId: globalThis.crypto.randomUUID(),
    trackId: track.id,
    scope: { ...scope },
    track: { ...track }
  }
}

function replaceTrackPlayback(existing: TrackSummary, fresh: TrackSummary): TrackSummary {
  const refreshed: TrackSummary = {
    ...existing,
    streamUrl: fresh.streamUrl,
    playback: { ...fresh.playback }
  }
  if (fresh.fallbackStreamUrl) refreshed.fallbackStreamUrl = fresh.fallbackStreamUrl
  else delete refreshed.fallbackStreamUrl
  return refreshed
}

function shuffleIds(ids: string[], first?: string): string[] {
  const shuffled = ids.filter((id) => id !== first)
  for (let index = shuffled.length - 1; index > 0; index -= 1) {
    const target = Math.floor(Math.random() * (index + 1))
    ;[shuffled[index], shuffled[target]] = [shuffled[target]!, shuffled[index]!]
  }
  return first ? [first, ...shuffled] : shuffled
}

export const usePlayerStore = defineStore('player', () => {
  const nativePlayer = typeof window !== 'undefined' ? window.sonavi?.nativePlayer : undefined
  const engine = nativePlayer ? null : markRaw(new HtmlAudioEngine())
  const state = ref<AudioEngineState>('idle')
  const currentTime = ref(0)
  const duration = ref(0)
  const volume = ref(1)
  const errorMessage = ref('')
  const scrobbleError = ref('')
  const generationId = ref(0)
  const queue = ref<QueueEntry[]>([])
  const currentEntryId = ref<string | null>(null)
  const playbackOrder = ref<PlaybackOrder>('sequential')
  const repeatMode = ref<RepeatMode>('off')
  const shuffleOrder = ref<string[]>([])
  const playbackHistory = ref<string[]>([])
  const automaticRecoveryAttempted = new Set<string>()
  let automaticRecoveryTimer: ReturnType<typeof setTimeout> | null = null

  const nativeCanGoNext = ref(false)
  const VOLUME_SNAPSHOT_GUARD_MS = 250
  const SEEK_SNAPSHOT_GUARD_MS = 600
  const SEEK_SETTLE_TOLERANCE_SECONDS = 1.5
  let volumeSyncInFlight = false
  let queuedVolume: number | null = null
  let volumeGuardUntil = 0
  let pendingSeekGuard: {
    entryId: string | null
    generationId: number
    targetSeconds: number
    until: number
  } | null = null

  function applyNativeSnapshot(snapshot: NativePlayerSnapshot): void {
    if (snapshot.generationId < generationId.value) return
    nativeCanGoNext.value = snapshot.canGoNext
    state.value = snapshot.state
    let nextTime = snapshot.currentTime
    if (pendingSeekGuard) {
      const samePlayback =
        snapshot.currentEntryId === pendingSeekGuard.entryId &&
        snapshot.generationId === pendingSeekGuard.generationId &&
        snapshot.state !== 'idle' &&
        snapshot.state !== 'ended' &&
        snapshot.state !== 'error'
      if (!samePlayback || Date.now() >= pendingSeekGuard.until) {
        pendingSeekGuard = null
      } else if (
        Math.abs(snapshot.currentTime - pendingSeekGuard.targetSeconds) >
        SEEK_SETTLE_TOLERANCE_SECONDS
      ) {
        nextTime = currentTime.value
      }
    }
    currentTime.value = nextTime
    duration.value = snapshot.duration
    if (!volumeSyncInFlight && Date.now() >= volumeGuardUntil) {
      volume.value = snapshot.volume
    }
    errorMessage.value = snapshot.errorMessage
    scrobbleError.value = snapshot.scrobbleError
    generationId.value = snapshot.generationId
    queue.value = snapshot.queue
    currentEntryId.value = snapshot.currentEntryId
    playbackOrder.value = snapshot.playbackOrder
    repeatMode.value = snapshot.repeatMode
    playbackHistory.value = snapshot.playbackHistory
  }

  const hydrated: Promise<void> = nativePlayer
    ? nativePlayer
        .getSnapshot()
        .then((snap) => applyNativeSnapshot(snap))
        .catch(() => undefined)
    : Promise.resolve()

  if (nativePlayer) {
    nativePlayer.onSnapshot((snap) => applyNativeSnapshot(snap))
  }

  const currentEntry = computed(
    () => queue.value.find((entry) => entry.queueEntryId === currentEntryId.value) ?? null
  )
  const track = computed(() => currentEntry.value?.track ?? null)
  const isPlaying = computed(() => isActivePlaybackState(state.value))
  const canGoPrevious = computed(() => currentEntry.value !== null)
  const canGoNext = computed(() => nativePlayer ? nativeCanGoNext.value : getNextEntryId() !== null)
  const canSeek = computed(() => track.value?.playback.seekMode !== 'unavailable')

  engine?.subscribe((event) => {
    if (event.type === 'ended') {
      if (
        event.generationId === generationId.value &&
        event.trackId === currentEntry.value?.trackId
      ) {
        void handleNaturalEnded()
      }
      return
    }
    applySnapshot(event.snapshot)
  })

  function applySnapshot(snapshot: AudioEngineSnapshot): void {
    const wasActive = isActivePlaybackState(state.value)
    generationId.value = snapshot.generationId
    state.value = snapshot.state
    currentTime.value = snapshot.currentTime
    duration.value = snapshot.duration
    volume.value = snapshot.volume
    errorMessage.value = snapshot.errorMessage
    const entry = currentEntry.value
    if (
      snapshot.state === 'error' &&
      wasActive &&
      entry &&
      entry.track.playback.seekMode !== 'unavailable' &&
      (snapshot.errorReason === 'stream' || snapshot.errorReason === 'buffer-timeout')
    ) {
      scheduleAutomaticRecovery(entry.queueEntryId)
    }
  }

  function scheduleAutomaticRecovery(queueEntryId: string): void {
    if (automaticRecoveryAttempted.has(queueEntryId)) return
    automaticRecoveryAttempted.add(queueEntryId)
    if (automaticRecoveryTimer !== null) clearTimeout(automaticRecoveryTimer)
    automaticRecoveryTimer = setTimeout(() => {
      automaticRecoveryTimer = null
      if (currentEntryId.value !== queueEntryId || state.value !== 'error') return
      void recoverCurrentEntry()
    }, 0)
  }

  function cancelScheduledAutomaticRecovery(): void {
    if (automaticRecoveryTimer === null) return
    clearTimeout(automaticRecoveryTimer)
    automaticRecoveryTimer = null
  }

  function orderedEntryIds(): string[] {
    if (playbackOrder.value === 'shuffle') {
      const available = new Set(queue.value.map((entry) => entry.queueEntryId))
      return shuffleOrder.value.filter((id) => available.has(id))
    }
    return queue.value.map((entry) => entry.queueEntryId)
  }

  function entryById(queueEntryId: string | null): QueueEntry | null {
    return queue.value.find((entry) => entry.queueEntryId === queueEntryId) ?? null
  }

  function getNextEntryId(): string | null {
    if (!currentEntryId.value) return queue.value[0]?.queueEntryId ?? null
    const order = orderedEntryIds()
    const currentIndex = order.indexOf(currentEntryId.value)
    if (currentIndex >= 0 && currentIndex < order.length - 1) return order[currentIndex + 1] ?? null
    return repeatMode.value === 'all' ? (order[0] ?? null) : null
  }

  async function loadEntry(
    entry: QueueEntry,
    autoplay: boolean,
    recordHistory = true
  ): Promise<void> {
    cancelScheduledAutomaticRecovery()
    currentEntryId.value = entry.queueEntryId
    if (recordHistory && playbackHistory.value.at(-1) !== entry.queueEntryId) {
      playbackHistory.value.push(entry.queueEntryId)
    }
    if (!engine) return
    await engine.load(
      {
        trackId: entry.trackId,
        streamUrl: entry.track.streamUrl,
        ...(entry.track.fallbackStreamUrl
          ? { fallbackStreamUrl: entry.track.fallbackStreamUrl }
          : {}),
        duration: entry.track.duration
      },
      autoplay
    )
  }

  function applyMaybeNativeSnapshot(snapshot: NativePlayerSnapshot | void): void {
    if (snapshot) applyNativeSnapshot(snapshot)
  }

  async function replaceQueue(
    tracks: TrackSummary[],
    startIndex: number,
    scope: PlaybackScope,
    autoplay = true
  ): Promise<void> {
    if (nativePlayer) {
      pendingSeekGuard = null
      applyMaybeNativeSnapshot(
        await nativePlayer.replaceQueue({ tracks, startIndex, scope, autoplay })
      )
      return
    }
    cancelScheduledAutomaticRecovery()
    automaticRecoveryAttempted.clear()
    engine?.stop()
    queue.value = tracks.map((item) => createQueueEntry(item, scope))
    const safeIndex = Math.min(Math.max(0, startIndex), queue.value.length - 1)
    shuffleOrder.value =
      playbackOrder.value === 'shuffle'
        ? shuffleIds(queue.value.map((entry) => entry.queueEntryId), queue.value[safeIndex]?.queueEntryId)
        : []
    playbackHistory.value = []
    if (queue.value.length === 0) {
      currentEntryId.value = null
      return
    }
    await loadEntry(queue.value[safeIndex]!, autoplay)
  }

  async function restoreQueue(
    tracks: TrackSummary[],
    startIndex: number,
    scope: PlaybackScope,
    restoredPlaybackOrder: PlaybackOrder,
    restoredRepeatMode: RepeatMode
  ): Promise<void> {
    if (nativePlayer) {
      pendingSeekGuard = null
      applyMaybeNativeSnapshot(
        await nativePlayer.restoreQueue({
          tracks,
          startIndex,
          scope,
          playbackOrder: restoredPlaybackOrder,
          repeatMode: restoredRepeatMode
        })
      )
      return
    }
    playbackOrder.value = restoredPlaybackOrder
    repeatMode.value = restoredRepeatMode
    await replaceQueue(tracks, startIndex, scope, false)
  }

  async function refreshQueueTracks(freshTracks: TrackSummary[]): Promise<boolean> {
    if (nativePlayer) {
      return nativePlayer.refreshQueueTracks(freshTracks)
    }
    if (
      freshTracks.length !== queue.value.length ||
      freshTracks.some((freshTrack, index) => freshTrack.id !== queue.value[index]?.trackId)
    ) {
      return false
    }

    const currentId = currentEntryId.value
    const currentIndex = queue.value.findIndex((entry) => entry.queueEntryId === currentId)
    const refreshedTracks = queue.value.map((entry, index) =>
      replaceTrackPlayback(entry.track, freshTracks[index]!)
    )
    queue.value = queue.value.map((entry, index) =>
      index === currentIndex ? entry : { ...entry, track: refreshedTracks[index]! }
    )
    if (currentIndex < 0 || !currentId) return true

    const freshCurrent = refreshedTracks[currentIndex]!
    const resumeAt = Math.floor(Math.min(Math.max(0, currentTime.value), freshCurrent.duration))
    const shouldResume = isActivePlaybackState(state.value)
    if (resumeAt > 0 && freshCurrent.playback.seekMode === 'unavailable') return true

    let streamUrl = freshCurrent.streamUrl
    let timelineOffset: number | undefined
    if (resumeAt > 0 && freshCurrent.playback.seekMode === 'transcode-offset') {
      const result = await createTranscodeSeek({
        sessionId: queue.value[currentIndex]!.scope.sessionId,
        trackId: freshCurrent.id,
        timeOffset: resumeAt
      })
      if (currentEntryId.value !== currentId || !result.ok) return true
      streamUrl = result.streamUrl
      timelineOffset = result.timelineOffset
    }

    const activeEntry = entryById(currentId)
    if (!activeEntry || activeEntry.trackId !== freshCurrent.id) return true
    activeEntry.track = freshCurrent
    await engine?.load(
      {
        trackId: freshCurrent.id,
        streamUrl,
        ...(freshCurrent.fallbackStreamUrl
          ? { fallbackStreamUrl: freshCurrent.fallbackStreamUrl }
          : {}),
        duration: freshCurrent.duration,
        ...(timelineOffset !== undefined ? { timelineOffset } : {})
      },
      shouldResume
    )
    if (resumeAt > 0 && freshCurrent.playback.seekMode === 'native') engine?.seek(resumeAt)
    return true
  }

  function appendToQueue(tracks: TrackSummary[], scope: PlaybackScope): void {
    if (tracks.length === 0) return
    if (nativePlayer) {
      void nativePlayer.appendToQueue({ tracks, scope }).then(applyMaybeNativeSnapshot)
      return
    }
    const additions = tracks.map((item) => createQueueEntry(item, scope))
    queue.value.push(...additions)
    if (playbackOrder.value === 'shuffle') {
      shuffleOrder.value.push(...shuffleIds(additions.map((entry) => entry.queueEntryId), currentEntry.value ? undefined : additions[0]?.queueEntryId))
    }
    if (!currentEntry.value) void loadEntry(additions[0]!, false)
  }

  async function playQueueEntry(queueEntryId: string): Promise<void> {
    if (nativePlayer) {
      pendingSeekGuard = null
      applyMaybeNativeSnapshot(await nativePlayer.playEntry(queueEntryId))
      return
    }
    const entry = entryById(queueEntryId)
    if (entry) await loadEntry(entry, true)
  }

  async function next(): Promise<void> {
    if (nativePlayer) {
      pendingSeekGuard = null
      applyMaybeNativeSnapshot(await nativePlayer.next())
      return
    }
    const nextEntry = entryById(getNextEntryId())
    if (nextEntry) await loadEntry(nextEntry, true)
  }

  async function previous(): Promise<void> {
    if (nativePlayer) {
      pendingSeekGuard = null
      applyMaybeNativeSnapshot(await nativePlayer.previous())
      return
    }
    if (!currentEntry.value) return

    if (playbackOrder.value === 'shuffle') {
      while (playbackHistory.value.at(-1) === currentEntryId.value) playbackHistory.value.pop()
      const previousEntry = entryById(playbackHistory.value.at(-1) ?? null)
      if (previousEntry) {
        await loadEntry(previousEntry, true, false)
        return
      }
      if (repeatMode.value === 'all') {
        const order = orderedEntryIds()
        const wrappedEntry = entryById(order.at(-1) ?? null)
        if (wrappedEntry) await loadEntry(wrappedEntry, true)
      } else {
        await restartCurrent()
      }
      return
    }

    const currentIndex = queue.value.findIndex(
      (entry) => entry.queueEntryId === currentEntryId.value
    )
    const previousIndex =
      currentIndex > 0
        ? currentIndex - 1
        : repeatMode.value === 'all'
          ? queue.value.length - 1
          : -1
    if (previousIndex >= 0) await loadEntry(queue.value[previousIndex]!, true)
    else await restartCurrent()
  }

  function removeQueueEntry(queueEntryId: string): void {
    if (nativePlayer) {
      void nativePlayer.removeEntry(queueEntryId).then(applyMaybeNativeSnapshot)
      return
    }
    const removingCurrent = currentEntryId.value === queueEntryId
    const wasActive = isActivePlaybackState(state.value)
    const orderBeforeRemoval = orderedEntryIds()
    const removedIndex = orderBeforeRemoval.indexOf(queueEntryId)
    const replacementId =
      orderBeforeRemoval[removedIndex + 1] ?? orderBeforeRemoval[removedIndex - 1] ?? null

    queue.value = queue.value.filter((entry) => entry.queueEntryId !== queueEntryId)
    shuffleOrder.value = shuffleOrder.value.filter((id) => id !== queueEntryId)
    playbackHistory.value = playbackHistory.value.filter((id) => id !== queueEntryId)
    automaticRecoveryAttempted.delete(queueEntryId)
    if (!removingCurrent) return

    const replacement = entryById(replacementId)
    if (replacement) void loadEntry(replacement, wasActive)
    else clearQueue()
  }

  function moveQueueEntry(queueEntryId: string, targetIndex: number): void {
    if (nativePlayer) {
      void nativePlayer.moveEntry(queueEntryId, targetIndex).then(applyMaybeNativeSnapshot)
      return
    }
    const sourceIndex = queue.value.findIndex((entry) => entry.queueEntryId === queueEntryId)
    if (sourceIndex < 0 || queue.value.length < 2) return
    const safeTarget = Math.min(Math.max(0, targetIndex), queue.value.length - 1)
    if (sourceIndex === safeTarget) return
    const [entry] = queue.value.splice(sourceIndex, 1)
    queue.value.splice(safeTarget, 0, entry!)
  }

  function clearQueue(): void {
    if (nativePlayer) {
      pendingSeekGuard = null
      void nativePlayer.clearQueue().then(applyMaybeNativeSnapshot)
      return
    }
    cancelScheduledAutomaticRecovery()
    automaticRecoveryAttempted.clear()
    engine?.stop()
    queue.value = []
    currentEntryId.value = null
    shuffleOrder.value = []
    playbackHistory.value = []
  }

  function toggle(): void {
    if (nativePlayer) {
      void nativePlayer.toggle().then(applyMaybeNativeSnapshot)
      return
    }
    if (!currentEntry.value) return
    if (isActivePlaybackState(state.value)) engine?.pause()
    else void engine?.play()
  }

  function pause(): void {
    if (nativePlayer) {
      void nativePlayer.pause().then(applyMaybeNativeSnapshot)
      return
    }
    engine?.pause()
  }

  async function seek(seconds: number): Promise<void> {
    if (nativePlayer) {
      if (!Number.isFinite(seconds)) return
      const entry = currentEntry.value
      const maxDuration = Math.max(duration.value, entry?.track.duration ?? 0, 0)
      const clampedTarget =
        maxDuration > 0 ? Math.min(Math.max(0, seconds), maxDuration) : Math.max(0, seconds)
      currentTime.value = clampedTarget
      const seekEntryId = currentEntryId.value
      const seekGeneration = generationId.value
      pendingSeekGuard = {
        entryId: seekEntryId,
        generationId: seekGeneration,
        targetSeconds: clampedTarget,
        until: Date.now() + SEEK_SNAPSHOT_GUARD_MS
      }
      try {
        const snapshot = await nativePlayer.seek(seconds)
        if (snapshot) {
          if (
            pendingSeekGuard &&
            snapshot.currentEntryId === seekEntryId &&
            snapshot.generationId >= seekGeneration
          ) {
            pendingSeekGuard = {
              entryId: snapshot.currentEntryId,
              generationId: snapshot.generationId,
              targetSeconds: snapshot.currentTime,
              until: Date.now() + SEEK_SNAPSHOT_GUARD_MS
            }
          }
          applyNativeSnapshot(snapshot)
        }
      } catch (error) {
        pendingSeekGuard = null
        throw error
      }
      return
    }
    const entry = currentEntry.value
    if (!entry || !Number.isFinite(seconds)) return
    if (entry.track.playback.seekMode === 'native') {
      engine?.seek(seconds)
      return
    }
    if (entry.track.playback.seekMode === 'unavailable') return

    const wasActive = isActivePlaybackState(state.value)
    const result = await createTranscodeSeek({
      sessionId: entry.scope.sessionId,
      trackId: entry.trackId,
      timeOffset: Math.floor(Math.min(Math.max(0, seconds), entry.track.duration))
    })
    if (currentEntryId.value !== entry.queueEntryId) return
    if (!result.ok) {
      errorMessage.value = result.message
      return
    }
    await engine?.load(
      {
        trackId: entry.trackId,
        streamUrl: result.streamUrl,
        duration: entry.track.duration,
        timelineOffset: result.timelineOffset
      },
      wasActive
    )
  }

  async function retry(): Promise<void> {
    if (nativePlayer) {
      pendingSeekGuard = null
      applyMaybeNativeSnapshot(await nativePlayer.retry())
      return
    }
    cancelScheduledAutomaticRecovery()
    await recoverCurrentEntry()
  }

  async function recoverCurrentEntry(): Promise<void> {
    const entry = currentEntry.value
    if (!entry) return
    const resumeAt = Math.min(Math.max(0, currentTime.value), entry.track.duration)
    if (entry.track.playback.seekMode === 'transcode-offset' && resumeAt > 0) {
      const result = await createTranscodeSeek({
        sessionId: entry.scope.sessionId,
        trackId: entry.trackId,
        timeOffset: Math.floor(resumeAt)
      })
      if (currentEntryId.value !== entry.queueEntryId) return
      if (!result.ok) {
        errorMessage.value = result.message
        return
      }
      await engine?.load(
        {
          trackId: entry.trackId,
          streamUrl: result.streamUrl,
          duration: entry.track.duration,
          timelineOffset: result.timelineOffset
        },
        true
      )
      return
    }

    await loadEntry(entry, true, false)
    if (entry.track.playback.seekMode === 'native' && resumeAt > 0) engine?.seek(resumeAt)
  }

  async function restartCurrent(): Promise<void> {
    const entry = currentEntry.value
    if (!entry) return
    if (entry.track.playback.seekMode === 'native') engine?.seek(0)
    else await loadEntry(entry, isActivePlaybackState(state.value), false)
  }

  function flushNativeVolume(targetVolume: number): void {
    if (!nativePlayer) return
    volumeSyncInFlight = true
    void nativePlayer
      .setVolume(targetVolume)
      .then((snapshot) => {
        const nextQueued = queuedVolume
        queuedVolume = null
        if (nextQueued !== null) {
          if (snapshot) applyNativeSnapshot(snapshot)
          flushNativeVolume(nextQueued)
          return
        }
        volumeSyncInFlight = false
        volumeGuardUntil = Date.now() + VOLUME_SNAPSHOT_GUARD_MS
        if (snapshot) applyNativeSnapshot(snapshot)
      })
      .catch(() => {
        const nextQueued = queuedVolume
        queuedVolume = null
        if (nextQueued !== null) {
          flushNativeVolume(nextQueued)
          return
        }
        volumeSyncInFlight = false
        volumeGuardUntil = Date.now() + VOLUME_SNAPSHOT_GUARD_MS
      })
  }

  function setVolume(nextVolume: number): void {
    if (!Number.isFinite(nextVolume)) return
    const clamped = Math.min(Math.max(0, nextVolume), 1)
    if (nativePlayer) {
      volume.value = clamped
      volumeGuardUntil = Date.now() + VOLUME_SNAPSHOT_GUARD_MS
      if (volumeSyncInFlight) {
        queuedVolume = clamped
        return
      }
      flushNativeVolume(clamped)
      return
    }
    engine?.setVolume(clamped)
  }

  function togglePlaybackOrder(): void {
    if (nativePlayer) {
      void nativePlayer.toggleOrder().then(applyMaybeNativeSnapshot)
      return
    }
    playbackOrder.value = playbackOrder.value === 'sequential' ? 'shuffle' : 'sequential'
    shuffleOrder.value =
      playbackOrder.value === 'shuffle'
        ? shuffleIds(queue.value.map((entry) => entry.queueEntryId), currentEntryId.value ?? undefined)
        : []
    playbackHistory.value = currentEntryId.value ? [currentEntryId.value] : []
  }

  function cycleRepeatMode(): void {
    if (nativePlayer) {
      void nativePlayer.cycleRepeat().then(applyMaybeNativeSnapshot)
      return
    }
    repeatMode.value =
      repeatMode.value === 'off' ? 'all' : repeatMode.value === 'all' ? 'one' : 'off'
  }

  async function handleNaturalEnded(): Promise<void> {
    if (!currentEntry.value) return
    if (repeatMode.value === 'one') {
      await restartCurrent()
      await engine?.play()
      return
    }
    await next()
  }

  function stop(): void {
    // Native session invalidation already stopped playback. Explicit clearQueue()
    // is reserved for the user's request to discard the persisted queue.
    if (!nativePlayer) clearQueue()
  }

  return {
    state,
    track,
    currentTime,
    duration,
    volume,
    errorMessage,
    scrobbleError,
    generationId,
    queue,
    currentEntryId,
    currentEntry,
    playbackOrder,
    repeatMode,
    playbackHistory,
    isPlaying,
    canGoPrevious,
    canGoNext,
    canSeek,
    hydrated,
    replaceQueue,
    restoreQueue,
    refreshQueueTracks,
    appendToQueue,
    playQueueEntry,
    next,
    previous,
    removeQueueEntry,
    moveQueueEntry,
    clearQueue,
    toggle,
    pause,
    seek,
    retry,
    setVolume,
    togglePlaybackOrder,
    cycleRepeatMode,
    stop
  }
})

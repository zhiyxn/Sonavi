<script setup lang="ts">
import { useQuery } from '@tanstack/vue-query'
import { computed } from 'vue'
import { Disc3, Heart, ListPlus, Music, Play, RefreshCw, Volume2 } from '@lucide/vue'
import type { TrackSummary } from '../../../shared/library'
import { useStarredMutation } from '../composables/use-starred-mutation'
import { formatDuration } from '../lib/format'
import { useErrorToast } from '../lib/notifications'
import { listStarred } from '../services/library'
import { usePlayerStore } from '../stores/player'
import DeferredCoverImage from './DeferredCoverImage.vue'
import { Button } from './ui/button'
import { t } from '../i18n'

const props = defineProps<{ sessionId: string; serverId: string }>()
const emit = defineEmits<{
  openAlbum: [albumId: string]
  openArtist: [artistId: string]
}>()
const player = usePlayerStore()
const starredQuery = useQuery({
  queryKey: computed(() => ['starred', props.sessionId]),
  queryFn: () => listStarred(props.sessionId),
  staleTime: Number.POSITIVE_INFINITY,
  gcTime: Number.POSITIVE_INFINITY,
  refetchOnMount: false,
  refetchOnWindowFocus: false,
  retry: false
})
const { pendingKey, toggleStarred } = useStarredMutation(() => props.sessionId)

useErrorToast(
  () => starredQuery.isError.value
    ? (starredQuery.error.value?.message ?? '收藏加载失败。')
    : null,
  { title: '收藏加载失败', id: 'starred-query-error' }
)

const hasItems = computed(() => {
  const value = starredQuery.data.value
  return Boolean(value && (value.artists.length || value.albums.length || value.tracks.length))
})

function playTrack(track: TrackSummary): void {
  const tracks = starredQuery.data.value?.tracks ?? [track]
  const index = Math.max(0, tracks.findIndex((item) => item.id === track.id))
  void player.replaceQueue(
    tracks,
    index,
    { sessionId: props.sessionId, serverId: props.serverId, accountId: props.sessionId },
    true
  )
}

function appendTrack(track: TrackSummary): void {
  player.appendToQueue(
    [track],
    { sessionId: props.sessionId, serverId: props.serverId, accountId: props.sessionId }
  )
}
</script>

<template>
  <section class="min-h-full" aria-labelledby="favorites-title">
    <header class="echobox-topbar">
      <div class="topbar-leading">
        <h1 id="favorites-title" class="topbar-title">{{ t('收藏') }}</h1>
      </div>
      <div class="topbar-actions">
        <Button
          variant="ghost"
          size="icon-sm"
          :disabled="starredQuery.isFetching.value"
          :aria-label="t('刷新')"
          :title="t('刷新')"
          @click="starredQuery.refetch()"
        >
          <RefreshCw :size="16" :class="{ 'icon-spin': starredQuery.isFetching.value }" aria-hidden="true" />
        </Button>
      </div>
    </header>

    <p v-if="starredQuery.isPending.value" class="text-sm text-sonavi-muted" role="status">{{ t('正在读取收藏…') }}</p>
    <div v-else-if="starredQuery.isError.value" class="state-card" role="alert">
      <p>{{ t(starredQuery.error.value?.message ?? '收藏加载失败。') }}</p>
      <Button class="mt-4" size="sm" @click="starredQuery.refetch()">{{ t('重试') }}</Button>
    </div>
    <div v-else-if="!hasItems" class="empty-state">
      <span class="empty-state-icon" aria-hidden="true"><Heart :size="24" /></span>
      <p>{{ t('还没有收藏的艺术家、专辑或歌曲。') }}</p>
    </div>

    <div v-if="hasItems" class="collection-sections">
      <section v-if="starredQuery.data.value?.artists.length" aria-labelledby="favorite-artists">
        <div class="collection-section-header">
          <h2 id="favorite-artists">{{ t('艺术家') }}</h2>
          <span>{{ starredQuery.data.value.artists.length }}</span>
        </div>
        <ul class="artist-gallery">
          <li v-for="artist in starredQuery.data.value.artists" :key="artist.id" class="relative">
            <button type="button" class="artist-card" @click="emit('openArtist', artist.id)">
              <span class="artist-avatar-wrap">
                <img
                  v-if="artist.coverUrl"
                  :src="artist.coverUrl"
                  :alt="t('{name} 封面', { name: artist.name })"
                  loading="lazy"
                  decoding="async"
                />
                <span v-else class="artist-monogram" aria-hidden="true">
                  {{ artist.name.trim().slice(0, 1).toLocaleUpperCase() || '·' }}
                </span>
              </span>
              <strong>{{ artist.name }}</strong>
              <small>{{ t('{count} 张专辑', { count: artist.albumCount }) }}</small>
            </button>
            <Button
              variant="ghost"
              size="icon-sm"
              class="absolute top-2 right-2 rounded-full bg-[var(--sonavi-raised)]/85 shadow-xs"
              :disabled="pendingKey === `artist:${artist.id}`"
              :aria-label="t('取消收藏 {title}', { title: artist.name })"
              :aria-pressed="true"
              @click.stop="toggleStarred('artist', artist.id, false)"
            >
              <Heart :size="15" fill="currentColor" class="text-[var(--sonavi-accent)]" aria-hidden="true" />
            </Button>
          </li>
        </ul>
      </section>

      <section v-if="starredQuery.data.value?.albums.length" aria-labelledby="favorite-albums">
        <div class="collection-section-header">
          <h2 id="favorite-albums">{{ t('专辑') }}</h2>
          <span>{{ starredQuery.data.value.albums.length }}</span>
        </div>
        <div class="album-grid">
          <article v-for="album in starredQuery.data.value.albums" :key="album.id" class="relative">
            <button type="button" class="album-card w-full" @click="emit('openAlbum', album.id)">
              <span class="album-card-art">
                <DeferredCoverImage
                  v-if="album.coverUrl"
                  :src="album.coverUrl"
                  :alt="t('{name} 封面', { name: album.name })"
                  image-class="aspect-square w-full rounded-xl bg-sonavi-border object-cover"
                  placeholder-class="aspect-square rounded-xl bg-sonavi-border"
                />
                <span v-else class="album-cover-placeholder" aria-hidden="true">
                  <Disc3 :size="36" />
                </span>
              </span>
              <strong>{{ album.name }}</strong>
              <small class="album-card-meta">
                <span class="album-card-meta-name">{{ album.artist }}</span>
                <span class="album-card-song-count">{{ t('{count} 首歌曲', { count: album.songCount }) }}</span>
              </small>
            </button>
            <Button
              variant="ghost"
              size="icon-sm"
              class="absolute top-2 right-2 rounded-full bg-[var(--sonavi-raised)]/85 shadow-xs"
              :disabled="pendingKey === `album:${album.id}`"
              :aria-label="t('取消收藏 {title}', { title: album.name })"
              :aria-pressed="true"
              @click.stop="toggleStarred('album', album.id, false)"
            >
              <Heart :size="15" fill="currentColor" class="text-[var(--sonavi-accent)]" aria-hidden="true" />
            </Button>
          </article>
        </div>
      </section>

      <section v-if="starredQuery.data.value?.tracks.length" aria-labelledby="favorite-tracks">
        <div class="collection-section-header">
          <h2 id="favorite-tracks">{{ t('歌曲') }}</h2>
          <span>{{ starredQuery.data.value.tracks.length }}</span>
        </div>
        <div class="track-table-wrap">
          <div class="track-table-header" aria-hidden="true">
            <span />
            <span>{{ t('标题') }}</span>
            <span class="col-album">{{ t('专辑') }}</span>
            <span class="col-duration">{{ t('时长') }}</span>
            <span />
          </div>
          <ol class="track-table">
            <li
              v-for="track in starredQuery.data.value.tracks"
              :key="track.id"
              class="track-row"
              :class="{ 'is-current': player.track?.id === track.id }"
            >
              <button
                type="button"
                class="track-thumb-btn"
                :aria-label="t('播放 {title}', { title: track.title })"
                @click="playTrack(track)"
              >
                <DeferredCoverImage
                  v-if="track.coverUrl"
                  :src="track.coverUrl"
                  :alt="t('{name} 封面', { name: track.album || track.title })"
                  image-class="size-full object-cover"
                  placeholder-class="size-full bg-[var(--sonavi-subtle)]"
                />
                <Music v-else :size="16" aria-hidden="true" />
                <span class="track-thumb-play" aria-hidden="true">
                  <Volume2 v-if="player.track?.id === track.id" :size="15" />
                  <Play v-else :size="15" fill="currentColor" class="translate-x-[1px]" />
                </span>
              </button>

              <button type="button" class="track-title-btn" @click="playTrack(track)">
                <span class="track-title-text">{{ track.title }}</span>
                <span class="track-sub-text">{{ track.artist }}</span>
              </button>

              <span class="track-album-cell">{{ track.album }}</span>

              <span class="track-duration-cell">{{ formatDuration(track.duration) }}</span>

              <span class="track-actions-cell">
                <Button
                  variant="ghost"
                  size="icon-sm"
                  class="track-action-subtle is-starred"
                  :disabled="pendingKey === `track:${track.id}`"
                  :aria-label="t('取消收藏 {title}', { title: track.title })"
                  :aria-pressed="true"
                  @click="toggleStarred('track', track.id, false)"
                >
                  <Heart
                    :size="15"
                    fill="currentColor"
                    class="text-[var(--sonavi-accent)]"
                    aria-hidden="true"
                  />
                </Button>
                <Button
                  variant="ghost"
                  size="icon-sm"
                  class="track-action-subtle"
                  :aria-label="t('加入队列 {title}', { title: track.title })"
                  :title="t('加入队列')"
                  @click="appendTrack(track)"
                >
                  <ListPlus :size="16" aria-hidden="true" />
                </Button>
              </span>
            </li>
          </ol>
        </div>
      </section>
    </div>
  </section>
</template>

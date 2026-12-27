<script setup lang="ts">
import { useQuery } from '@tanstack/vue-query'
import { computed, nextTick, ref } from 'vue'
import {
  ChevronLeft,
  Disc3,
  Heart,
  ListPlus,
  Play,
  RefreshCw,
  Search,
  Shuffle,
  Volume2
} from '@lucide/vue'
import type { AlbumListType, AlbumSummary, TrackSummary } from '../../../shared/library'
import { useStarredMutation } from '../composables/use-starred-mutation'
import { formatAlbumRuntime, formatDuration } from '../lib/format'
import { useErrorToast } from '../lib/notifications'
import { getAlbum, listAlbums, searchLibrary } from '../services/library'
import { usePlayerStore } from '../stores/player'
import { Button } from './ui/button'
import { Input } from './ui/input'
import DeferredCoverImage from './DeferredCoverImage.vue'
import {
  Pagination,
  PaginationContent,
  PaginationEllipsis,
  PaginationItem,
  PaginationNext,
  PaginationPrevious
} from './ui/pagination'
import { t } from '../i18n'

const props = withDefaults(defineProps<{
  sessionId: string
  serverName: string
  serverId: string
  listType: AlbumListType
  title: string
  selectedAlbumId: string | null
  page?: number
  albumListEnabled?: boolean
}>(), {
  page: 1,
  albumListEnabled: true
})
const emit = defineEmits<{
  'update:selectedAlbumId': [albumId: string | null]
  'update:page': [page: number]
}>()
const player = usePlayerStore()
const { pendingKey, toggleStarred } = useStarredMutation(() => props.sessionId)
const ALBUM_PAGE_SIZE = 30
const libraryRoot = ref<HTMLElement | null>(null)
const albumListScrollTop = ref(0)
const restoreAlbumListScroll = ref(false)
const currentPage = computed(() => Math.max(1, Math.floor(props.page)))
const albumRequestAttempts = new Map<string, number>()
const searchInput = ref('')
const submittedQuery = ref('')

function albumRequestKey(): string {
  return `${props.sessionId}:${props.listType}:${currentPage.value}`
}

async function loadAlbumPage() {
  const requestKey = albumRequestKey()
  const attempt = (albumRequestAttempts.get(requestKey) ?? 0) + 1
  albumRequestAttempts.set(requestKey, attempt)
  const page = await listAlbums({
    sessionId: props.sessionId,
    type: props.listType,
    offset: (currentPage.value - 1) * ALBUM_PAGE_SIZE,
    size: ALBUM_PAGE_SIZE,
    attempt
  })
  albumRequestAttempts.delete(requestKey)
  return page
}

const albumsQuery = useQuery({
  queryKey: computed(() => ['albums', props.sessionId, props.listType, currentPage.value]),
  queryFn: loadAlbumPage,
  enabled: computed(() => props.albumListEnabled !== false),
  staleTime: Number.POSITIVE_INFINITY,
  gcTime: Number.POSITIVE_INFINITY,
  refetchOnMount: false,
  refetchOnWindowFocus: false,
  retry: 1
})

const searchedAlbumsQuery = useQuery({
  queryKey: computed(() => [
    'search',
    props.sessionId,
    'albums',
    submittedQuery.value,
    currentPage.value
  ]),
  queryFn: ({ signal }) => searchLibrary({
    sessionId: props.sessionId,
    query: submittedQuery.value,
    artistOffset: 0,
    albumOffset: (currentPage.value - 1) * ALBUM_PAGE_SIZE,
    trackOffset: 0,
    artistCount: 0,
    albumCount: ALBUM_PAGE_SIZE,
    trackCount: 0
  }, signal),
  enabled: computed(() => props.albumListEnabled !== false && submittedQuery.value.length > 0),
  staleTime: Number.POSITIVE_INFINITY,
  gcTime: Number.POSITIVE_INFINITY,
  placeholderData: (previousData, previousQuery) =>
    previousQuery?.queryKey[3] === submittedQuery.value ? previousData : undefined,
  refetchOnMount: false,
  refetchOnWindowFocus: false,
  retry: false
})

const searching = computed(() => submittedQuery.value.length > 0)
const albums = computed<AlbumSummary[]>(() => searching.value
  ? (searchedAlbumsQuery.data.value?.albums ?? [])
  : (albumsQuery.data.value?.items ?? []))
const paginationTotal = computed(() => {
  const hasMore = searching.value
    ? searchedAlbumsQuery.data.value?.albumHasMore
    : albumsQuery.data.value?.hasMore
  if (hasMore) return currentPage.value * ALBUM_PAGE_SIZE + 1
  return (currentPage.value - 1) * ALBUM_PAGE_SIZE + albums.value.length
})
const listPending = computed(() => searching.value
  ? searchedAlbumsQuery.isPending.value
  : albumsQuery.isPending.value)
const listFetching = computed(() => searching.value
  ? searchedAlbumsQuery.isFetching.value
  : albumsQuery.isFetching.value)
const listError = computed(() => searching.value
  ? searchedAlbumsQuery.error.value
  : albumsQuery.error.value)
const listIsError = computed(() => searching.value
  ? searchedAlbumsQuery.isError.value
  : albumsQuery.isError.value)

const albumQuery = useQuery({
  queryKey: computed(() => ['album', props.sessionId, props.selectedAlbumId]),
  queryFn: () => getAlbum(props.sessionId, props.selectedAlbumId ?? ''),
  enabled: computed(() => props.selectedAlbumId !== null),
  staleTime: Number.POSITIVE_INFINITY,
  gcTime: Number.POSITIVE_INFINITY,
  refetchOnMount: false,
  refetchOnWindowFocus: false
})

const albumRuntime = computed(() => {
  const album = albumQuery.data.value
  if (!album) return ''
  const total = album.duration || album.tracks.reduce((sum, item) => sum + (item.duration || 0), 0)
  return formatAlbumRuntime(total)
})

useErrorToast(
  () => listIsError.value
    ? (listError.value?.message ?? '音乐库加载失败。')
    : null,
  { title: '音乐库加载失败', id: 'albums-query-error' }
)
useErrorToast(
  () => albumQuery.isError.value
    ? (albumQuery.error.value?.message ?? '专辑详情加载失败。')
    : null,
  { title: '专辑详情加载失败', id: 'album-query-error' }
)

function workspaceScroller(): HTMLElement | null {
  return libraryRoot.value?.closest<HTMLElement>('.workspace') ?? null
}

async function openAlbum(album: AlbumSummary): Promise<void> {
  const scroller = workspaceScroller()
  albumListScrollTop.value = scroller?.scrollTop ?? 0
  restoreAlbumListScroll.value = true
  emit('update:selectedAlbumId', album.id)
  await nextTick()
  if (scroller) scroller.scrollTop = 0
}

async function returnToAlbumList(): Promise<void> {
  const scroller = workspaceScroller()
  emit('update:selectedAlbumId', null)
  await nextTick()
  if (scroller && restoreAlbumListScroll.value) {
    scroller.scrollTop = albumListScrollTop.value
  }
  restoreAlbumListScroll.value = false
}

async function updatePage(page: number): Promise<void> {
  const nextPage = Math.max(1, Math.floor(page))
  if (nextPage === currentPage.value) return
  emit('update:page', nextPage)
  await nextTick()
  const scroller = workspaceScroller()
  if (scroller) scroller.scrollTop = 0
}

function refreshCurrentView(): void {
  if (props.selectedAlbumId) {
    void albumQuery.refetch()
    return
  }
  if (searching.value) {
    void searchedAlbumsQuery.refetch()
  } else {
    retryAlbumList()
  }
}

function retryAlbumList(): void {
  if (searching.value) {
    void searchedAlbumsQuery.refetch()
    return
  }
  albumRequestAttempts.delete(albumRequestKey())
  void albumsQuery.refetch()
}

function submitSearch(): void {
  const nextQuery = searchInput.value.trim()
  if (nextQuery === submittedQuery.value) {
    refreshCurrentView()
    return
  }
  emit('update:page', 1)
  submittedQuery.value = nextQuery
}

function handleSearchEnter(event: KeyboardEvent): void {
  if (event.isComposing) return
  event.preventDefault()
  submitSearch()
}

function playTrack(track: TrackSummary): void {
  const tracks = albumQuery.data.value?.tracks ?? [track]
  const startIndex = Math.max(
    0,
    tracks.findIndex((item) => item.id === track.id)
  )
  void player.replaceQueue(
    tracks,
    startIndex,
    { sessionId: props.sessionId, serverId: props.serverId, accountId: props.sessionId },
    true
  )
}

function playAllTracks(): void {
  const tracks = albumQuery.data.value?.tracks ?? []
  if (tracks.length === 0) return
  void player.replaceQueue(
    tracks,
    0,
    { sessionId: props.sessionId, serverId: props.serverId, accountId: props.sessionId },
    true
  )
}

function shuffleAllTracks(): void {
  const tracks = albumQuery.data.value?.tracks ?? []
  if (tracks.length === 0) return
  if (player.playbackOrder !== 'shuffle') player.togglePlaybackOrder()
  const startIndex = Math.floor(Math.random() * tracks.length)
  void player.replaceQueue(
    tracks,
    startIndex,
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
  <section
    ref="libraryRoot"
    class="min-h-full"
    aria-labelledby="library-title"
  >
    <header class="echobox-topbar">
      <div class="topbar-leading">
        <Button
          v-if="selectedAlbumId"
          variant="ghost"
          size="sm"
          @click="returnToAlbumList"
        >
          <ChevronLeft :size="16" aria-hidden="true" />
          <span>{{ t('返回') }}</span>
        </Button>
        <h1 id="library-title" class="topbar-title">
          {{ selectedAlbumId ? (albumQuery.data.value?.name ?? t('专辑详情')) : title }}
        </h1>
        <span v-if="!selectedAlbumId && albums.length > 0" class="topbar-meta">
          {{ t('第 {page} 页', { page: currentPage }) }}
        </span>
      </div>

      <div class="topbar-actions">
        <form
          v-if="!selectedAlbumId && albumListEnabled"
          class="topbar-search"
          role="search"
          @submit.prevent="submitSearch"
        >
          <Search :size="15" class="topbar-search-icon" aria-hidden="true" />
          <label class="sr-only" for="album-search-input">{{ t('搜索专辑') }}</label>
          <Input
            id="album-search-input"
            v-model="searchInput"
            type="search"
            maxlength="200"
            autocomplete="off"
            :placeholder="t('搜索专辑')"
            @keydown.enter="handleSearchEnter"
          />
          <button
            type="submit"
            class="topbar-search-submit"
            :aria-label="t('搜索')"
          >
            <Search :size="13" aria-hidden="true" />
          </button>
        </form>
        <Button
          variant="ghost"
          size="icon-sm"
          :disabled="selectedAlbumId ? albumQuery.isFetching.value : listFetching"
          :aria-label="t('刷新')"
          :title="t('刷新')"
          @click="refreshCurrentView"
        >
          <RefreshCw
            :size="16"
            :class="{ 'icon-spin': selectedAlbumId ? albumQuery.isFetching.value : listFetching }"
            aria-hidden="true"
          />
        </Button>
      </div>
    </header>

    <template v-if="selectedAlbumId">
      <p v-if="albumQuery.isPending.value" class="text-sm text-sonavi-muted" role="status">{{ t('正在读取专辑…') }}</p>
      <div
        v-else-if="albumQuery.isError.value"
        class="state-card"
        role="alert"
      >
        <p>{{ t(albumQuery.error.value?.message ?? '专辑详情加载失败。') }}</p>
        <Button class="mt-4" size="sm" @click="albumQuery.refetch()">{{ t('重试') }}</Button>
      </div>
      <div v-else-if="albumQuery.data.value">
        <section class="detail-hero">
          <div class="detail-hero-cover">
            <img
              v-if="albumQuery.data.value.coverUrl"
              :src="albumQuery.data.value.coverUrl"
              :alt="t('{name} 封面', { name: albumQuery.data.value.name })"
            />
            <Disc3 v-else :size="56" aria-hidden="true" />
          </div>

          <div class="detail-hero-body">
            <span class="detail-hero-kicker">{{ t('专辑') }}</span>
            <h2 class="detail-hero-title">{{ albumQuery.data.value.name }}</h2>
            <p class="detail-hero-artist">{{ albumQuery.data.value.artist }}</p>
            <p class="detail-hero-stats">
              <template v-if="albumQuery.data.value.year">{{ albumQuery.data.value.year }} · </template>
              {{ t('{count} 首歌曲', { count: albumQuery.data.value.tracks.length }) }}
              <template v-if="albumRuntime"> · {{ albumRuntime }}</template>
            </p>
            <div class="detail-hero-actions">
              <Button
                :disabled="albumQuery.data.value.tracks.length === 0"
                @click="playAllTracks"
              >
                <Play :size="15" fill="currentColor" aria-hidden="true" />
                <span>{{ t('播放全部') }}</span>
              </Button>
              <Button
                variant="outline"
                class="btn-soft-accent"
                :disabled="albumQuery.data.value.tracks.length === 0"
                @click="shuffleAllTracks"
              >
                <Shuffle :size="15" aria-hidden="true" />
                <span>{{ t('随机播放') }}</span>
              </Button>
              <Button
                variant="outline"
                :disabled="pendingKey === `album:${albumQuery.data.value.id}`"
                :aria-label="t(albumQuery.data.value.starred ? '取消收藏 {title}' : '收藏 {title}', { title: albumQuery.data.value.name })"
                :aria-pressed="albumQuery.data.value.starred"
                @click="toggleStarred('album', albumQuery.data.value.id, !albumQuery.data.value.starred)"
              >
                <Heart
                  :size="15"
                  :fill="albumQuery.data.value.starred ? 'currentColor' : 'none'"
                  :class="{ 'text-[var(--sonavi-accent)]': albumQuery.data.value.starred }"
                  aria-hidden="true"
                />
                <span>{{ t(albumQuery.data.value.starred ? '已收藏' : '收藏专辑') }}</span>
              </Button>
            </div>
          </div>
        </section>

        <div class="track-table-wrap">
          <div class="track-table-header is-album" aria-hidden="true">
            <span class="text-center">#</span>
            <span>{{ t('标题') }}</span>
            <span class="col-duration">{{ t('时长') }}</span>
            <span />
          </div>
          <ol class="track-table" :aria-label="t('歌曲列表')">
            <li
              v-for="(track, index) in albumQuery.data.value.tracks"
              :key="track.id"
              class="track-row is-album"
              :class="{ 'is-current': player.track?.id === track.id }"
            >
              <button
                type="button"
                class="track-index-btn"
                :aria-label="t('播放 {title}', { title: track.title })"
                @click="playTrack(track)"
              >
                <Volume2
                  v-if="player.track?.id === track.id"
                  :size="15"
                  class="text-[var(--sonavi-accent)]"
                  aria-hidden="true"
                />
                <template v-else>
                  <span class="track-index-num">{{ track.track ?? index + 1 }}</span>
                  <span class="track-play-icon" aria-hidden="true">
                    <Play :size="14" fill="currentColor" />
                  </span>
                </template>
              </button>

              <button
                type="button"
                class="track-title-btn"
                @click="playTrack(track)"
              >
                <span class="track-title-text">{{ track.title }}</span>
                <span
                  v-if="track.artist && track.artist !== albumQuery.data.value.artist"
                  class="track-sub-text"
                >
                  {{ track.artist }}
                </span>
              </button>

              <span class="track-duration-cell">{{ formatDuration(track.duration) }}</span>

              <span class="track-actions-cell">
                <Button
                  variant="ghost"
                  size="icon-sm"
                  class="track-action-subtle"
                  :class="{ 'is-starred': track.starred }"
                  :disabled="pendingKey === `track:${track.id}`"
                  :aria-label="t(track.starred ? '取消收藏 {title}' : '收藏 {title}', { title: track.title })"
                  :aria-pressed="track.starred"
                  @click="toggleStarred('track', track.id, !track.starred)"
                >
                  <Heart
                    :size="15"
                    :fill="track.starred ? 'currentColor' : 'none'"
                    :class="{ 'text-[var(--sonavi-accent)]': track.starred }"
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
      </div>
    </template>

    <p v-else-if="listPending" class="text-sm text-sonavi-muted" role="status">{{ t('正在读取音乐库…') }}</p>
    <div
      v-else-if="listIsError && albums.length === 0"
      class="state-card"
      role="alert"
    >
      <p>{{ t(listError?.message ?? '音乐库加载失败。') }}</p>
      <Button class="mt-4" size="sm" @click="retryAlbumList">{{ t('重试') }}</Button>
    </div>

    <template v-else>
      <div v-if="albums.length === 0" class="empty-state">
        <span class="empty-state-icon" aria-hidden="true"><Disc3 :size="24" /></span>
        <p>{{ submittedQuery ? t('没有找到“{query}”的专辑。', { query: submittedQuery }) : t('音乐库中暂无专辑。') }}</p>
      </div>
      <div v-else class="album-grid">
        <button
          v-for="album in albums"
          :key="album.id"
          type="button"
          class="album-card group"
          @click="openAlbum(album)"
        >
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
            <span class="album-card-art-overlay" aria-hidden="true">
              <Play :size="15" fill="currentColor" class="translate-x-[1px]" />
            </span>
          </span>
          <strong>{{ album.name }}</strong>
          <small class="album-card-meta">
            <span class="album-card-meta-name">{{ album.artist }}</span>
            <span class="album-card-song-count">{{ t('{count} 首歌曲', { count: album.songCount }) }}</span>
          </small>
        </button>
      </div>
      <div v-if="albums.length > 0 || currentPage > 1" class="search-pagination">
        <Pagination
          :page="currentPage"
          :items-per-page="ALBUM_PAGE_SIZE"
          :total="paginationTotal"
          :sibling-count="1"
          show-edges
          @update:page="updatePage"
        >
          <PaginationContent v-slot="{ items }">
            <PaginationPrevious :aria-label="t('上一页')" />
            <template v-for="(item, index) in items" :key="index">
              <PaginationItem
                v-if="item.type === 'page'"
                :value="item.value"
                :is-active="item.value === currentPage"
              >
                {{ item.value }}
              </PaginationItem>
              <PaginationEllipsis v-else :index="index" />
            </template>
            <PaginationNext :aria-label="t('下一页')" />
          </PaginationContent>
        </Pagination>
        <p class="text-center text-xs text-sonavi-muted">
          {{ submittedQuery
            ? t('“{query}” · 第 {page} 页 · 本页 {count} 张专辑', { query: submittedQuery, page: currentPage, count: albums.length })
            : t('第 {page} 页 · 本页 {count} 张专辑', { page: currentPage, count: albums.length }) }}
        </p>
      </div>
    </template>
  </section>
</template>

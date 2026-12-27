<script setup lang="ts">
import { useInfiniteQuery, useQuery } from '@tanstack/vue-query'
import { computed, nextTick, ref, watch } from 'vue'
import { Heart, ListPlus, Music, Play, RefreshCw, Search, Volume2 } from '@lucide/vue'
import type { TrackSummary } from '../../../shared/library'
import { useStarredMutation } from '../composables/use-starred-mutation'
import { formatDuration } from '../lib/format'
import { useErrorToast } from '../lib/notifications'
import { searchLibrary } from '../services/library'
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

const props = defineProps<{ sessionId: string; serverId: string }>()
const player = usePlayerStore()
const { pendingKey, toggleStarred } = useStarredMutation(() => props.sessionId)
const input = ref('')
const submittedQuery = ref('')
const page = ref(1)
const pageSection = ref<HTMLElement | null>(null)
const PAGE_SIZE = 30
const BROWSE_CHUNK_SIZE = 500
const PREFETCH_PAGE_THRESHOLD = 2

const isSearching = computed(() => submittedQuery.value.length > 0)

const browseQuery = useInfiniteQuery({
  queryKey: computed(() => ['search', props.sessionId, 'music', 'browse']),
  initialPageParam: 0,
  queryFn: ({ pageParam, signal }) => searchLibrary({
    sessionId: props.sessionId,
    query: '',
    artistOffset: 0,
    albumOffset: 0,
    trackOffset: pageParam,
    artistCount: 0,
    albumCount: 0,
    trackCount: BROWSE_CHUNK_SIZE
  }, signal),
  getNextPageParam: (lastPage, allPages) => {
    if (lastPage.tracks.length === 0) return undefined
    if (allPages.length > 1) {
      const previousIds = new Set<string>()
      for (const prior of allPages.slice(0, -1)) {
        for (const track of prior.tracks) previousIds.add(track.id)
      }
      if (lastPage.tracks.every((track) => previousIds.has(track.id))) return undefined
    }
    if (lastPage.tracks.length < PAGE_SIZE && !lastPage.trackHasMore) return undefined
    return lastPage.trackNextOffset > 0 ? lastPage.trackNextOffset : undefined
  },
  enabled: computed(() => !isSearching.value),
  staleTime: Number.POSITIVE_INFINITY,
  gcTime: Number.POSITIVE_INFINITY,
  refetchOnMount: false,
  refetchOnWindowFocus: false,
  retry: false
})

const searchTracksQuery = useQuery({
  queryKey: computed(() => ['search', props.sessionId, 'music', submittedQuery.value, page.value]),
  queryFn: ({ signal }) => searchLibrary({
    sessionId: props.sessionId,
    query: submittedQuery.value,
    artistOffset: 0,
    albumOffset: 0,
    trackOffset: (page.value - 1) * PAGE_SIZE,
    artistCount: 0,
    albumCount: 0,
    trackCount: PAGE_SIZE
  }, signal),
  enabled: isSearching,
  staleTime: Number.POSITIVE_INFINITY,
  gcTime: Number.POSITIVE_INFINITY,
  placeholderData: (previousData, previousQuery) =>
    previousQuery?.queryKey[3] === submittedQuery.value ? previousData : undefined,
  refetchOnMount: false,
  refetchOnWindowFocus: false,
  retry: false
})

const browseTracks = computed<TrackSummary[]>(() => {
  const pages = browseQuery.data.value?.pages ?? []
  if (pages.length === 0) return []
  if (pages.length === 1) return pages[0]?.tracks ?? []
  const seen = new Set<string>()
  const merged: TrackSummary[] = []
  for (const chunk of pages) {
    for (const track of chunk.tracks) {
      if (seen.has(track.id)) continue
      seen.add(track.id)
      merged.push(track)
    }
  }
  return merged
})

const tracks = computed<TrackSummary[]>(() => {
  if (isSearching.value) return searchTracksQuery.data.value?.tracks ?? []
  const start = (page.value - 1) * PAGE_SIZE
  return browseTracks.value.slice(start, start + PAGE_SIZE)
})

const paginationTotal = computed(() => {
  if (isSearching.value) {
    if (searchTracksQuery.data.value?.trackHasMore) return page.value * PAGE_SIZE + 1
    return (page.value - 1) * PAGE_SIZE + Math.max(1, tracks.value.length)
  }
  const loaded = browseTracks.value.length
  if (browseQuery.hasNextPage.value) return Math.max(loaded, page.value * PAGE_SIZE) + 1
  return Math.max(loaded, (page.value - 1) * PAGE_SIZE + Math.max(1, tracks.value.length))
})

const isPending = computed(() =>
  isSearching.value ? searchTracksQuery.isPending.value : browseQuery.isPending.value
)
const isFetching = computed(() =>
  isSearching.value ? searchTracksQuery.isFetching.value : browseQuery.isFetching.value
)
const isBlockingError = computed(() =>
  isSearching.value
    ? searchTracksQuery.isError.value
    : browseQuery.isError.value && tracks.value.length === 0
)
const activeErrorMessage = computed(() => {
  if (isSearching.value) {
    return searchTracksQuery.isError.value
      ? (searchTracksQuery.error.value?.message ?? '音乐列表加载失败。')
      : null
  }
  return browseQuery.isError.value
    ? (browseQuery.error.value?.message ?? '音乐列表加载失败。')
    : null
})
const pageLoading = computed(() =>
  isSearching.value
    ? searchTracksQuery.isPlaceholderData.value
    : browseQuery.isFetchingNextPage.value && tracks.value.length === 0
)

watch(
  [
    isSearching,
    page,
    () => browseTracks.value.length,
    () => browseQuery.hasNextPage.value,
    () => browseQuery.isFetchingNextPage.value,
    () => browseQuery.isPending.value,
    () => browseQuery.isError.value
  ],
  ([searching, currentPage, loadedCount, hasNext, fetchingNext, pending, errored]) => {
    if (searching || pending || errored || !hasNext || fetchingNext) return
    const startIndex = (currentPage - 1) * PAGE_SIZE
    const loadedPages = Math.ceil(loadedCount / PAGE_SIZE)
    const currentPageMissing = startIndex >= loadedCount
    const currentPageShortAcrossChunks =
      loadedCount >= PAGE_SIZE && currentPage * PAGE_SIZE > loadedCount
    const nearBufferEnd =
      loadedCount >= PAGE_SIZE * 2 && loadedPages - currentPage <= PREFETCH_PAGE_THRESHOLD
    if (currentPageMissing || currentPageShortAcrossChunks || nearBufferEnd) {
      void browseQuery.fetchNextPage()
    }
  },
  { immediate: true }
)

useErrorToast(
  () => activeErrorMessage.value,
  { title: '音乐列表加载失败', id: 'music-query-error' }
)

function refreshCurrentView(): void {
  if (isSearching.value) {
    void searchTracksQuery.refetch()
    return
  }
  if (browseQuery.isError.value && browseTracks.value.length > 0 && browseQuery.hasNextPage.value) {
    void browseQuery.fetchNextPage()
    return
  }
  void browseQuery.refetch()
}

function submitSearch(): void {
  const nextQuery = input.value.trim()
  if (nextQuery === submittedQuery.value) {
    refreshCurrentView()
    return
  }
  page.value = 1
  submittedQuery.value = nextQuery
}

function handleSearchEnter(event: KeyboardEvent): void {
  if (event.isComposing) return
  event.preventDefault()
  submitSearch()
}

async function updatePage(next: number): Promise<void> {
  const nextPage = Math.max(1, Math.floor(next))
  if (nextPage === page.value) return
  if (isSearching.value && searchTracksQuery.isFetching.value) return
  page.value = nextPage
  await nextTick()
  pageSection.value?.scrollIntoView?.({ block: 'start' })
}

function playTrack(track: TrackSummary): void {
  const index = Math.max(0, tracks.value.findIndex((item) => item.id === track.id))
  void player.replaceQueue(
    tracks.value,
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
  <section ref="pageSection" class="min-h-full" aria-labelledby="music-title">
    <header class="echobox-topbar">
      <div class="topbar-leading">
        <h1 id="music-title" class="topbar-title">
          {{ submittedQuery ? t('“{query}”的歌曲', { query: submittedQuery }) : t('音乐') }}
        </h1>
        <span v-if="tracks.length > 0" class="topbar-meta">
          {{ pageLoading ? t('第 {page} 页 · 加载中', { page }) : t('第 {page} 页 · {count} 首', { page, count: tracks.length }) }}
        </span>
      </div>

      <div class="topbar-actions">
        <form class="topbar-search" role="search" @submit.prevent="submitSearch">
          <Search :size="15" class="topbar-search-icon" aria-hidden="true" />
          <label class="sr-only" for="music-search-input">{{ t('搜索歌曲') }}</label>
          <Input
            id="music-search-input"
            v-model="input"
            type="search"
            maxlength="200"
            autocomplete="off"
            :placeholder="t('搜索歌曲')"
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
          type="button"
          variant="ghost"
          size="icon-sm"
          :disabled="isFetching"
          :aria-label="t('刷新')"
          :title="t('刷新')"
          @click="refreshCurrentView"
        >
          <RefreshCw :size="16" :class="{ 'icon-spin': isFetching }" aria-hidden="true" />
        </Button>
      </div>
    </header>

    <p v-if="isPending" class="text-sm text-sonavi-muted" role="status">{{ t('正在读取音乐…') }}</p>
    <div
      v-else-if="isBlockingError"
      class="state-card"
      role="alert"
    >
      <p>{{ t(activeErrorMessage ?? '音乐列表加载失败。') }}</p>
      <Button class="mt-4" size="sm" @click="refreshCurrentView">{{ t('重试') }}</Button>
    </div>
    <template v-else>
      <div v-if="tracks.length === 0 && !pageLoading" class="empty-state">
        <span class="empty-state-icon" aria-hidden="true"><Music :size="24" /></span>
        <p>{{ submittedQuery ? t('没有找到“{query}”的歌曲。', { query: submittedQuery }) : t('音乐库中暂无歌曲。') }}</p>
      </div>
      <template v-else>
        <p v-if="pageLoading" class="settings-help" role="status">{{ t('正在加载歌曲第 {page} 页…', { page }) }}</p>
        <div v-else class="track-table-wrap">
          <div class="track-table-header" aria-hidden="true">
            <span />
            <span>{{ t('标题') }}</span>
            <span class="col-album">{{ t('专辑') }}</span>
            <span class="col-duration">{{ t('时长') }}</span>
            <span />
          </div>
          <ol class="track-table" :aria-label="t('歌曲列表')">
            <li
              v-for="track in tracks"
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

              <button
                type="button"
                class="track-title-btn"
                @click="playTrack(track)"
              >
                <span class="track-title-text">{{ track.title }}</span>
                <span class="track-sub-text">{{ track.artist }}</span>
              </button>

              <span class="track-album-cell">{{ track.album }}</span>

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
      </template>

      <div v-if="tracks.length > 0 || page > 1" class="search-pagination" data-testid="music-pagination">
        <Pagination
          :page="page"
          :items-per-page="PAGE_SIZE"
          :total="paginationTotal"
          :sibling-count="1"
          show-edges
          @update:page="updatePage"
        >
          <PaginationContent v-slot="{ items }">
            <PaginationPrevious :aria-label="t('歌曲上一页')" />
            <template v-for="(item, index) in items" :key="index">
              <PaginationItem
                v-if="item.type === 'page'"
                :value="item.value"
                :is-active="item.value === page"
              >
                {{ item.value }}
              </PaginationItem>
              <PaginationEllipsis v-else :index="index" />
            </template>
            <PaginationNext :aria-label="t('歌曲下一页')" />
          </PaginationContent>
        </Pagination>
        <p class="text-center text-xs text-sonavi-muted">{{ t('歌曲每页最多显示 30 首') }}</p>
      </div>
    </template>
  </section>
</template>

<script setup lang="ts">
import { useQuery } from '@tanstack/vue-query'
import { computed, nextTick, ref } from 'vue'
import { ChevronLeft, Disc3, Heart, Mic2, Play, RefreshCw, Search } from '@lucide/vue'
import type { ArtistSummary } from '../../../shared/library'
import { useStarredMutation } from '../composables/use-starred-mutation'
import { useErrorToast } from '../lib/notifications'
import { getArtist, searchLibrary } from '../services/library'
import { Button } from './ui/button'
import { Input } from './ui/input'
import ArtistList from './ArtistList.vue'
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
  selectedArtistId: string | null
  artistListEnabled?: boolean
}>(), {
  artistListEnabled: true
})
const emit = defineEmits<{
  'update:selectedArtistId': [artistId: string | null]
  openAlbum: [albumId: string]
}>()
const { pendingKey, toggleStarred } = useStarredMutation(() => props.sessionId)
const input = ref('')
const submittedQuery = ref('')
const page = ref(1)
const pageRoot = ref<HTMLElement | null>(null)
const PAGE_SIZE = 50

const artistsQuery = useQuery({
  queryKey: computed(() => ['search', props.sessionId, 'artists', submittedQuery.value, page.value]),
  queryFn: ({ signal }) => searchLibrary({
    sessionId: props.sessionId,
    query: submittedQuery.value,
    artistOffset: (page.value - 1) * PAGE_SIZE,
    albumOffset: 0,
    trackOffset: 0,
    artistCount: PAGE_SIZE,
    albumCount: 0,
    trackCount: 0
  }, signal),
  enabled: computed(() => props.artistListEnabled),
  retry: false,
  staleTime: Number.POSITIVE_INFINITY,
  gcTime: Number.POSITIVE_INFINITY,
  placeholderData: (previousData, previousQuery) =>
    previousQuery?.queryKey[3] === submittedQuery.value ? previousData : undefined,
  refetchOnMount: false,
  refetchOnWindowFocus: false
})

const artists = computed<ArtistSummary[]>(() => artistsQuery.data.value?.artists ?? [])
const paginationTotal = computed(() => {
  if (artistsQuery.data.value?.artistHasMore) return page.value * PAGE_SIZE + 1
  return (page.value - 1) * PAGE_SIZE + Math.max(1, artists.value.length)
})

const artistQuery = useQuery({
  queryKey: computed(() => ['artist', props.sessionId, props.selectedArtistId]),
  queryFn: () => getArtist(props.sessionId, props.selectedArtistId ?? ''),
  enabled: computed(() => props.selectedArtistId !== null),
  staleTime: Number.POSITIVE_INFINITY,
  gcTime: Number.POSITIVE_INFINITY,
  refetchOnMount: false,
  refetchOnWindowFocus: false
})

useErrorToast(
  () => artistsQuery.isError.value
    ? (artistsQuery.error.value?.message ?? '艺术家列表加载失败。')
    : null,
  { title: '艺术家列表加载失败', id: 'artists-query-error' }
)
useErrorToast(
  () => artistQuery.isError.value
    ? (artistQuery.error.value?.message ?? '艺术家详情加载失败。')
    : null,
  { title: '艺术家详情加载失败', id: 'artist-query-error' }
)

function openArtist(artist: ArtistSummary): void {
  emit('update:selectedArtistId', artist.id)
}

function refreshCurrentView(): void {
  if (props.selectedArtistId) {
    void artistQuery.refetch()
    return
  }
  void artistsQuery.refetch()
}

function submitSearch(): void {
  const nextQuery = input.value.trim()
  if (nextQuery === submittedQuery.value) {
    void artistsQuery.refetch()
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
  if (nextPage === page.value || artistsQuery.isFetching.value) return
  page.value = nextPage
  await nextTick()
  pageRoot.value?.scrollIntoView?.({ block: 'start' })
}
</script>

<template>
  <section ref="pageRoot" class="artists-page min-h-full" aria-labelledby="artists-title">
    <header class="echobox-topbar">
      <div class="topbar-leading">
        <Button
          v-if="selectedArtistId"
          variant="ghost"
          size="sm"
          @click="emit('update:selectedArtistId', null)"
        >
          <ChevronLeft :size="16" aria-hidden="true" />
          <span>{{ t('返回') }}</span>
        </Button>
        <h1 id="artists-title" class="topbar-title">
          {{ selectedArtistId ? (artistQuery.data.value?.name ?? t('艺术家详情')) : t('艺术家') }}
        </h1>
        <span v-if="!selectedArtistId && artists.length > 0" class="topbar-meta">
          {{ t('第 {page} 页', { page }) }}
        </span>
      </div>

      <div class="topbar-actions">
        <form
          v-if="!selectedArtistId && artistListEnabled"
          class="topbar-search artists-search-form"
          role="search"
          @submit.prevent="submitSearch"
        >
          <Search :size="15" class="topbar-search-icon" aria-hidden="true" />
          <label class="sr-only" for="artist-search-input">{{ t('搜索艺术家') }}</label>
          <Input
            id="artist-search-input"
            v-model="input"
            type="search"
            maxlength="200"
            autocomplete="off"
            :placeholder="t('搜索艺术家')"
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
          :disabled="selectedArtistId ? artistQuery.isFetching.value : artistsQuery.isFetching.value"
          :aria-label="t('刷新')"
          :title="t('刷新')"
          @click="refreshCurrentView"
        >
          <RefreshCw
            :size="16"
            :class="{ 'icon-spin': selectedArtistId ? artistQuery.isFetching.value : artistsQuery.isFetching.value }"
            aria-hidden="true"
          />
        </Button>
      </div>
    </header>

    <template v-if="selectedArtistId">
      <p v-if="artistQuery.isPending.value" class="text-sm text-sonavi-muted" role="status">{{ t('正在读取艺术家…') }}</p>
      <div
        v-else-if="artistQuery.isError.value"
        class="state-card"
        role="alert"
      >
        <p>{{ t(artistQuery.error.value?.message ?? '艺术家加载失败。') }}</p>
        <Button class="mt-4" size="sm" @click="artistQuery.refetch()">{{ t('重试') }}</Button>
      </div>
      <div v-else-if="artistQuery.data.value">
        <section class="detail-hero detail-hero-compact">
          <div class="detail-hero-cover is-round">
            <img
              v-if="artistQuery.data.value.coverUrl"
              :src="artistQuery.data.value.coverUrl"
              :alt="t('{name} 封面', { name: artistQuery.data.value.name })"
            />
            <span v-else class="artist-monogram" aria-hidden="true">
              {{ artistQuery.data.value.name.trim().slice(0, 1).toLocaleUpperCase() || '·' }}
            </span>
          </div>
          <div class="detail-hero-body">
            <span class="detail-hero-kicker">{{ t('艺术家') }}</span>
            <h2 class="detail-hero-title">{{ artistQuery.data.value.name }}</h2>
            <p class="detail-hero-stats">
              {{ t('{count} 张专辑', { count: artistQuery.data.value.albumCount }) }}
            </p>
            <div class="detail-hero-actions">
              <Button
                variant="outline"
                :disabled="pendingKey === `artist:${artistQuery.data.value.id}`"
                :aria-label="t(artistQuery.data.value.starred ? '取消收藏 {title}' : '收藏 {title}', { title: artistQuery.data.value.name })"
                :aria-pressed="artistQuery.data.value.starred"
                @click="toggleStarred('artist', artistQuery.data.value.id, !artistQuery.data.value.starred)"
              >
                <Heart
                  :size="15"
                  :fill="artistQuery.data.value.starred ? 'currentColor' : 'none'"
                  :class="{ 'text-[var(--sonavi-accent)]': artistQuery.data.value.starred }"
                  aria-hidden="true"
                />
                <span>{{ t(artistQuery.data.value.starred ? '已收藏' : '收藏艺术家') }}</span>
              </Button>
            </div>
          </div>
        </section>

        <div v-if="artistQuery.data.value.albums.length === 0" class="empty-state">
          <span class="empty-state-icon" aria-hidden="true"><Disc3 :size="24" /></span>
          <p>{{ t('该艺术家暂无专辑。') }}</p>
        </div>
        <div v-else class="album-grid">
          <button
            v-for="album in artistQuery.data.value.albums"
            :key="album.id"
            type="button"
            class="album-card"
            @click="emit('openAlbum', album.id)"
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
              <span class="album-card-meta-name">{{ album.year ?? t('年份未知') }}</span>
              <span class="album-card-song-count">{{ t('{count} 首歌曲', { count: album.songCount }) }}</span>
            </small>
          </button>
        </div>
      </div>
    </template>

    <template v-else>
      <p v-if="artistsQuery.isPending.value" class="text-sm text-sonavi-muted" role="status">{{ t('正在读取艺术家列表…') }}</p>
      <div
        v-else-if="artistsQuery.isError.value"
        class="state-card"
        role="alert"
      >
        <p>{{ t(artistsQuery.error.value?.message ?? '艺术家列表加载失败。') }}</p>
        <Button class="mt-4" size="sm" @click="artistsQuery.refetch()">{{ t('重试') }}</Button>
      </div>
      <div v-else-if="artists.length === 0" class="empty-state">
        <span class="empty-state-icon" aria-hidden="true"><Mic2 :size="24" /></span>
        <p>{{ submittedQuery ? t('没有找到“{query}”的艺术家。', { query: submittedQuery }) : t('音乐库中暂无艺术家。') }}</p>
      </div>
      <ArtistList
        v-else
        :artists="artists"
        @select="openArtist"
      />
      <div
        v-if="artists.length > 0 || page > 1"
        class="search-pagination artists-pagination"
        data-testid="artists-pagination"
      >
        <Pagination
          :page="page"
          :items-per-page="PAGE_SIZE"
          :total="paginationTotal"
          :sibling-count="1"
          show-edges
          @update:page="updatePage"
        >
          <PaginationContent v-slot="{ items }">
            <PaginationPrevious :aria-label="t('艺术家上一页')" />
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
            <PaginationNext :aria-label="t('艺术家下一页')" />
          </PaginationContent>
        </Pagination>
        <p class="text-center text-xs text-sonavi-muted">
          {{ submittedQuery
            ? t('“{query}” · 第 {page} 页 · 本页 {count} 位艺术家', { query: submittedQuery, page, count: artists.length })
            : t('第 {page} 页 · 本页 {count} 位艺术家', { page, count: artists.length }) }}
        </p>
      </div>
    </template>
  </section>
</template>

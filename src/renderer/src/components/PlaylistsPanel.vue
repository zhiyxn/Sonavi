<script setup lang="ts">
import { useQuery, useQueryClient } from '@tanstack/vue-query'
import { computed, ref, watch } from 'vue'
import {
  ChevronLeft,
  ListMusic,
  ListPlus,
  Music,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  Trash2,
  Volume2,
  X
} from '@lucide/vue'
import type { TrackSummary } from '../../../shared/library'
import { formatAlbumRuntime, formatDuration } from '../lib/format'
import { showErrorToast, useErrorToast } from '../lib/notifications'
import {
  createPlaylist,
  deletePlaylist,
  getPlaylist,
  listPlaylists,
  updatePlaylist
} from '../services/library'
import { usePlayerStore } from '../stores/player'
import ConfirmationDialog from './ConfirmationDialog.vue'
import DeferredCoverImage from './DeferredCoverImage.vue'
import { Button } from './ui/button'
import { Checkbox } from './ui/checkbox'
import { Input } from './ui/input'
import { Label } from './ui/label'
import { t } from '../i18n'

const props = defineProps<{ sessionId: string; serverId: string }>()
const queryClient = useQueryClient()
const player = usePlayerStore()
const selectedPlaylistId = ref<string | null>(null)
const createFormOpen = ref(false)
const editorOpen = ref(false)
const newName = ref('')
const includeQueue = ref(false)
const editName = ref('')
const editPublic = ref(false)
const mutationStatus = ref('')
const busy = ref(false)
const deleteConfirmationOpen = ref(false)

const playlistsQuery = useQuery({
  queryKey: computed(() => ['playlists', props.sessionId]),
  queryFn: () => listPlaylists(props.sessionId),
  staleTime: Number.POSITIVE_INFINITY,
  gcTime: Number.POSITIVE_INFINITY,
  refetchOnMount: false,
  refetchOnWindowFocus: false,
  retry: false
})
const playlistQuery = useQuery({
  queryKey: computed(() => ['playlist', props.sessionId, selectedPlaylistId.value] as const),
  queryFn: ({ queryKey }) => getPlaylist(queryKey[1], queryKey[2] ?? ''),
  enabled: computed(() => selectedPlaylistId.value !== null),
  staleTime: Number.POSITIVE_INFINITY,
  gcTime: Number.POSITIVE_INFINITY,
  refetchOnMount: false,
  refetchOnWindowFocus: false,
  retry: false
})

const playlistRuntime = computed(() => {
  const playlist = playlistQuery.data.value
  if (!playlist) return ''
  const total = playlist.duration || playlist.tracks.reduce((sum, item) => sum + (item.duration || 0), 0)
  return formatAlbumRuntime(total)
})

useErrorToast(
  () => playlistsQuery.isError.value
    ? (playlistsQuery.error.value?.message ?? '歌单加载失败。')
    : null,
  { title: '歌单加载失败', id: 'playlists-query-error' }
)
useErrorToast(
  () => playlistQuery.isError.value
    ? (playlistQuery.error.value?.message ?? '歌单详情加载失败。')
    : null,
  { title: '歌单详情加载失败', id: 'playlist-query-error' }
)

watch(
  () => playlistQuery.data.value,
  (playlist) => {
    if (!playlist) return
    editName.value = playlist.name
    editPublic.value = playlist.public
  },
  { immediate: true }
)

watch(selectedPlaylistId, () => {
  editorOpen.value = false
})

async function refreshPlaylists(includeDetail = true): Promise<void> {
  const playlistId = selectedPlaylistId.value
  await queryClient.invalidateQueries({ queryKey: ['playlists', props.sessionId] })
  if (includeDetail && playlistId) {
    await queryClient.invalidateQueries({
      queryKey: ['playlist', props.sessionId, playlistId]
    })
  }
}

async function runMutation(action: () => Promise<unknown>, successMessage: string): Promise<boolean> {
  if (busy.value) return false
  busy.value = true
  mutationStatus.value = ''
  try {
    await action()
    mutationStatus.value = t(successMessage)
    return true
  } catch (error) {
    showErrorToast(error instanceof Error ? error.message : '歌单操作失败。', {
      title: '歌单操作失败',
      id: 'playlist-mutation-error'
    })
    return false
  } finally {
    busy.value = false
  }
}

async function handleCreate(): Promise<void> {
  const name = newName.value.trim()
  if (!name) return
  const songIds = includeQueue.value ? player.queue.map((entry) => entry.trackId) : []
  if (
    await runMutation(
      () => createPlaylist({ sessionId: props.sessionId, name, songIds }),
      '歌单已创建。'
    )
  ) {
    newName.value = ''
    includeQueue.value = false
    createFormOpen.value = false
    await refreshPlaylists(false)
  }
}

async function handleSaveMetadata(): Promise<void> {
  if (!selectedPlaylistId.value || !editName.value.trim()) return
  if (
    await runMutation(
      () =>
        updatePlaylist({
          sessionId: props.sessionId,
          playlistId: selectedPlaylistId.value!,
          name: editName.value.trim(),
          public: editPublic.value
        }),
      '歌单信息已更新。'
    )
  ) {
    editorOpen.value = false
    await refreshPlaylists()
  }
}

async function handleAppendQueue(): Promise<void> {
  if (!selectedPlaylistId.value || player.queue.length === 0) return
  if (
    await runMutation(
      () =>
        updatePlaylist({
          sessionId: props.sessionId,
          playlistId: selectedPlaylistId.value!,
          songIdsToAdd: player.queue.map((entry) => entry.trackId)
        }),
      t('已追加 {count} 首歌曲。', { count: player.queue.length })
    )
  ) await refreshPlaylists()
}

async function handleRemove(index: number): Promise<void> {
  const playlistId = selectedPlaylistId.value
  const sessionId = props.sessionId
  if (!playlistId || busy.value || playlistQuery.isFetching.value || playlistQuery.isError.value) return
  await runMutation(async () => {
    await updatePlaylist({ sessionId, playlistId, songIndexesToRemove: [index] })
    // Positions change on the server. Do not accept another index until this
    // exact detail is current, even when the user navigates during the write.
    await queryClient.invalidateQueries({
      queryKey: ['playlist', sessionId, playlistId],
      refetchType: 'all'
    })
    await queryClient.invalidateQueries({ queryKey: ['playlists', sessionId] })
  }, '歌曲已从歌单移除。')
}

function handleDelete(): void {
  const playlist = playlistQuery.data.value
  if (!selectedPlaylistId.value || !playlist || busy.value) return
  deleteConfirmationOpen.value = true
}

async function confirmDelete(): Promise<void> {
  if (!selectedPlaylistId.value || !playlistQuery.data.value || busy.value) return
  deleteConfirmationOpen.value = false
  if (
    await runMutation(
      () => deletePlaylist({ sessionId: props.sessionId, playlistId: selectedPlaylistId.value! }),
      '歌单已删除。'
    )
  ) {
    selectedPlaylistId.value = null
    await refreshPlaylists(false)
  }
}

function playPlaylist(startIndex = 0): void {
  const tracks = playlistQuery.data.value?.tracks ?? []
  if (tracks.length === 0) return
  void player.replaceQueue(
    tracks,
    startIndex,
    { sessionId: props.sessionId, serverId: props.serverId, accountId: props.sessionId },
    true
  )
}

function playPlaylistTrack(track: TrackSummary, index: number): void {
  void track
  playPlaylist(index)
}

function refreshCurrentView(): void {
  if (selectedPlaylistId.value) {
    void playlistQuery.refetch()
    return
  }
  void playlistsQuery.refetch()
}
</script>

<template>
  <section class="min-h-full" aria-labelledby="playlists-title">
    <header class="echobox-topbar">
      <div class="topbar-leading">
        <Button
          v-if="selectedPlaylistId"
          variant="ghost"
          size="sm"
          @click="selectedPlaylistId = null"
        >
          <ChevronLeft :size="16" aria-hidden="true" />
          <span>{{ t('返回') }}</span>
        </Button>
        <h1 id="playlists-title" class="topbar-title">
          {{ selectedPlaylistId ? (playlistQuery.data.value?.name ?? t('歌单详情')) : t('歌单') }}
        </h1>
        <span v-if="!selectedPlaylistId && playlistsQuery.data.value?.length" class="topbar-meta">
          {{ playlistsQuery.data.value.length }}
        </span>
      </div>

      <div class="topbar-actions">
        <Button
          v-if="!selectedPlaylistId"
          size="sm"
          @click="createFormOpen = !createFormOpen"
        >
          <Plus :size="15" aria-hidden="true" />
          <span>{{ t('新建歌单') }}</span>
        </Button>
        <Button
          variant="ghost"
          size="icon-sm"
          :disabled="selectedPlaylistId ? playlistQuery.isFetching.value : playlistsQuery.isFetching.value"
          :aria-label="t('刷新')"
          :title="t('刷新')"
          @click="refreshCurrentView"
        >
          <RefreshCw
            :size="16"
            :class="{ 'icon-spin': selectedPlaylistId ? playlistQuery.isFetching.value : playlistsQuery.isFetching.value }"
            aria-hidden="true"
          />
        </Button>
      </div>
    </header>

    <template v-if="!selectedPlaylistId">
      <form v-if="createFormOpen" class="playlist-create" @submit.prevent="handleCreate">
        <div class="playlist-create-header">
          <h2>{{ t('新建歌单') }}</h2>
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            :aria-label="t('关闭')"
            @click="createFormOpen = false"
          >
            <X :size="15" aria-hidden="true" />
          </Button>
        </div>
        <div class="playlist-field">
          <Label for="new-playlist-name">{{ t('新歌单名称') }}</Label>
          <Input id="new-playlist-name" v-model="newName" maxlength="200" :placeholder="t('例如：夜间聆听')" />
        </div>
        <div class="playlist-create-footer">
          <div class="remember-row">
            <Checkbox
              id="include-current-queue"
              v-model="includeQueue"
              :disabled="player.queue.length === 0"
            />
            <Label for="include-current-queue">
              {{ t('包含当前队列（{count} 首，重复歌曲会保留）', { count: player.queue.length }) }}
            </Label>
          </div>
          <div class="flex items-center gap-2">
            <Button type="button" variant="outline" size="sm" @click="createFormOpen = false">
              {{ t('取消') }}
            </Button>
            <Button type="submit" size="sm" :disabled="busy || !newName.trim()">
              {{ t('创建歌单') }}
            </Button>
          </div>
        </div>
      </form>

      <p v-if="playlistsQuery.isPending.value" class="text-sm text-sonavi-muted" role="status">{{ t('正在读取歌单…') }}</p>
      <div v-else-if="playlistsQuery.isError.value" class="state-card" role="alert">
        <p>{{ t(playlistsQuery.error.value?.message ?? '歌单加载失败。') }}</p>
        <Button class="mt-4" size="sm" @click="playlistsQuery.refetch()">{{ t('重试') }}</Button>
      </div>
      <div v-else-if="playlistsQuery.data.value?.length === 0" class="empty-state">
        <span class="empty-state-icon" aria-hidden="true"><ListMusic :size="24" /></span>
        <p>{{ t('服务器中暂无歌单。') }}</p>
      </div>
      <div v-else class="playlist-grid">
        <button
          v-for="playlist in playlistsQuery.data.value"
          :key="playlist.id"
          type="button"
          class="playlist-card"
          @click="selectedPlaylistId = playlist.id"
        >
          <span class="playlist-card-art" aria-hidden="true">
            <ListMusic :size="44" />
            <span class="album-card-art-overlay">
              <Play :size="15" fill="currentColor" class="translate-x-[1px]" />
            </span>
          </span>
          <strong>{{ playlist.name }}</strong>
          <span>{{ t('{count} 首 · {visibility}', { count: playlist.songCount, visibility: t(playlist.public ? '公开' : '私有') }) }}</span>
        </button>
      </div>
    </template>

    <template v-else>
      <p v-if="playlistQuery.isPending.value" class="text-sm text-sonavi-muted" role="status">{{ t('正在读取歌单详情…') }}</p>
      <div v-else-if="playlistQuery.isError.value" class="state-card" role="alert">
        <p>{{ t(playlistQuery.error.value?.message ?? '歌单详情加载失败。') }}</p>
        <Button class="mt-4" size="sm" @click="playlistQuery.refetch()">{{ t('重试') }}</Button>
      </div>
      <template v-else-if="playlistQuery.data.value">
        <section class="detail-hero">
          <div class="detail-hero-cover" aria-hidden="true">
            <ListMusic :size="58" />
          </div>
          <div class="detail-hero-body">
            <span class="detail-hero-kicker">{{ t('歌单') }}</span>
            <h2 class="detail-hero-title">{{ playlistQuery.data.value.name }}</h2>
            <p class="detail-hero-stats">
              {{ playlistQuery.data.value.owner || t('当前账号') }} ·
              {{ t('{count} 首 · {visibility}', { count: playlistQuery.data.value.tracks.length, visibility: t(playlistQuery.data.value.public ? '公开' : '私有') }) }}
              <template v-if="playlistRuntime"> · {{ playlistRuntime }}</template>
            </p>
            <div class="detail-hero-actions">
              <Button
                :disabled="playlistQuery.data.value.tracks.length === 0"
                @click="playPlaylist(0)"
              >
                <Play :size="15" fill="currentColor" aria-hidden="true" />
                <span>{{ t('播放全部') }}</span>
              </Button>
              <Button
                variant="outline"
                class="btn-soft-accent"
                :disabled="busy || player.queue.length === 0"
                @click="handleAppendQueue"
              >
                <ListPlus :size="15" aria-hidden="true" />
                <span>{{ t('追加当前队列') }}</span>
              </Button>
              <Button
                variant="outline"
                @click="editorOpen = !editorOpen"
              >
                <Pencil :size="14" aria-hidden="true" />
                <span>{{ t(editorOpen ? '收起' : '编辑信息') }}</span>
              </Button>
              <Button
                variant="ghost"
                :disabled="busy"
                @click="handleDelete"
              >
                <Trash2 :size="14" aria-hidden="true" />
                <span>{{ t('删除歌单') }}</span>
              </Button>
            </div>
          </div>
        </section>

        <form v-if="editorOpen" class="playlist-editor" @submit.prevent="handleSaveMetadata">
          <div class="playlist-field">
            <Label for="playlist-name">{{ t('名称') }}</Label>
            <Input id="playlist-name" v-model="editName" maxlength="200" />
          </div>
          <div class="playlist-create-footer">
            <div class="remember-row">
              <Checkbox id="playlist-public" v-model="editPublic" />
              <Label for="playlist-public">{{ t('对服务器上的其他用户公开') }}</Label>
            </div>
            <div class="flex items-center gap-2">
              <Button type="button" variant="outline" size="sm" @click="editorOpen = false">
                {{ t('取消') }}
              </Button>
              <Button type="submit" size="sm" :disabled="busy || !editName.trim()">
                {{ t('保存信息') }}
              </Button>
            </div>
          </div>
        </form>

        <div v-if="playlistQuery.data.value.tracks.length === 0" class="empty-state">
          <span class="empty-state-icon" aria-hidden="true"><Music :size="24" /></span>
          <p>{{ t('这个歌单还没有歌曲。') }}</p>
        </div>
        <div v-else class="track-table-wrap">
          <div class="track-table-header" aria-hidden="true">
            <span />
            <span>{{ t('标题') }}</span>
            <span class="col-album">{{ t('专辑') }}</span>
            <span class="col-duration">{{ t('时长') }}</span>
            <span />
          </div>
          <ol class="track-table">
            <li
              v-for="(track, index) in playlistQuery.data.value.tracks"
              :key="`${index}:${track.id}`"
              class="track-row"
              :class="{ 'is-current': player.track?.id === track.id }"
            >
              <button
                type="button"
                class="track-thumb-btn"
                :aria-label="t('播放 {title}', { title: track.title })"
                @click="playPlaylistTrack(track, index)"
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

              <button type="button" class="track-title-btn" @click="playPlaylistTrack(track, index)">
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
                  :disabled="busy || playlistQuery.isFetching.value"
                  :aria-label="t('从歌单移除 {title}', { title: track.title })"
                  :title="t('移除')"
                  @click="handleRemove(index)"
                >
                  <Trash2 :size="15" aria-hidden="true" />
                </Button>
              </span>
            </li>
          </ol>
        </div>
      </template>
    </template>

    <p v-if="mutationStatus" class="mutation-status" role="status">{{ mutationStatus }}</p>
    <ConfirmationDialog
      v-model:open="deleteConfirmationOpen"
      :title="t('删除歌单“{name}”？', { name: playlistQuery.data.value?.name ?? '' })"
      :description="t('此操作会同步到服务器，删除后无法在 Sonavi 中撤销。')"
      :confirm-label="t('删除歌单')"
      :busy="busy"
      @confirm="confirmDelete"
    />
  </section>
</template>

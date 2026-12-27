<script setup lang="ts">
import { useQuery, useQueryClient } from '@tanstack/vue-query'
import { computed, ref, watch } from 'vue'
import { ListMusic } from '@lucide/vue'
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
import { Button } from './ui/button'
import { Checkbox } from './ui/checkbox'
import { Input } from './ui/input'
import { Label } from './ui/label'
import { t } from '../i18n'

const props = defineProps<{ sessionId: string; serverId: string }>()
const queryClient = useQueryClient()
const player = usePlayerStore()
const selectedPlaylistId = ref<string | null>(null)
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
  refetchOnWindowFocus: false
})
const playlistQuery = useQuery({
  queryKey: computed(() => ['playlist', props.sessionId, selectedPlaylistId.value]),
  queryFn: () => getPlaylist(props.sessionId, selectedPlaylistId.value ?? ''),
  enabled: computed(() => selectedPlaylistId.value !== null),
  staleTime: Number.POSITIVE_INFINITY,
  gcTime: Number.POSITIVE_INFINITY,
  refetchOnMount: false,
  refetchOnWindowFocus: false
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

async function refreshPlaylists(includeDetail = true): Promise<void> {
  await queryClient.invalidateQueries({ queryKey: ['playlists', props.sessionId] })
  if (includeDetail && selectedPlaylistId.value) {
    await queryClient.invalidateQueries({
      queryKey: ['playlist', props.sessionId, selectedPlaylistId.value]
    })
  }
}

async function runMutation(action: () => Promise<unknown>, successMessage: string): Promise<boolean> {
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
  ) await refreshPlaylists()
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
  if (!selectedPlaylistId.value) return
  if (
    await runMutation(
      () =>
        updatePlaylist({
          sessionId: props.sessionId,
          playlistId: selectedPlaylistId.value!,
          songIndexesToRemove: [index]
        }),
      '歌曲已从歌单移除。'
    )
  ) await refreshPlaylists()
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

function playPlaylist(): void {
  const tracks = playlistQuery.data.value?.tracks ?? []
  void player.replaceQueue(
    tracks,
    0,
    { sessionId: props.sessionId, serverId: props.serverId, accountId: props.sessionId },
    true
  )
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
    <div class="section-heading">
      <div>
        <p class="eyebrow">PLAYLISTS</p>
        <h1 id="playlists-title">{{ t(selectedPlaylistId ? '歌单详情' : '歌单') }}</h1>
        <p>{{ t('所有写操作直接同步服务器；权限不足时不会修改本地显示。') }}</p>
      </div>
      <div class="flex gap-2">
        <Button
          variant="outline"
          :disabled="selectedPlaylistId ? playlistQuery.isFetching.value : playlistsQuery.isFetching.value"
          @click="refreshCurrentView"
        >
          {{
            (selectedPlaylistId ? playlistQuery.isFetching.value : playlistsQuery.isFetching.value)
              ? t('正在刷新…')
              : t('刷新')
          }}
        </Button>
        <Button v-if="selectedPlaylistId" variant="outline" @click="selectedPlaylistId = null">{{ t('返回') }}</Button>
      </div>
    </div>

    <template v-if="!selectedPlaylistId">
      <form class="playlist-create" @submit.prevent="handleCreate">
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
          <Button type="submit" :disabled="busy || !newName.trim()">{{ t('创建歌单') }}</Button>
        </div>
      </form>

      <p v-if="playlistsQuery.isPending.value" class="mt-6 text-sm text-sonavi-muted" role="status">{{ t('正在读取歌单…') }}</p>
      <div v-else-if="playlistsQuery.isError.value" class="state-card" role="alert">
        <p>{{ t(playlistsQuery.error.value?.message ?? '歌单加载失败。') }}</p>
        <Button class="mt-4" size="sm" @click="playlistsQuery.refetch()">{{ t('重试') }}</Button>
      </div>
      <p v-else-if="playlistsQuery.data.value?.length === 0" class="mt-6 text-sm text-sonavi-muted">{{ t('服务器中暂无歌单。') }}</p>
      <div v-else class="playlist-grid">
        <button
          v-for="playlist in playlistsQuery.data.value"
          :key="playlist.id"
          type="button"
          class="playlist-card"
          @click="selectedPlaylistId = playlist.id"
        >
          <span class="playlist-card-icon" aria-hidden="true">
            <ListMusic :size="18" />
          </span>
          <strong>{{ playlist.name }}</strong>
          <span>{{ t('{count} 首 · {visibility}', { count: playlist.songCount, visibility: t(playlist.public ? '公开' : '私有') }) }}</span>
          <small>{{ playlist.owner || t('当前账号') }}</small>
        </button>
      </div>
    </template>

    <template v-else>
      <p v-if="playlistQuery.isPending.value" role="status">{{ t('正在读取歌单详情…') }}</p>
      <div v-else-if="playlistQuery.isError.value" class="state-card" role="alert">
        <p>{{ t(playlistQuery.error.value?.message ?? '歌单详情加载失败。') }}</p>
        <Button class="mt-4" size="sm" @click="playlistQuery.refetch()">{{ t('重试') }}</Button>
      </div>
      <template v-else-if="playlistQuery.data.value">
        <form class="playlist-editor" @submit.prevent="handleSaveMetadata">
          <div class="playlist-field">
            <Label for="playlist-name">{{ t('名称') }}</Label>
            <Input id="playlist-name" v-model="editName" maxlength="200" />
          </div>
          <div class="remember-row">
            <Checkbox id="playlist-public" v-model="editPublic" />
            <Label for="playlist-public">{{ t('对服务器上的其他用户公开') }}</Label>
          </div>
          <div class="flex flex-wrap gap-2">
            <Button type="submit" :disabled="busy || !editName.trim()">{{ t('保存信息') }}</Button>
            <Button type="button" variant="outline" :disabled="playlistQuery.data.value.tracks.length === 0" @click="playPlaylist">{{ t('播放全部') }}</Button>
            <Button type="button" variant="outline" :disabled="busy || player.queue.length === 0" @click="handleAppendQueue">{{ t('追加当前队列') }}</Button>
            <Button
              type="button"
              variant="ghost"
              :disabled="busy"
              @click="handleDelete"
            >
              {{ t('删除歌单') }}
            </Button>
          </div>
        </form>

        <p v-if="playlistQuery.data.value.tracks.length === 0" class="mt-8 text-sonavi-muted">{{ t('这个歌单还没有歌曲。') }}</p>
        <ol v-else class="track-results mt-8">
          <li v-for="(track, index) in playlistQuery.data.value.tracks" :key="`${index}:${track.id}`">
            <span class="min-w-0">
              <strong>{{ track.title }}</strong>
              <small>{{ track.artist }} · {{ track.album }}</small>
            </span>
            <Button variant="ghost" size="sm" :disabled="busy" @click="handleRemove(index)">{{ t('移除') }}</Button>
          </li>
        </ol>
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

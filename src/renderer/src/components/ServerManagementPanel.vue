<script setup lang="ts">
import { onMounted, ref, watch } from 'vue'
import { Plus } from '@lucide/vue'
import type {
  ConnectionSuccessResult,
  SavedConnectionProfile
} from '../../../shared/connection'
import {
  deleteSavedConnection,
  listSavedConnections
} from '../services/connection'
import { showErrorToast } from '../lib/notifications'
import ConfirmationDialog from './ConfirmationDialog.vue'
import { Button } from './ui/button'
import { t } from '../i18n'

const props = withDefaults(defineProps<{
  connection: ConnectionSuccessResult
  busy?: boolean
}>(), {
  busy: false
})

const emit = defineEmits<{
  add: []
  edit: [profile: SavedConnectionProfile]
  switch: [profileId: string]
}>()

const profiles = ref<SavedConnectionProfile[]>([])
const loading = ref(true)
const deletingId = ref<string | null>(null)
const switchCandidate = ref<SavedConnectionProfile | null>(null)
const deleteCandidate = ref<SavedConnectionProfile | null>(null)

async function refreshProfiles(): Promise<void> {
  loading.value = true
  try {
    profiles.value = await listSavedConnections()
  } catch {
    showErrorToast('无法读取已保存服务器，请重新启动 Sonavi。', {
      title: '服务器列表读取失败',
      id: 'server-management-list-error'
    })
  } finally {
    loading.value = false
  }
}

async function confirmDelete(): Promise<void> {
  const profile = deleteCandidate.value
  if (!profile || deletingId.value || profile.id === props.connection.profileId) return
  deletingId.value = profile.id
  try {
    if (!(await deleteSavedConnection(profile.id))) throw new Error('delete rejected')
    deleteCandidate.value = null
    await refreshProfiles()
  } catch {
    showErrorToast('无法删除已保存服务器；当前连接不能从这里删除。', {
      title: '删除失败',
      id: 'server-management-delete-error'
    })
  } finally {
    deletingId.value = null
  }
}

function confirmSwitch(): void {
  const profile = switchCandidate.value
  if (!profile || props.busy || profile.id === props.connection.profileId) return
  switchCandidate.value = null
  emit('switch', profile.id)
}

watch(() => props.connection.sessionId, () => { void refreshProfiles() })
onMounted(() => { void refreshProfiles() })
</script>

<template>
  <section class="server-management" aria-labelledby="server-management-title">
    <header class="echobox-topbar">
      <div class="topbar-leading">
        <h1 id="server-management-title" class="topbar-title">{{ t('服务器管理') }}</h1>
      </div>
      <div class="topbar-actions">
        <Button size="sm" :disabled="props.busy" @click="emit('add')">
          <Plus :size="15" aria-hidden="true" />
          <span>{{ t('添加服务器') }}</span>
        </Button>
      </div>
    </header>

    <section class="current-server" aria-labelledby="current-server-title">
      <div>
        <span class="server-status">{{ t('当前连接') }}</span>
        <h2 id="current-server-title">{{ props.connection.server.baseUrl }}</h2>
        <p>
          {{ props.connection.server.serverType ?? t('Subsonic 服务器') }}
          <template v-if="!props.connection.profileId"> · {{ t('本次会话未保存') }}</template>
        </p>
      </div>
    </section>

    <p v-if="loading" class="server-empty">{{ t('正在读取已保存服务器…') }}</p>
    <p v-else-if="profiles.length === 0" class="server-empty">
      {{ t('尚未保存服务器。点击“添加服务器”并勾选“记住我”。') }}
    </p>
    <ul v-else class="server-list">
      <li v-for="profile in profiles" :key="profile.id">
        <div class="server-copy">
          <div class="server-title-row">
            <strong>{{ profile.serverUrl }}</strong>
            <span v-if="profile.id === props.connection.profileId" class="server-status">{{ t('当前') }}</span>
            <span v-else-if="profile.isDefault" class="server-status is-muted">{{ t('默认') }}</span>
          </div>
          <span>{{ profile.username }}</span>
        </div>
        <div class="server-actions">
          <Button
            variant="outline"
            size="sm"
            :disabled="props.busy"
            :aria-label="t('编辑 {server} · {username}', { server: profile.serverUrl, username: profile.username })"
            @click="emit('edit', profile)"
          >
            {{ t('更新凭据') }}
          </Button>
          <Button
            v-if="profile.id !== props.connection.profileId"
            size="sm"
            :disabled="props.busy"
            :aria-label="t('切换到 {server} · {username}', { server: profile.serverUrl, username: profile.username })"
            @click="switchCandidate = profile"
          >
            {{ t('切换') }}
          </Button>
          <Button
            v-if="profile.id !== props.connection.profileId"
            variant="ghost"
            size="sm"
            :disabled="props.busy || deletingId !== null"
            :aria-label="t('删除 {server} · {username}', { server: profile.serverUrl, username: profile.username })"
            @click="deleteCandidate = profile"
          >
            {{ t('删除') }}
          </Button>
        </div>
      </li>
    </ul>

    <p class="server-note">
      {{ t('切换成功后旧连接、媒体句柄和查询缓存会失效；连接失败时仍保留当前会话。删除只作用于本机加密凭据，不修改服务器数据。') }}
    </p>

    <ConfirmationDialog
      :open="switchCandidate !== null"
      :title="t('切换服务器？')"
      :description="switchCandidate ? t('将切换到 {server}（{username}）。成功后会停止当前播放并加载目标服务器；连接失败时保留当前会话。', { server: switchCandidate.serverUrl, username: switchCandidate.username }) : ''"
      :confirm-label="t('确认切换')"
      :busy="props.busy"
      @update:open="(open) => { if (!open) switchCandidate = null }"
      @confirm="confirmSwitch"
    />
    <ConfirmationDialog
      :open="deleteCandidate !== null"
      :title="t('删除已保存服务器？')"
      :description="deleteCandidate ? t('将删除 {server} 的系统加密凭据，不会修改服务器数据。', { server: deleteCandidate.serverUrl }) : ''"
      :confirm-label="t('删除服务器')"
      :busy="deletingId !== null"
      @update:open="(open) => { if (!open) deleteCandidate = null }"
      @confirm="confirmDelete"
    />
  </section>
</template>

<style scoped>
.server-management {
  display: grid;
  gap: 20px;
}

.server-management-header,
.server-list li,
.server-actions,
.server-title-row {
  display: flex;
  align-items: center;
}

.server-management-header {
  align-items: flex-end;
  justify-content: space-between;
  gap: 20px;
}

.server-list li {
  justify-content: space-between;
  gap: 20px;
}

.server-management-header h1 {
  margin: 6px 0 0;
  font-size: clamp(26px, 3vw, 32px);
  font-weight: 680;
  letter-spacing: -0.03em;
  line-height: 1.15;
}

.server-management-header p:last-child {
  margin: 6px 0 0;
  color: var(--sonavi-text-secondary);
  font-size: 13px;
}

.current-server p,
.server-copy > span,
.server-note,
.server-empty {
  color: var(--sonavi-text-secondary);
  font-size: 13px;
}

.current-server,
.server-list li {
  padding: 16px 18px;
  border: 1px solid var(--sonavi-border);
  border-radius: var(--sonavi-card-radius);
  background: var(--sonavi-raised);
  box-shadow: var(--sonavi-shadow-xs);
}

.current-server {
  border-color: color-mix(in srgb, var(--sonavi-accent) 42%, var(--sonavi-border));
  background: linear-gradient(
    135deg,
    var(--sonavi-accent-subtle),
    color-mix(in srgb, var(--sonavi-raised) 92%, transparent)
  );
}

.current-server h2 {
  margin: 8px 0 4px;
  overflow-wrap: anywhere;
  font-size: 16px;
  font-weight: 640;
  letter-spacing: -0.015em;
}

.current-server p {
  margin: 0;
}

.server-list {
  display: grid;
  gap: 10px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.server-list li {
  transition: border-color 140ms ease, box-shadow 140ms ease;
}

.server-list li:hover {
  border-color: var(--sonavi-border-strong);
  box-shadow: var(--sonavi-shadow-sm);
}

.server-copy {
  display: grid;
  min-width: 0;
  gap: 3px;
}

.server-title-row {
  min-width: 0;
  gap: 8px;
}

.server-title-row strong {
  overflow: hidden;
  font-size: 14px;
  font-weight: 600;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.server-status {
  display: inline-flex;
  flex: 0 0 auto;
  align-items: center;
  padding: 2px 9px;
  border-radius: 9999px;
  color: var(--sonavi-accent);
  background: var(--sonavi-accent-subtle);
  font-size: 11px;
  font-weight: 650;
}

.server-status.is-muted {
  color: var(--sonavi-text-secondary);
  background: var(--sonavi-subtle);
}

.server-actions {
  flex: 0 0 auto;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: 8px;
}

.server-note {
  margin: 0;
  color: var(--sonavi-text-tertiary);
  font-size: 12px;
  line-height: 1.65;
}

@media (max-width: 760px) {
  .server-management-header,
  .server-list li {
    align-items: stretch;
    flex-direction: column;
  }

  .server-actions {
    justify-content: flex-start;
  }
}
</style>

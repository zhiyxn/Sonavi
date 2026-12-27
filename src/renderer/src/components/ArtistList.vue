<script setup lang="ts">
import { ChevronRight } from '@lucide/vue'
import type { ArtistSummary } from '../../../shared/library'
import { t } from '../i18n'

defineProps<{ artists: ArtistSummary[] }>()
const emit = defineEmits<{ select: [artist: ArtistSummary] }>()
</script>

<template>
  <ul class="artist-list" data-testid="artist-list" :aria-label="t('艺术家列表')">
    <li v-for="artist in artists" :key="artist.id">
      <button type="button" class="artist-list-row" @click="emit('select', artist)">
        <img
          v-if="artist.coverUrl"
          :src="artist.coverUrl"
          :alt="t('{name} 封面', { name: artist.name })"
          loading="lazy"
          decoding="async"
          fetchpriority="low"
        />
        <span v-else class="artist-monogram" aria-hidden="true">
          {{ artist.name.trim().slice(0, 1).toLocaleUpperCase() || '·' }}
        </span>
        <span class="min-w-0">
          <strong class="block truncate text-[14px] font-medium">{{ artist.name }}</strong>
          <small class="text-xs text-sonavi-muted">{{ t('{count} 张专辑', { count: artist.albumCount }) }}</small>
        </span>
        <ChevronRight :size="16" class="artist-chevron" aria-hidden="true" />
      </button>
    </li>
  </ul>
</template>

<style scoped>
.artist-list {
  overflow: visible;
  margin: 0;
  padding: 6px;
  border: 1px solid var(--sonavi-border);
  border-radius: var(--sonavi-card-radius);
  background: var(--sonavi-raised);
  box-shadow: var(--sonavi-shadow-xs);
  list-style: none;
}

.artist-list-row {
  display: grid;
  grid-template-columns: 44px minmax(0, 1fr) auto;
  gap: 14px;
  align-items: center;
  width: 100%;
  min-height: 62px;
  padding: 8px 12px;
  border: 0;
  border-radius: 10px;
  color: var(--sonavi-ink);
  text-align: left;
  background: transparent;
  cursor: pointer;
  transition: background-color 120ms ease;
}

.artist-list-row:hover {
  background: var(--sonavi-hover-surface);
}

.artist-list-row img,
.artist-monogram {
  width: 44px;
  height: 44px;
  border-radius: 50%;
}

.artist-list-row img {
  border: 1px solid var(--sonavi-border-subtle);
  object-fit: cover;
}

.artist-monogram {
  display: grid;
  place-items: center;
  color: var(--sonavi-accent);
  background: var(--sonavi-accent-subtle);
  font-size: 15px;
  font-weight: 650;
}

.artist-chevron {
  color: var(--sonavi-text-tertiary);
  transition: transform 120ms ease, color 120ms ease;
}

.artist-list-row:hover .artist-chevron {
  color: var(--sonavi-ink);
  transform: translateX(2px);
}
</style>

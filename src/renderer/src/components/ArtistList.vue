<script setup lang="ts">
import type { ArtistSummary } from '../../../shared/library'
import { t } from '../i18n'

defineProps<{ artists: ArtistSummary[] }>()
const emit = defineEmits<{ select: [artist: ArtistSummary] }>()
</script>

<template>
  <ul class="artist-gallery" data-testid="artist-list" :aria-label="t('艺术家列表')">
    <li v-for="artist in artists" :key="artist.id">
      <button type="button" class="artist-card" @click="emit('select', artist)">
        <span class="artist-avatar-wrap">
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
        </span>
        <strong>{{ artist.name }}</strong>
        <small>{{ t('{count} 张专辑', { count: artist.albumCount }) }}</small>
      </button>
    </li>
  </ul>
</template>

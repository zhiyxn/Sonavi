import { flushPromises, mount } from '@vue/test-utils'
import { QueryClient, VueQueryPlugin } from '@tanstack/vue-query'
import { createPinia } from 'pinia'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { SonaviApi } from '../../src/shared/application'

const notificationMocks = vi.hoisted(() => ({
  showErrorToast: vi.fn(),
  useErrorToast: vi.fn()
}))

vi.mock('../../src/renderer/src/lib/notifications', () => notificationMocks)

import PlaylistsPanel from '../../src/renderer/src/components/PlaylistsPanel.vue'

const SESSION_ID = '36e659a7-f0e6-4cb0-9a52-124f45d4befa'

afterEach(() => {
  vi.clearAllMocks()
  Reflect.deleteProperty(window, 'sonavi')
  document.body.innerHTML = ''
})

describe('歌单二次确认', () => {
  it.each([false, true])('删除后在最新详情返回前禁止按旧索引继续移除，刷新失败 = %s', async (failRefresh) => {
    const playlist = { id: 'p1', name: '位置测试', owner: 'demo', public: false, songCount: 3, duration: 30 }
    const songs = ['A', 'B', 'C']
    const detail = () => ({
      ok: true as const,
      value: {
        ...playlist,
        tracks: songs.map((id) => ({
          id, title: id, album: 'demo', artist: 'demo', duration: 10, starred: false,
          streamUrl: 'sonavi-media://media/demo',
          playback: { streamMode: 'original' as const, seekMode: 'native' as const, reason: 'demo' }
        }))
      }
    })
    let release = (): void => {}
    const delayed = new Promise<void>((resolve) => { release = resolve })
    const getPlaylist = vi.fn(async () => detail()).mockResolvedValueOnce(detail()).mockImplementationOnce(async () => {
      await delayed
      if (failRefresh) throw new Error('刷新失败')
      return detail()
    })
    const updatePlaylist = vi.fn<SonaviApi['library']['updatePlaylist']>(async (request) => {
      songs.splice(request.songIndexesToRemove![0]!, 1)
      return { ok: true, value: { changed: true } }
    })
    Object.defineProperty(window, 'sonavi', {
      configurable: true,
      value: { library: { listPlaylists: async () => ({ ok: true, value: [playlist] }), getPlaylist, updatePlaylist } }
    })
    const wrapper = mount(PlaylistsPanel, {
      props: { sessionId: SESSION_ID, serverId: 'https://music.example.com' },
      global: { plugins: [createPinia(), [VueQueryPlugin, { queryClient: new QueryClient({ defaultOptions: { queries: { retry: false } } }) }]] }
    })
    await flushPromises()
    await wrapper.findAll('button').find((button) => button.text().includes(playlist.name))!.trigger('click')
    await flushPromises()
    const removeB = () => wrapper.get('button[aria-label="从歌单移除 B"]')
    await wrapper.get('button[aria-label="从歌单移除 A"]').trigger('click')
    await flushPromises()
    expect(songs).toEqual(['B', 'C'])
    expect(removeB().attributes('disabled')).toBeDefined()
    await removeB().trigger('click')
    expect(updatePlaylist).toHaveBeenCalledTimes(1)
    release()
    await flushPromises()
    if (failRefresh) {
      expect(wrapper.find('button[aria-label="从歌单移除 B"]').exists()).toBe(false)
      await wrapper.get('[role="alert"] button').trigger('click')
      await flushPromises()
    }
    await removeB().trigger('click')
    await flushPromises()
    expect(songs).toEqual(['C'])
    wrapper.unmount()
  })

  it('取消时不删除，确认后才调用受限删除 API', async () => {
    const listPlaylists = vi.fn<SonaviApi['library']['listPlaylists']>().mockResolvedValue({
      ok: true,
      value: [{
        id: 'playlist-1',
        name: '待确认歌单',
        owner: 'listener',
        public: false,
        songCount: 0,
        duration: 0
      }]
    })
    const getPlaylist = vi.fn<SonaviApi['library']['getPlaylist']>().mockResolvedValue({
      ok: true,
      value: {
        id: 'playlist-1',
        name: '待确认歌单',
        owner: 'listener',
        public: false,
        songCount: 0,
        duration: 0,
        tracks: []
      }
    })
    const deletePlaylist = vi.fn<SonaviApi['library']['deletePlaylist']>().mockResolvedValue({
      ok: true,
      value: { changed: true }
    })
    Object.defineProperty(window, 'sonavi', {
      configurable: true,
      value: { library: { listPlaylists, getPlaylist, deletePlaylist } } as unknown as SonaviApi
    })
    const wrapper = mount(PlaylistsPanel, {
      props: { sessionId: SESSION_ID, serverId: 'https://music.example.com' },
      global: {
        plugins: [
          createPinia(),
          [VueQueryPlugin, {
            queryClient: new QueryClient({ defaultOptions: { queries: { retry: false } } })
          }]
        ]
      }
    })
    await flushPromises()
    const playlistButton = wrapper.findAll('button')
      .find((button) => button.text().includes('待确认歌单'))
    await playlistButton?.trigger('click')
    await flushPromises()

    const deleteButton = () => wrapper.findAll('button')
      .find((button) => button.text() === '删除歌单')
    await deleteButton()?.trigger('click')
    await flushPromises()
    expect(deletePlaylist).not.toHaveBeenCalled()
    const cancelButton = [...document.body.querySelectorAll('button')]
      .find((button) => button.textContent === '取消')
    expect(cancelButton).toBeDefined()
    cancelButton?.click()
    await flushPromises()
    expect(deletePlaylist).not.toHaveBeenCalled()

    await deleteButton()?.trigger('click')
    await flushPromises()
    expect(document.body.textContent).toContain('删除歌单“待确认歌单”？')
    const confirmButton = [...document.body.querySelectorAll('button')]
      .find((button) => button.textContent === '删除歌单')
    expect(confirmButton).toBeDefined()
    confirmButton?.click()
    await flushPromises()
    expect(deletePlaylist).toHaveBeenCalledWith({
      sessionId: SESSION_ID,
      playlistId: 'playlist-1'
    })
  })
})

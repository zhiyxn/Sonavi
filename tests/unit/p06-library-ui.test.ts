import { flushPromises, mount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { QueryClient, VueQueryPlugin } from '@tanstack/vue-query'
import { afterEach, describe, expect, it, vi } from 'vitest'
import FavoritesPanel from '../../src/renderer/src/components/FavoritesPanel.vue'
import LibraryPanel from '../../src/renderer/src/components/LibraryPanel.vue'
import PlaylistsPanel from '../../src/renderer/src/components/PlaylistsPanel.vue'
import type { SonaviApi } from '../../src/shared/application'
import {
  SetStarredRequestSchema,
  UpdatePlaylistRequestSchema
} from '../../src/shared/library-schema'

const SESSION_ID = '9f73bd9a-acde-4f0f-a3f6-3ddff7d09342'
const MEDIA_ID = 'efce40f2-b50d-4b85-8aa9-8c0a6803f205'

function mountWithPlugins(component: typeof FavoritesPanel | typeof PlaylistsPanel) {
  return mount(component, {
    props: { sessionId: SESSION_ID, serverId: 'https://music.example.com' },
    global: { plugins: [createPinia(), VueQueryPlugin] }
  })
}

afterEach(() => {
  vi.restoreAllMocks()
  Reflect.deleteProperty(window, 'sonavi')
})

describe('P06 收藏与歌单界面', () => {
  it('运行时拒绝空歌单更新、负索引和未知收藏类型', () => {
    expect(
      UpdatePlaylistRequestSchema.safeParse({
        sessionId: SESSION_ID,
        playlistId: 'playlist-1'
      }).success
    ).toBe(false)
    expect(
      UpdatePlaylistRequestSchema.safeParse({
        sessionId: SESSION_ID,
        playlistId: 'playlist-1',
        songIndexesToRemove: [-1]
      }).success
    ).toBe(false)
    expect(
      SetStarredRequestSchema.safeParse({
        sessionId: SESSION_ID,
        targetType: 'folder',
        targetId: 'unsafe',
        starred: true
      }).success
    ).toBe(false)
  })

  it('显示服务器收藏并通过受限 API 取消歌曲收藏', async () => {
    const setStarred = vi.fn<SonaviApi['library']['setStarred']>().mockResolvedValue({
      ok: true,
      value: { changed: true }
    })
    const listStarred = vi.fn<SonaviApi['library']['listStarred']>().mockResolvedValue({
      ok: true,
      value: {
        artists: [{ id: 'artist-1', name: '收藏艺术家', albumCount: 2, starred: true }],
        albums: [{
          id: 'album-1',
          name: '收藏专辑',
          artist: '收藏艺术家',
          songCount: 1,
          duration: 60,
          starred: true
        }],
        tracks: [
          {
            id: 'track-1',
            title: '收藏歌曲',
            artist: '艺术家',
            album: '专辑',
            duration: 60,
            streamUrl: `sonavi-media://media/${MEDIA_ID}`,
            playback: {
              streamMode: 'original',
              seekMode: 'native',
              reason: '测试原始音频。'
            },
            starred: true
          }
        ]
      }
    })
    Object.defineProperty(window, 'sonavi', {
      configurable: true,
      value: { library: { listStarred, setStarred } } as unknown as SonaviApi
    })

    const wrapper = mountWithPlugins(FavoritesPanel)
    await flushPromises()
    expect(wrapper.text()).toContain('收藏歌曲')
    const unstarArtist = wrapper.get('button[aria-label="取消收藏 收藏艺术家"]')
    const unstarAlbum = wrapper.get('button[aria-label="取消收藏 收藏专辑"]')
    expect(unstarArtist.find('svg').exists()).toBe(true)
    expect(unstarAlbum.find('svg').exists()).toBe(true)
    const unstar = wrapper.get('button[aria-label="取消收藏 收藏歌曲"]')
    expect(unstar.find('svg').exists()).toBe(true)
    expect(unstar.text()).toBe('')
    await unstar.trigger('click')
    await flushPromises()

    expect(setStarred).toHaveBeenCalledWith({
      sessionId: SESSION_ID,
      targetType: 'track',
      targetId: 'track-1',
      starred: false
    })
  })

  it('收藏读取失败时不执行默认自动重试，只保留用户重试入口', async () => {
    const listStarred = vi.fn<SonaviApi['library']['listStarred']>().mockResolvedValue({
      ok: false,
      error: { code: 'network', message: '收藏正文读取超时', retryable: true }
    })
    Object.defineProperty(window, 'sonavi', {
      configurable: true,
      value: { library: { listStarred } } as unknown as SonaviApi
    })
    const wrapper = mount(FavoritesPanel, {
      props: { sessionId: SESSION_ID, serverId: 'https://music.example.com' },
      global: {
        plugins: [
          createPinia(),
          [VueQueryPlugin, {
            queryClient: new QueryClient({
              defaultOptions: { queries: { retry: 3, retryDelay: 0 } }
            })
          }]
        ]
      }
    })

    await vi.waitFor(() => expect(wrapper.text()).toContain('收藏正文读取超时'))

    expect(listStarred).toHaveBeenCalledTimes(1)
  })

  it('创建空歌单并等待服务器列表刷新', async () => {
    const listPlaylists = vi.fn<SonaviApi['library']['listPlaylists']>().mockResolvedValue({
      ok: true,
      value: []
    })
    const createPlaylist = vi.fn<SonaviApi['library']['createPlaylist']>().mockResolvedValue({
      ok: true,
      value: { changed: true }
    })
    Object.defineProperty(window, 'sonavi', {
      configurable: true,
      value: { library: { listPlaylists, createPlaylist } } as unknown as SonaviApi
    })

    const wrapper = mountWithPlugins(PlaylistsPanel)
    await flushPromises()
    const newPlaylistButton = wrapper.findAll('button').find((button) => button.text().includes('新建歌单'))
    expect(newPlaylistButton).toBeDefined()
    await newPlaylistButton!.trigger('click')
    await flushPromises()
    await wrapper.get('input[placeholder="例如：夜间聆听"]').setValue('  夜间聆听  ')
    await wrapper.get('form').trigger('submit')
    await flushPromises()

    expect(createPlaylist).toHaveBeenCalledWith({
      sessionId: SESSION_ID,
      name: '夜间聆听',
      songIds: []
    })
    expect(wrapper.text()).toContain('歌单已创建')
  })

  it('歌单列表与详情读取失败时不执行默认自动重试，只保留用户重试入口', async () => {
    const listPlaylists = vi
      .fn<SonaviApi['library']['listPlaylists']>()
      .mockResolvedValueOnce({
        ok: false,
        error: { code: 'network', message: '歌单列表读取超时', retryable: true }
      })
      .mockResolvedValueOnce({
        ok: true,
        value: [
          {
            id: 'pl-large',
            name: '超大歌单',
            owner: 'alice',
            public: false,
            songCount: 3000,
            duration: 600000
          }
        ]
      })
    const getPlaylist = vi.fn<SonaviApi['library']['getPlaylist']>().mockResolvedValue({
      ok: false,
      error: { code: 'network', message: '歌单详情读取超时', retryable: true }
    })
    Object.defineProperty(window, 'sonavi', {
      configurable: true,
      value: { library: { listPlaylists, getPlaylist } } as unknown as SonaviApi
    })

    const wrapper = mount(PlaylistsPanel, {
      props: { sessionId: SESSION_ID, serverId: 'https://music.example.com' },
      global: {
        plugins: [
          createPinia(),
          [VueQueryPlugin, {
            queryClient: new QueryClient({
              defaultOptions: { queries: { retry: 3, retryDelay: 0 } }
            })
          }]
        ]
      }
    })

    await vi.waitFor(() => expect(wrapper.text()).toContain('歌单列表读取超时'))
    expect(listPlaylists).toHaveBeenCalledTimes(1)

    await wrapper.get('[role="alert"] button').trigger('click')
    await vi.waitFor(() => expect(wrapper.text()).toContain('超大歌单'))
    expect(listPlaylists).toHaveBeenCalledTimes(2)

    await wrapper.get('button.playlist-card').trigger('click')
    await vi.waitFor(() => expect(wrapper.text()).toContain('歌单详情读取超时'))
    expect(getPlaylist).toHaveBeenCalledTimes(1)
  })
})

describe('音乐库错误恢复', () => {
  it('专辑详情失败后显示原因并允许原地重试', async () => {
    const listAlbums = vi.fn<SonaviApi['library']['listAlbums']>().mockResolvedValue({
      ok: true,
      value: { items: [], nextOffset: 0, hasMore: false }
    })
    const getAlbum = vi.fn<SonaviApi['library']['getAlbum']>()
      .mockResolvedValueOnce({
        ok: false,
        error: { code: 'network', message: '专辑请求暂时失败', retryable: true }
      })
      .mockResolvedValueOnce({
        ok: true,
        value: {
          id: 'album-1',
          name: '恢复后的专辑',
          artist: 'Sonavi Artist',
          duration: 60,
          songCount: 0,
          tracks: [],
          starred: false
        }
      })
    Object.defineProperty(window, 'sonavi', {
      configurable: true,
      value: { library: { listAlbums, getAlbum } } as unknown as SonaviApi
    })

    const wrapper = mount(LibraryPanel, {
      props: {
        sessionId: SESSION_ID,
        serverId: 'https://music.example.com',
        serverName: '测试服务器',
        listType: 'newest',
        title: '最近添加',
        selectedAlbumId: 'album-1'
      },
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

    expect(wrapper.text()).toContain('专辑请求暂时失败')
    await wrapper.get('[role="alert"] button').trigger('click')
    await flushPromises()

    expect(getAlbum).toHaveBeenCalledTimes(2)
    expect(wrapper.text()).toContain('恢复后的专辑')
  })
})

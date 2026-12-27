import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { QueryClient, VueQueryPlugin } from '@tanstack/vue-query'
import { createPinia } from 'pinia'
import type { Plugin } from 'vue'
import { afterEach, describe, expect, it, vi } from 'vitest'
import ArtistsPanel from '../../src/renderer/src/components/ArtistsPanel.vue'
import LibraryPanel from '../../src/renderer/src/components/LibraryPanel.vue'
import MusicPanel from '../../src/renderer/src/components/MusicPanel.vue'
import { listAlbums, searchLibrary } from '../../src/renderer/src/services/library'

vi.mock('../../src/renderer/src/services/library', () => ({
  getAlbum: vi.fn(),
  getArtist: vi.fn(),
  listAlbums: vi.fn(),
  searchLibrary: vi.fn(),
  setStarred: vi.fn()
}))

const SESSION_ID = 'c1a3b589-7763-4fc6-8d52-cad7a11986bb'

function result(overrides: Record<string, unknown> = {}) {
  return {
    artists: [],
    albums: [],
    tracks: [],
    artistNextOffset: 0,
    albumNextOffset: 0,
    trackNextOffset: 0,
    artistHasMore: false,
    albumHasMore: false,
    trackHasMore: false,
    ...overrides
  }
}

function globalOptions() {
  const queryPlugin: [Plugin, { queryClient: QueryClient }] = [VueQueryPlugin, {
    queryClient: new QueryClient({ defaultOptions: { queries: { retry: false } } })
  }]
  return {
    plugins: [
      createPinia(),
      queryPlugin
    ]
  }
}

enableAutoUnmount(afterEach)

afterEach(() => {
  vi.clearAllMocks()
})

describe('音乐库内嵌搜索与服务端分页', () => {
  it('音乐页以空查询分页浏览歌曲，并只在显式提交后切换关键词', async () => {
    vi.mocked(searchLibrary).mockImplementation(async (request) => result({
      tracks: [{
        id: `track-${request.trackOffset}`,
        title: request.query || '全部歌曲',
        artist: 'Sonavi Artist',
        album: 'Sonavi Album',
        duration: 120,
        streamUrl: 'sonavi-media://media/11111111-1111-4111-8111-111111111111',
        playback: { streamMode: 'original', seekMode: 'native', reason: '测试' },
        starred: false
      }],
      trackNextOffset: request.trackOffset + request.trackCount,
      trackHasMore: request.trackOffset === 0
    }))
    const wrapper = mount(MusicPanel, {
      props: { sessionId: SESSION_ID, serverId: 'https://music.example.com' },
      global: globalOptions()
    })
    await flushPromises()
    expect(wrapper.get('header').classes()).toContain('echobox-topbar')
    expect(wrapper.get('form').classes()).toContain('topbar-search')
    expect(wrapper.get('button[aria-label="收藏 全部歌曲"]').find('svg').exists()).toBe(true)

    expect(searchLibrary).toHaveBeenLastCalledWith(expect.objectContaining({
      query: '',
      artistCount: 0,
      albumCount: 0,
      trackCount: 500,
      trackOffset: 0
    }), expect.any(AbortSignal))

    const input = wrapper.get('input[type="search"]')
    await input.setValue('明确搜索')
    await flushPromises()
    expect(searchLibrary).toHaveBeenCalledTimes(1)
    await wrapper.get('form').trigger('submit')
    await flushPromises()
    expect(searchLibrary).toHaveBeenLastCalledWith(expect.objectContaining({
      query: '明确搜索',
      trackOffset: 0
    }), expect.any(AbortSignal))

    await wrapper.get('[data-testid="music-pagination"] [data-slot="pagination-next"]')
      .trigger('click')
    await flushPromises()
    expect(searchLibrary).toHaveBeenLastCalledWith(expect.objectContaining({
      query: '明确搜索',
      trackOffset: 30
    }), expect.any(AbortSignal))
  })

  it('服务器返回空的后继页时仍保留上一页入口', async () => {
    vi.mocked(searchLibrary).mockImplementation(async (request) => result({
      tracks: request.trackOffset === 0
        ? [{
            id: 'track-0',
            title: '第一页歌曲',
            artist: 'Sonavi Artist',
            album: 'Sonavi Album',
            duration: 120,
            streamUrl: 'sonavi-media://media/11111111-1111-4111-8111-111111111111',
            playback: { streamMode: 'original', seekMode: 'native', reason: '测试' },
            starred: false
          }]
        : [],
      trackNextOffset: request.trackOffset + (request.trackOffset === 0 ? 1 : 0),
      trackHasMore: request.trackOffset === 0
    }))
    const wrapper = mount(MusicPanel, {
      props: { sessionId: SESSION_ID, serverId: 'https://music.example.com' },
      global: globalOptions()
    })
    await flushPromises()

    await wrapper.get('[data-testid="music-pagination"] [data-slot="pagination-next"]')
      .trigger('click')
    await flushPromises()

    expect(wrapper.text()).toContain('音乐库中暂无歌曲')
    const previous = wrapper.get(
      '[data-testid="music-pagination"] [data-slot="pagination-previous"]'
    )
    expect(previous.attributes('data-disabled')).toBeUndefined()
  })

  it('音乐页按 500 首分块拉取，块内翻页不发额外请求，临近块尾按实际返回数预取直到空列表', async () => {
    const makeTracks = (start: number, count: number) =>
      Array.from({ length: count }, (_, idx) => ({
        id: `track-${start + idx}`,
        title: `歌曲 #${start + idx + 1}`,
        artist: 'Sonavi Artist',
        album: 'Sonavi Album',
        duration: 180,
        streamUrl: 'sonavi-media://media/11111111-1111-4111-8111-111111111111',
        playback: { streamMode: 'original', seekMode: 'native', reason: '测试' },
        starred: false
      }))

    // 模拟服务器将单页上限裁切为 200 首、第 2 批返回 150 首、第 3 批返回空列表
    vi.mocked(searchLibrary).mockImplementation(async (request) => {
      if (request.trackOffset === 0) {
        const tracks = makeTracks(0, 200)
        return result({
          tracks,
          trackNextOffset: 200,
          trackHasMore: false
        })
      }
      if (request.trackOffset === 200) {
        const tracks = makeTracks(200, 150)
        return result({
          tracks,
          trackNextOffset: 350,
          trackHasMore: false
        })
      }
      return result({
        tracks: [],
        trackNextOffset: request.trackOffset,
        trackHasMore: false
      })
    })

    const wrapper = mount(MusicPanel, {
      props: { sessionId: SESSION_ID, serverId: 'https://music.example.com' },
      global: globalOptions()
    })
    await flushPromises()

    expect(searchLibrary).toHaveBeenCalledTimes(1)
    expect(searchLibrary).toHaveBeenLastCalledWith(
      expect.objectContaining({
        query: '',
        trackOffset: 0,
        trackCount: 500,
        artistCount: 0,
        albumCount: 0
      }),
      expect.any(AbortSignal)
    )
    expect(wrapper.text()).toContain('歌曲 #1')
    expect(wrapper.text()).toContain('歌曲 #30')

    // 翻到第 2、3、4 页均命中本地块缓存，不产生额外网络请求
    const nextButton = () =>
      wrapper.get('[data-testid="music-pagination"] [data-slot="pagination-next"]')
    await nextButton().trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('歌曲 #31')
    expect(searchLibrary).toHaveBeenCalledTimes(1)

    await nextButton().trigger('click')
    await flushPromises()
    await nextButton().trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('歌曲 #91')
    expect(searchLibrary).toHaveBeenCalledTimes(1)

    // 翻到第 5 页（距离已加载的 7 页仅差 2 页），按实际返回条数 200 自动静默预取下一块
    await nextButton().trigger('click')
    await flushPromises()
    expect(searchLibrary).toHaveBeenCalledTimes(2)
    expect(searchLibrary).toHaveBeenLastCalledWith(
      expect.objectContaining({
        query: '',
        trackOffset: 200,
        trackCount: 500
      }),
      expect.any(AbortSignal)
    )

    // 继续翻至末尾触发 offset=350 空列表确认，总计 350 首共 12 页，末页下一页禁用
    for (let step = 0; step < 7; step += 1) {
      await nextButton().trigger('click')
      await flushPromises()
    }
    expect(searchLibrary).toHaveBeenCalledTimes(3)
    expect(searchLibrary).toHaveBeenLastCalledWith(
      expect.objectContaining({
        query: '',
        trackOffset: 350,
        trackCount: 500
      }),
      expect.any(AbortSignal)
    )
    expect(wrapper.text()).toContain('歌曲 #331')
    expect(wrapper.text()).toContain('歌曲 #350')
    expect(nextButton().attributes('disabled')).toBeDefined()
  }, 15_000)

  it('服务器忽略 songOffset 重复返回相同歌曲时停止无限分页且不产生重复曲目', async () => {
    const repeatedTracks = Array.from({ length: 60 }, (_, idx) => ({
      id: `dup-${idx}`,
      title: `重复曲目 ${idx + 1}`,
      artist: 'Sonavi Artist',
      album: 'Sonavi Album',
      duration: 180,
      streamUrl: 'sonavi-media://media/11111111-1111-4111-8111-111111111111',
      playback: { streamMode: 'original', seekMode: 'native', reason: '测试' },
      starred: false
    }))
    vi.mocked(searchLibrary).mockImplementation(async (request) =>
      result({
        tracks: repeatedTracks,
        trackNextOffset: request.trackOffset + repeatedTracks.length,
        trackHasMore: false
      })
    )

    const wrapper = mount(MusicPanel, {
      props: { sessionId: SESSION_ID, serverId: 'https://music.example.com' },
      global: globalOptions()
    })
    await flushPromises()

    // 60 首共 2 页；第 1 页距离末尾 <= 2 页会触发一次探测，返回完全重复 ID 后立即终止
    expect(searchLibrary).toHaveBeenCalledTimes(2)
    await wrapper.get('[data-testid="music-pagination"] [data-slot="pagination-next"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('重复曲目 60')
    expect(
      wrapper
        .get('[data-testid="music-pagination"] [data-slot="pagination-next"]')
        .attributes('disabled')
    ).toBeDefined()
  })

  it('专辑页保留字母列表，并在提交搜索后切换为专辑限定结果', async () => {
    vi.mocked(listAlbums).mockResolvedValue({ items: [], nextOffset: 30, hasMore: false })
    vi.mocked(searchLibrary).mockResolvedValue(result())
    const wrapper = mount(LibraryPanel, {
      props: {
        sessionId: SESSION_ID,
        serverId: 'https://music.example.com',
        serverName: '测试服务器',
        listType: 'alphabeticalByName',
        title: '全部专辑',
        selectedAlbumId: null
      },
      global: globalOptions()
    })
    await flushPromises()
    expect(wrapper.get('header').classes()).toContain('echobox-topbar')
    expect(wrapper.get('form').classes()).toContain('topbar-search')

    expect(listAlbums).toHaveBeenCalledOnce()
    expect(searchLibrary).not.toHaveBeenCalled()
    await wrapper.get('input[placeholder="搜索专辑"]').setValue('石与琥珀')
    await wrapper.get('form').trigger('submit')
    await flushPromises()
    expect(searchLibrary).toHaveBeenLastCalledWith(expect.objectContaining({
      query: '石与琥珀',
      artistCount: 0,
      albumCount: 30,
      trackCount: 0
    }), expect.any(AbortSignal))
  })

  it('艺术家页用空查询和 artistOffset 服务端分页，并支持艺术家限定搜索', async () => {
    vi.mocked(searchLibrary).mockImplementation(async (request) => result({
      artists: [{
        id: `artist-${request.artistOffset}`,
        name: request.query || '全部艺术家',
        albumCount: 1,
        starred: false
      }],
      artistNextOffset: request.artistOffset + request.artistCount,
      artistHasMore: request.artistOffset === 0
    }))
    const wrapper = mount(ArtistsPanel, {
      props: { sessionId: SESSION_ID, selectedArtistId: null },
      global: globalOptions()
    })
    await flushPromises()
    expect(wrapper.get('header').classes()).toContain('echobox-topbar')
    expect(wrapper.get('form').classes()).toContain('topbar-search')

    expect(searchLibrary).toHaveBeenLastCalledWith(expect.objectContaining({
      query: '',
      artistOffset: 0,
      artistCount: 50,
      albumCount: 0,
      trackCount: 0
    }), expect.any(AbortSignal))

    await wrapper.get('[data-testid="artists-pagination"] [data-slot="pagination-next"]')
      .trigger('click')
    await flushPromises()
    expect(searchLibrary).toHaveBeenLastCalledWith(expect.objectContaining({
      artistOffset: 50
    }), expect.any(AbortSignal))

    await wrapper.get('input[placeholder="搜索艺术家"]').setValue('声波旅人')
    await wrapper.get('form').trigger('submit')
    await flushPromises()
    expect(searchLibrary).toHaveBeenLastCalledWith(expect.objectContaining({
      query: '声波旅人',
      artistOffset: 0
    }), expect.any(AbortSignal))
  })
})

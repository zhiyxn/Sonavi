import { describe, expect, it, vi } from 'vitest'
import { SearchRequestSchema } from '../../src/shared/library-schema'
import { LibraryService } from '../../src/main/services/library-service'
import { MediaHandleRegistry } from '../../src/main/services/media-handle-registry'
import type { ConnectionService } from '../../src/main/services/connection-service'
import type { OpenSubsonicClient } from '../../src/main/services/opensubsonic/client'

const SESSION_ID = '9f73bd9a-acde-4f0f-a3f6-3ddff7d09342'

describe('LibraryService 搜索生命周期', () => {
  it('只允许当前会话以匹配的 requestId 中止活动搜索', async () => {
    let requestStarted: (() => void) | undefined
    const started = new Promise<void>((resolve) => {
      requestStarted = resolve
    })
    const search3 = vi.fn(
      (...parameters: Parameters<OpenSubsonicClient['search3']>) =>
        new Promise<Awaited<ReturnType<OpenSubsonicClient['search3']>>>((_resolve, reject) => {
          const signal = parameters[4]
          signal?.addEventListener(
            'abort',
            () => reject(new DOMException('Search cancelled', 'AbortError')),
            { once: true }
          )
          requestStarted?.()
        })
    )
    const connectionService = {
      getSession: (sessionId: string) =>
        sessionId === SESSION_ID
          ? {
              sessionId,
              credential: {
                serverUrl: 'https://music.example.com',
                username: 'listener',
                password: 'secret'
              }
            }
          : null
    } as unknown as ConnectionService
    const service = new LibraryService(
      connectionService,
      { search3 } as unknown as OpenSubsonicClient,
      new MediaHandleRegistry()
    )
    const requestId = '813489b6-8df7-4708-98ae-8dc3b7b14d22'
    const pending = service.search({
      sessionId: SESSION_ID,
      requestId,
      query: '跨平台',
      artistOffset: 0,
      albumOffset: 0,
      trackOffset: 0,
      artistCount: 25,
      albumCount: 25,
      trackCount: 25
    })

    await started
    expect(service.cancelSearch('c6593ec1-803d-4a66-98a4-71730047c6f4', requestId)).toBe(false)
    expect(service.cancelSearch(SESSION_ID, '89cfb53e-2b4d-4bb8-8732-8c492ef1668f')).toBe(false)
    expect(service.cancelSearch(SESSION_ID, requestId)).toBe(true)
    await expect(pending).resolves.toMatchObject({
      ok: false,
      error: { code: 'network', retryable: true }
    })
    expect(service.cancelSearch(SESSION_ID, requestId)).toBe(false)
  })

  it('分别传递专辑与歌曲偏移量并返回各自的下一页状态', async () => {
    const search3 = vi.fn().mockResolvedValue({
      artists: [],
      albums: [
        { id: 'album-1', name: '专辑一', artist: 'Sonavi', songCount: 1, duration: 60, starred: false },
        { id: 'album-2', name: '专辑二', artist: 'Sonavi', songCount: 1, duration: 60, starred: false }
      ],
      tracks: [
        { id: 'track-1', title: '歌曲一', artist: 'Sonavi', album: '专辑一', duration: 60, starred: false }
      ]
    })
    const connectionService = {
      getSession: (sessionId: string) => sessionId === SESSION_ID
        ? {
            sessionId,
            credential: {
              serverUrl: 'https://music.example.com',
              username: 'listener',
              password: 'secret'
            }
          }
        : null
    } as unknown as ConnectionService
    const service = new LibraryService(
      connectionService,
      { search3 } as unknown as OpenSubsonicClient,
      new MediaHandleRegistry()
    )

    await expect(service.search({
      sessionId: SESSION_ID,
      requestId: '813489b6-8df7-4708-98ae-8dc3b7b14d22',
      query: '分页',
      artistOffset: 10,
      albumOffset: 25,
      trackOffset: 50,
      artistCount: 2,
      albumCount: 2,
      trackCount: 2
    })).resolves.toMatchObject({
      ok: true,
      value: {
        artistNextOffset: 10,
        albumNextOffset: 27,
        trackNextOffset: 51,
        artistHasMore: false,
        albumHasMore: true,
        trackHasMore: false
      }
    })
    expect(search3).toHaveBeenCalledWith(
      'https://music.example.com',
      'listener',
      'secret',
      {
        query: '分页',
        artistOffset: 10,
        albumOffset: 25,
        trackOffset: 50,
        artistCount: 2,
        albumCount: 2,
        trackCount: 2
      },
      expect.any(AbortSignal)
    )
  })

  it('search3 允许单次最多请求 500 条并按实际返回数量累加偏移量', async () => {
    const validRequest = SearchRequestSchema.parse({
      sessionId: SESSION_ID,
      requestId: '813489b6-8df7-4708-98ae-8dc3b7b14d22',
      query: '',
      artistOffset: 0,
      albumOffset: 0,
      trackOffset: 1000,
      artistCount: 0,
      albumCount: 0,
      trackCount: 500
    })
    expect(validRequest.trackCount).toBe(500)
    expect(() =>
      SearchRequestSchema.parse({
        ...validRequest,
        trackCount: 501
      })
    ).toThrow()

    const search3 = vi.fn().mockResolvedValue({
      artists: [],
      albums: [],
      tracks: Array.from({ length: 200 }, (_, index) => ({
        id: `track-${1000 + index}`,
        title: `歌曲 ${1000 + index}`,
        artist: 'Sonavi',
        album: '大曲库',
        duration: 180,
        starred: false
      }))
    })
    const connectionService = {
      getSession: (sessionId: string) =>
        sessionId === SESSION_ID
          ? {
              sessionId,
              credential: {
                serverUrl: 'https://music.example.com',
                username: 'listener',
                password: 'secret'
              }
            }
          : null
    } as unknown as ConnectionService
    const service = new LibraryService(
      connectionService,
      { search3 } as unknown as OpenSubsonicClient,
      new MediaHandleRegistry()
    )

    await expect(service.search(validRequest)).resolves.toMatchObject({
      ok: true,
      value: {
        trackNextOffset: 1200,
        trackHasMore: false
      }
    })
  })
})

describe('LibraryService P06 写操作', () => {
  function createService(clientOverrides: Partial<OpenSubsonicClient>): LibraryService {
    const connectionService = {
      getSession: (sessionId: string) =>
        sessionId === SESSION_ID
          ? {
              sessionId,
              credential: {
                serverUrl: 'https://music.example.com',
                username: 'listener',
                password: 'secret'
              }
            }
          : null
    } as unknown as ConnectionService
    return new LibraryService(
      connectionService,
      clientOverrides as OpenSubsonicClient,
      new MediaHandleRegistry()
    )
  }

  it('为收藏和歌单歌曲创建当前会话的不透明媒体句柄', async () => {
    const client = {
      getStarred2: vi.fn().mockResolvedValue({
        artists: [{ id: 'artist-1', name: '艺术家', albumCount: 1, starred: true }],
        albums: [{ id: 'album-1', name: '专辑', artist: '艺术家', songCount: 1, duration: 60, starred: true }],
        tracks: [{ id: 'track-1', title: '歌曲', artist: '艺术家', album: '专辑', duration: 60, starred: true }]
      }),
      getPlaylist: vi.fn().mockResolvedValue({
        id: 'playlist-1',
        name: '歌单',
        owner: 'listener',
        public: false,
        songCount: 2,
        duration: 120,
        tracks: [
          { id: 'track-1', title: '歌曲', artist: '艺术家', album: '专辑', duration: 60, starred: false },
          { id: 'track-1', title: '歌曲', artist: '艺术家', album: '专辑', duration: 60, starred: false }
        ]
      })
    }
    const service = createService(client)

    await expect(service.listStarred(SESSION_ID)).resolves.toMatchObject({
      ok: true,
      value: { tracks: [{ id: 'track-1', streamUrl: expect.stringMatching(/^sonavi-media:/) }] }
    })
    await expect(service.getPlaylist(SESSION_ID, 'playlist-1')).resolves.toMatchObject({
      ok: true,
      value: {
        tracks: [
          { id: 'track-1', streamUrl: expect.stringMatching(/^sonavi-media:/) },
          { id: 'track-1', streamUrl: expect.stringMatching(/^sonavi-media:/) }
        ]
      }
    })
  })

  it('只在有效会话中调用收藏与歌单写端点', async () => {
    const setStarred = vi.fn().mockResolvedValue(undefined)
    const createPlaylist = vi.fn().mockResolvedValue(undefined)
    const updatePlaylist = vi.fn().mockResolvedValue(undefined)
    const deletePlaylist = vi.fn().mockResolvedValue(undefined)
    const service = createService({ setStarred, createPlaylist, updatePlaylist, deletePlaylist })

    await expect(service.setStarred(SESSION_ID, 'album', 'album-1', true)).resolves.toEqual({
      ok: true,
      value: { changed: true }
    })
    await service.createPlaylist(SESSION_ID, '重复歌曲', ['track-1', 'track-1'])
    await service.updatePlaylist(SESSION_ID, 'playlist-1', {
      songIdsToAdd: ['track-1'],
      songIndexesToRemove: [1]
    })
    await service.deletePlaylist(SESSION_ID, 'playlist-1')

    expect(createPlaylist).toHaveBeenCalledWith(
      'https://music.example.com',
      'listener',
      'secret',
      '重复歌曲',
      ['track-1', 'track-1']
    )
    expect(updatePlaylist).toHaveBeenCalledOnce()
    expect(deletePlaylist).toHaveBeenCalledOnce()
    await expect(
      service.setStarred('c6593ec1-803d-4a66-98a4-71730047c6f4', 'album', 'album-1', true)
    ).resolves.toMatchObject({ ok: false, error: { code: 'not-connected' } })
    expect(setStarred).toHaveBeenCalledOnce()
  })
})

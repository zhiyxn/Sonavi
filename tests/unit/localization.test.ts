import { readFile, readdir } from 'node:fs/promises'
import { describe, expect, it } from 'vitest'
import { DesktopPreferencesSchema } from '../../src/shared/desktop-schema'
import { hasEnglishTranslation, translate } from '../../src/shared/localization'
import { getActiveLanguage, setActiveLanguage, t } from '../../src/renderer/src/i18n'

describe('P28 双语字典与 renderer 翻译覆盖', () => {
  it('桌面偏好只接受简体中文和英文', () => {
    const base = { closeAction: 'hide', theme: 'system', checkUpdatesOnStartup: true, volume: 1 }
    expect(DesktopPreferencesSchema.parse({ ...base, language: 'zh-CN' }).language).toBe('zh-CN')
    expect(DesktopPreferencesSchema.parse({ ...base, language: 'en-US' }).language).toBe('en-US')
    expect(() => DesktopPreferencesSchema.parse({ ...base, language: 'fr-FR' })).toThrow()
  })

  it('共享字典支持插值并以中文为稳定源文案', () => {
    expect(translate('zh-CN', '设置')).toBe('设置')
    expect(translate('en-US', '设置')).toBe('Settings')
    expect(translate('en-US', '第 {page} 页', { page: 3 })).toBe('Page 3')
  })

  it('renderer 切换语言时立即更新文案和文档语言', () => {
    setActiveLanguage('en-US')
    expect(getActiveLanguage()).toBe('en-US')
    expect(t('设置')).toBe('Settings')
    expect(document.documentElement.lang).toBe('en-US')

    setActiveLanguage('zh-CN')
    expect(t('设置')).toBe('设置')
  })

  it('renderer 中所有中文 t() 字面量都有英文翻译', async () => {
    const paths = (await readdir('src/renderer/src', { recursive: true }))
      .filter((path) => path.endsWith('.ts') || path.endsWith('.vue'))
    const missing = new Set<string>()
    for (const path of paths) {
      const source = await readFile(`src/renderer/src/${path}`, 'utf8')
      for (const match of source.matchAll(/\bt\('([^']*[\u3400-\u9fff][^']*)'/g)) {
        if (!hasEnglishTranslation(match[1]!)) missing.add(match[1]!)
      }
    }
    expect([...missing]).toEqual([])
  })

  it('原生后端新增播放与队列错误文案均具备英文翻译', () => {
    const backendMessages = [
      '音频流响应超时。',
      '音频流加载失败，请检查网络和服务器。',
      '音频缓冲超时。',
      '音频传输中断，请重试。',
      '无法解析音频格式。',
      '无法恢复播放位置，请从头播放。',
      '音频传输或解码中断，请重试。',
      '无法清除保存的队列，请重试。',
      '原始音频解码失败，已切换至 MP3 兼容转码。',
      '音频运行时或会话不可用，请重新连接服务器。',
      '无法创建音频请求，请重新连接服务器。'
    ]
    for (const message of backendMessages) {
      expect(hasEnglishTranslation(message), message).toBe(true)
    }
  })
})

import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { afterEach, describe, expect, it } from 'vitest'

const baseCss = readFileSync(
  resolve(process.cwd(), 'src/renderer/src/styles/base.css'),
  'utf8'
)
const tokensCss = readFileSync(
  resolve(process.cwd(), 'src/renderer/src/styles/tokens.css'),
  'utf8'
)

function relativeLuminance(hex: string): number {
  const channels = hex.match(/[0-9a-f]{2}/gi)?.map((channel) => Number.parseInt(channel, 16) / 255)
  if (!channels || channels.length !== 3) throw new Error(`Invalid color: ${hex}`)
  const [red, green, blue] = channels.map((channel) =>
    channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4
  ) as [number, number, number]
  return 0.2126 * red + 0.7152 * green + 0.0722 * blue
}

function contrastRatio(first: string, second: string): number {
  const firstLuminance = relativeLuminance(first)
  const secondLuminance = relativeLuminance(second)
  return (Math.max(firstLuminance, secondLuminance) + 0.05) /
    (Math.min(firstLuminance, secondLuminance) + 0.05)
}

afterEach(() => {
  document.body.replaceChildren()
  document.head.replaceChildren()
})

describe('可点击控件样式', () => {
  it('可用按钮显示小手，禁用按钮显示不可操作光标', () => {
    const style = document.createElement('style')
    style.textContent = baseCss
    document.head.append(style)
    const enabled = document.createElement('button')
    const disabled = document.createElement('button')
    disabled.disabled = true
    document.body.append(enabled, disabled)

    expect(getComputedStyle(enabled).cursor).toBe('pointer')
    expect(getComputedStyle(disabled).cursor).toBe('not-allowed')
  })

  it('队列当前歌曲标题使用跨明暗主题的正文色', () => {
    const style = document.createElement('style')
    style.textContent = baseCss
    document.head.append(style)
    const rules = [...(style.sheet?.cssRules ?? [])] as CSSStyleRule[]
    const currentTitleRule = rules.find(
      (rule) => rule.selectorText === '.queue-panel li.current .queue-track strong'
    )

    expect(currentTitleRule?.style.color).toBe('var(--sonavi-chrome-text)')
  })

  it('连接输入框使用主题背景而不是固定白色', () => {
    const style = document.createElement('style')
    style.textContent = baseCss
    document.head.append(style)
    const rules = [...(style.sheet?.cssRules ?? [])] as CSSStyleRule[]
    const inputRule = rules.find((rule) => rule.selectorText === '.connection-form > input')

    expect(inputRule?.style.color).toBe('var(--sonavi-ink)')
    expect(inputRule?.style.background).toBe('var(--sonavi-canvas)')
  })

  it('EchoBox 顶栏吸顶且艺术家画廊使用工作区自然流滚动', () => {
    const style = document.createElement('style')
    style.textContent = baseCss
    document.head.append(style)
    const rules = [...(style.sheet?.cssRules ?? [])] as CSSStyleRule[]
    const workspaceRule = rules.find((rule) => rule.selectorText === '.workspace-artists-list')
    const topbarRule = rules.find((rule) => rule.selectorText === '.echobox-topbar')
    const galleryRule = rules.find((rule) => rule.selectorText === '.artist-gallery')

    expect(workspaceRule).toBeUndefined()
    expect(topbarRule?.style.position).toBe('sticky')
    expect(topbarRule?.style.top).toBe('0px')
    expect(galleryRule?.style.overflow).toBe('visible')
  })

  it('专辑封面容器固定 1:1 尺寸且工作区关闭滚动锚定以防切页回流乱跳', () => {
    const style = document.createElement('style')
    style.textContent = baseCss
    document.head.append(style)
    const rules = [...(style.sheet?.cssRules ?? [])] as CSSStyleRule[]
    const workspaceRule = rules.find((rule) => rule.selectorText === '.workspace')
    const artRule = rules.find((rule) => rule.selectorText === '.album-card-art')

    expect(workspaceRule?.style.overflowAnchor).toBe('none')
    expect(artRule?.style.display).toBe('block')
    expect(artRule?.style.width).toBe('100%')
    expect(artRule?.style.aspectRatio).toBe('1 / 1')
  })

  it('歌词保留滚动能力但隐藏会随自动定位闪动的视觉滚动条', () => {
    const style = document.createElement('style')
    style.textContent = baseCss
    document.head.append(style)
    const rules = [...(style.sheet?.cssRules ?? [])] as CSSStyleRule[]
    const lyricsRule = rules.find((rule) => rule.selectorText === '.lyrics-lines')
    const webkitRule = rules.find(
      (rule) => rule.selectorText === '.lyrics-lines::-webkit-scrollbar'
    )

    expect(lyricsRule?.style.scrollbarWidth).toBe('none')
    expect(lyricsRule?.style.overflowY).toBe('auto')
    expect(webkitRule?.style.display).toBe('none')
  })

  it('同步歌词高亮使用跨明暗主题可读的强调色', () => {
    const style = document.createElement('style')
    style.textContent = baseCss
    document.head.append(style)
    const rules = [...(style.sheet?.cssRules ?? [])] as CSSStyleRule[]
    const activeLyricsRule = rules.find(
      (rule) => rule.selectorText === '.lyrics-lines.synced li.active'
    )

    expect(activeLyricsRule?.style.color).toBe('var(--sonavi-accent)')
    expect(activeLyricsRule?.style.fontWeight).toBe('650')

    const darkTokens = tokensCss.match(/:root\[data-theme="dark"\]\s*\{([\s\S]*?)\}/)?.[1] ?? ''
    const accent = darkTokens.match(/--sonavi-accent:\s*(#[0-9a-f]{6})/i)?.[1]
    const panel = darkTokens.match(/--sonavi-chrome-raised:\s*(#[0-9a-f]{6})/i)?.[1]
    expect(accent).toBeDefined()
    expect(panel).toBeDefined()
    expect(contrastRatio(accent!, panel!)).toBeGreaterThanOrEqual(4.5)
  })
})

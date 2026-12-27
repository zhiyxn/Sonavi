export const GET_NETWORK_SETTINGS_CHANNEL = 'sonavi:network:get-settings' as const
export const UPDATE_NETWORK_SETTINGS_CHANNEL = 'sonavi:network:update-settings' as const
export const LIST_NETWORK_DIAGNOSTICS_CHANNEL = 'sonavi:network:list-diagnostics' as const
export const EXPORT_NETWORK_DIAGNOSTICS_CHANNEL = 'sonavi:network:export-diagnostics' as const
export const CREATE_TRANSCODE_SEEK_CHANNEL = 'sonavi:network:create-transcode-seek' as const
export const REPORT_PLAYBACK_BUFFER_CHANNEL = 'sonavi:network:report-playback-buffer' as const

export type PlaybackPolicyMode = 'original' | 'compatible' | 'automatic'
export type ProxyMode = 'system' | 'direct' | 'manual'
export type PlaybackStreamMode = 'original' | 'transcode'
export type PlaybackSeekMode = 'native' | 'transcode-offset' | 'unavailable'

export interface PlaybackPolicy {
  mode: PlaybackPolicyMode
  maxBitRate: 128 | 192 | 256 | 320
}

export interface ProxyPolicy {
  mode: ProxyMode
  manualUrl?: string | undefined
}

export interface NetworkSettings {
  playback: PlaybackPolicy
  proxy: ProxyPolicy
}

export interface NetworkSettingsUpdateResult {
  settings: NetworkSettings
  connectionsReset: boolean
  playbackChanged: boolean
}

export type DiagnosticStage =
  | 'api'
  | 'cover'
  | 'audio-original'
  | 'audio-transcode'
  | 'audio-decode'
  | 'audio-output'
  | 'playback-buffer'
  | 'desktop-lifecycle'

export type PlaybackBufferEvent = 'buffer-start' | 'buffer-end'

export type DiagnosticEvent =
  | PlaybackBufferEvent
  | 'decode-ready'
  | 'transcode-fallback'
  | 'auto-recovery'
  | 'device-rebuild'
  | 'window-closed-background'
  | 'window-recreated'
  | 'system-suspend'
  | 'system-resume'
  | 'proxy-reset'

export type DiagnosticErrorCategory =
  | 'none'
  | 'network'
  | 'certificate'
  | 'http-authentication'
  | 'http-forbidden'
  | 'http-status'
  | 'server-response'
  | 'unexpected-content'
  | 'broken-stream'
  | 'decode'
  | 'audio-device'
  | 'cancelled'
  | 'timeout'

export interface NetworkDiagnosticEntry {
  id: string
  timestamp: string
  stage: DiagnosticStage
  proxyMode: ProxyMode
  /** 请求的协议端点名或原生模块名（如 search3、stream、symphonia、cpal），不含 URL 与参数。 */
  operation?: string | undefined
  /** 仅包含白名单化后的非敏感上下文（分页参数或采样率/声道等纯数字参数）。 */
  requestContext?: string | undefined
  /** 当前查询的尝试序号。 */
  attempt?: number | undefined
  /** 不含曲目身份、路径或设备名的受限生命周期/播放诊断事件。 */
  event?: DiagnosticEvent | undefined
  status?: number | undefined
  contentType?: string | undefined
  /** 从请求开始到收到响应头的毫秒数；不包含 URL 或身份信息。 */
  responseHeadersMs?: number | undefined
  /** 已读取的响应正文字节数；不保存正文内容。 */
  responseBytes?: number | undefined
  /** 进入封面调度器到取得并发槽位的毫秒数。 */
  queueMs?: number | undefined
  /** 取得调度槽位后等待并读取上游响应的毫秒数。 */
  upstreamMs?: number | undefined
  errorCategory: DiagnosticErrorCategory
  errorName?: string | undefined
  errorDetail?: string | undefined
  durationMs: number
  recommendation: string
}

export interface ExportDiagnosticsResult {
  exported: boolean
  cancelled: boolean
}

export interface TranscodeSeekRequest {
  sessionId: string
  trackId: string
  timeOffset: number
}

export interface PlaybackBufferDiagnosticRequest {
  event: PlaybackBufferEvent
  durationMs: number
}

export type TranscodeSeekResult =
  | { ok: true; streamUrl: string; timelineOffset: number }
  | { ok: false; message: string }

export interface NetworkApi {
  getSettings: () => Promise<NetworkSettings>
  updateSettings: (settings: NetworkSettings) => Promise<NetworkSettingsUpdateResult>
  listDiagnostics: () => Promise<NetworkDiagnosticEntry[]>
  exportDiagnostics: () => Promise<ExportDiagnosticsResult>
  reportPlaybackBuffer: (request: PlaybackBufferDiagnosticRequest) => Promise<void>
  createTranscodeSeek: (request: TranscodeSeekRequest) => Promise<TranscodeSeekResult>
}

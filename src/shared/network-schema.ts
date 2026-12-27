import { z } from 'zod'
import type {
  ExportDiagnosticsResult,
  NetworkDiagnosticEntry,
  NetworkSettings,
  NetworkSettingsUpdateResult,
  PlaybackBufferDiagnosticRequest,
  TranscodeSeekRequest,
  TranscodeSeekResult
} from './network'
import { MediaUrlSchema, ResourceIdSchema, SessionIdSchema } from './library-schema'

export const PlaybackPolicySchema = z.object({
  mode: z.enum(['original', 'compatible', 'automatic']),
  maxBitRate: z.union([z.literal(128), z.literal(192), z.literal(256), z.literal(320)])
})

export const ProxyPolicySchema = z
  .object({
    mode: z.enum(['system', 'direct', 'manual']),
    manualUrl: z.string().trim().max(2048).optional()
  })
  .superRefine(({ mode, manualUrl }, context) => {
    if (mode === 'manual' && !manualUrl) {
      context.addIssue({ code: 'custom', path: ['manualUrl'], message: '手动代理需要地址。' })
    }
  })

export const NetworkSettingsSchema = z.object({
  playback: PlaybackPolicySchema,
  proxy: ProxyPolicySchema
}) satisfies z.ZodType<NetworkSettings>

export const NetworkSettingsUpdateResultSchema = z.object({
  settings: NetworkSettingsSchema,
  connectionsReset: z.boolean(),
  playbackChanged: z.boolean()
}) satisfies z.ZodType<NetworkSettingsUpdateResult>

export const NetworkDiagnosticEntrySchema = z.object({
  id: z.string().uuid(),
  timestamp: z.string().datetime(),
  stage: z.enum([
    'api',
    'cover',
    'audio-original',
    'audio-transcode',
    'audio-decode',
    'audio-output',
    'playback-buffer',
    'desktop-lifecycle'
  ]),
  proxyMode: z.enum(['system', 'direct', 'manual']),
  operation: z.string().min(1).max(64).optional(),
  requestContext: z.string().min(1).max(160).optional(),
  attempt: z.number().int().min(1).max(20).optional(),
  event: z
    .enum([
      'buffer-start',
      'buffer-end',
      'decode-ready',
      'transcode-fallback',
      'auto-recovery',
      'device-rebuild',
      'window-closed-background',
      'window-recreated',
      'system-suspend',
      'system-resume',
      'proxy-reset'
    ])
    .optional(),
  status: z.number().int().min(100).max(599).optional(),
  contentType: z.string().max(200).optional(),
  responseHeadersMs: z.number().int().min(0).max(3_600_000).optional(),
  responseBytes: z.number().int().min(0).max(1024 * 1024 * 1024).optional(),
  queueMs: z.number().int().min(0).max(3_600_000).optional(),
  upstreamMs: z.number().int().min(0).max(3_600_000).optional(),
  errorCategory: z.enum([
    'none',
    'network',
    'certificate',
    'http-authentication',
    'http-forbidden',
    'http-status',
    'server-response',
    'unexpected-content',
    'broken-stream',
    'decode',
    'audio-device',
    'cancelled',
    'timeout'
  ]),
  errorName: z.string().max(64).optional(),
  errorDetail: z.string().max(200).optional(),
  durationMs: z.number().int().nonnegative(),
  recommendation: z.string().min(1).max(500)
}) satisfies z.ZodType<NetworkDiagnosticEntry>

export const NetworkDiagnosticsSchema = z.array(NetworkDiagnosticEntrySchema).max(200)

export const ExportDiagnosticsResultSchema = z.object({
  exported: z.boolean(),
  cancelled: z.boolean()
}) satisfies z.ZodType<ExportDiagnosticsResult>

export const PlaybackBufferDiagnosticRequestSchema = z
  .object({
    event: z.enum(['buffer-start', 'buffer-end']),
    durationMs: z.number().finite().int().min(0).max(3_600_000)
  })
  .strict()
  .superRefine(({ event, durationMs }, context) => {
    if (event === 'buffer-start' && durationMs !== 0) {
      context.addIssue({
        code: 'custom',
        path: ['durationMs'],
        message: '缓冲开始事件的持续时间必须为 0。'
      })
    }
  }) satisfies z.ZodType<PlaybackBufferDiagnosticRequest>

export const TranscodeSeekRequestSchema = z.object({
  sessionId: SessionIdSchema,
  trackId: ResourceIdSchema,
  timeOffset: z.number().finite().int().min(0).max(86_400)
}) satisfies z.ZodType<TranscodeSeekRequest>

export const TranscodeSeekResultSchema = z.discriminatedUnion('ok', [
  z.object({ ok: z.literal(true), streamUrl: MediaUrlSchema, timelineOffset: z.number().nonnegative() }),
  z.object({ ok: z.literal(false), message: z.string().min(1).max(500) })
]) satisfies z.ZodType<TranscodeSeekResult>

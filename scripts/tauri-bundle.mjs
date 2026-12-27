import { createHash } from 'node:crypto'
import { appendFileSync, copyFileSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

const ROOT = resolve(process.cwd())
// CI 使用 release-ci profile 打包，产物在 src-tauri/target/<target>/release-ci/bundle；
// 本地默认 release，由 workflow 的 SONAVI_BUILD_PROFILE 环境变量传入。
const BUILD_PROFILE = process.env.SONAVI_BUILD_PROFILE || 'release'
if (!/^[A-Za-z0-9_-]+$/.test(BUILD_PROFILE)) {
  throw new Error(`Invalid SONAVI_BUILD_PROFILE: ${BUILD_PROFILE}`)
}
const TARGETS = [
  { packageTarget: 'win-x64', extension: 'exe', bundleDir: 'nsis' },
  { packageTarget: 'mac-x64', extension: 'dmg', bundleDir: 'dmg' },
  { packageTarget: 'mac-arm64', extension: 'dmg', bundleDir: 'dmg' }
]

function readVersions() {
  const pkg = JSON.parse(readFileSync(join(ROOT, 'package.json'), 'utf8'))
  const tauriConf = JSON.parse(readFileSync(join(ROOT, 'src-tauri', 'tauri.conf.json'), 'utf8'))
  const cargoToml = readFileSync(join(ROOT, 'src-tauri', 'Cargo.toml'), 'utf8')
  const cargoMatch = cargoToml.match(/^version\s*=\s*"([^"]+)"/m)
  if (!cargoMatch) {
    throw new Error('Could not read version from src-tauri/Cargo.toml')
  }
  const versions = {
    packageJson: String(pkg.version ?? ''),
    tauriConf: String(tauriConf.version ?? ''),
    cargoToml: cargoMatch[1]
  }
  if (
    !versions.packageJson ||
    versions.packageJson !== versions.tauriConf ||
    versions.packageJson !== versions.cargoToml
  ) {
    throw new Error(
      `Version mismatch: package.json=${versions.packageJson}, tauri.conf.json=${versions.tauriConf}, Cargo.toml=${versions.cargoToml}`
    )
  }
  return versions.packageJson
}

function sha256File(filePath) {
  const hash = createHash('sha256')
  hash.update(readFileSync(filePath))
  return hash.digest('hex')
}

function formatMiB(bytes) {
  return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`
}

function validateTag(tag) {
  const version = readVersions()
  if (!/^v\d+\.\d+\.\d+(-rc\.\d+)?$/.test(tag)) {
    throw new Error(`Invalid release tag format: ${tag}`)
  }
  const expectedTag = `v${version}`
  if (tag !== expectedTag) {
    throw new Error(`Tag ${tag} does not match project version ${expectedTag}`)
  }
  console.log(`Validated release tag ${tag} across package.json, tauri.conf.json, and Cargo.toml`)
}

function verifyBundle(rustTarget, packageTarget, outDir) {
  const version = readVersions()
  const targetMeta = TARGETS.find((item) => item.packageTarget === packageTarget)
  if (!targetMeta) {
    throw new Error(`Unsupported package target: ${packageTarget}`)
  }

  const bundleRoot = join(
    ROOT,
    'src-tauri',
    'target',
    rustTarget,
    BUILD_PROFILE,
    'bundle',
    targetMeta.bundleDir
  )
  const files = readdirSync(bundleRoot)
    .filter((name) => name.toLowerCase().endsWith(`.${targetMeta.extension}`))
    .sort()

  if (files.length === 0) {
    throw new Error(`No .${targetMeta.extension} bundle found in ${bundleRoot}`)
  }

  const sourcePath = join(bundleRoot, files[0])
  const size = statSync(sourcePath).size
  if (size <= 0) {
    throw new Error(`Bundle is empty: ${sourcePath}`)
  }

  const sha256 = sha256File(sourcePath)
  const canonicalName = `Sonavi-${version}-${packageTarget}.${targetMeta.extension}`

  if (outDir) {
    const destDir = resolve(ROOT, outDir)
    mkdirSync(destDir, { recursive: true })
    copyFileSync(sourcePath, join(destDir, canonicalName))
  }

  const summaryLine = `| ${packageTarget} | \`${canonicalName}\` | ${formatMiB(size)} (${size} B) | \`${sha256}\` |\n`
  console.log(`Verified ${canonicalName}: ${formatMiB(size)} (${size} B), sha256=${sha256}`)

  const stepSummary = process.env.GITHUB_STEP_SUMMARY
  if (stepSummary) {
    appendFileSync(
      stepSummary,
      `### Tauri Bundle (${packageTarget})\n\n| Target | File | Size | SHA-256 |\n| --- | --- | --- | --- |\n${summaryLine}\n`,
      'utf8'
    )
  }
}

function collectRelease(inputDir, outputDir) {
  const version = readVersions()
  const srcRoot = resolve(ROOT, inputDir)
  const dstRoot = resolve(ROOT, outputDir)
  mkdirSync(dstRoot, { recursive: true })

  const checksumLines = []
  for (const target of TARGETS) {
    const fileName = `Sonavi-${version}-${target.packageTarget}.${target.extension}`
    const sourcePath = join(srcRoot, fileName)
    const size = statSync(sourcePath).size
    if (size <= 0) {
      throw new Error(`Missing or empty release artifact: ${sourcePath}`)
    }
    const destPath = join(dstRoot, fileName)
    copyFileSync(sourcePath, destPath)
    checksumLines.push(`${sha256File(destPath)}  ${fileName}`)
  }

  writeFileSync(join(dstRoot, 'SHA256SUMS.txt'), `${checksumLines.join('\n')}\n`, 'utf8')
  console.log(`Prepared ${TARGETS.length} release bundles and SHA256SUMS.txt in ${dstRoot}`)
}

const [command, ...args] = process.argv.slice(2)
switch (command) {
  case 'validate-tag':
    validateTag(args[0] ?? process.env.SONAVI_RELEASE_TAG ?? '')
    break
  case 'verify':
    verifyBundle(args[0] ?? '', args[1] ?? '', args[2])
    break
  case 'collect':
    collectRelease(args[0] ?? 'release-assets', args[1] ?? 'release-upload')
    break
  default:
    throw new Error(`Unknown command: ${command ?? '(none)'}`)
}

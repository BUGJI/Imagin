/**
 * 图片 URL 构造。
 * Windows / Android 上自定义协议映射为 http://<scheme>.localhost，其余平台为 <scheme>://localhost。
 * 这个前缀由后端 get_app_info 返回，避免前端硬编码平台差异。
 */
let protocolBase = 'http://imagin.localhost'

export function setProtocolBase(base: string): void {
  protocolBase = base.replace(/\/+$/, '')
}

export function imageUrl(
  rootId: number,
  rel: string,
  kind: 'thumb' | 'orig',
  version: number | string,
): string {
  const encoded = rel.split('/').map(encodeURIComponent).join('/')
  return `${protocolBase}/${rootId}/${kind}/${encoded}?v=${version}`
}

// @ts-check
// 消息里的附件（`docs/ip/m2-spec.md` D-51）：控制台显示文件名、类型和大小，图片能预览，文件能下载。
// 这里只放不碰 DOM 的小函数，方便单独测；画附件在 app.js。

/** @typedef {import('./types/Attachment').Attachment} Attachment */

/** 能在控制台里直接预览的图片类型：主机按内容认出来的就这几种（`attachments.rs` 的 `sniff`）。 */
const PREVIEW_IMAGES = new Set(['image/png', 'image/jpeg', 'image/gif', 'image/webp']);

/** @param {string} mime */
export function isPreviewImage(mime) {
  return PREVIEW_IMAGES.has(mime);
}

/** 大小：1023 B、1.5 KB、3.0 MB。 @param {number} bytes */
export function formatBytes(bytes) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

/** 给人看的类型：图片、PDF、Word 文档、文字，其余的叫“文件”。 @param {string} mime */
export function kindLabel(mime) {
  if (mime.startsWith('image/')) return '图片';
  if (mime === 'application/pdf') return 'PDF';
  if (mime === 'application/vnd.openxmlformats-officedocument.wordprocessingml.document') return 'Word 文档';
  if (mime.startsWith('text/')) return '文字';
  return '文件';
}

/** 一个附件的说明：`季报.pdf · PDF · 2.0 KB`。 @param {Attachment} a */
export function describe(a) {
  return `${a.name} · ${kindLabel(a.mime)} · ${formatBytes(a.bytes)}`;
}

/** base64 还原成字节。 @param {string} b64 */
export function decodeBase64(b64) {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

/**
 * 预览图用的 data: 地址（控制台的 CSP 只放行 `img-src 'self' data:`）。不是能预览的图片时为 null，
 * 免得把别的类型当图片塞进页面。
 * @param {string} mime @param {string} b64
 */
export function imageDataUrl(mime, b64) {
  return isPreviewImage(mime) ? `data:${mime};base64,${b64}` : null;
}

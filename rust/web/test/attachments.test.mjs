// 消息附件的小函数（D-51）。在 rust/web 下运行：node --test test/*.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';

import { decodeBase64, describe, formatBytes, imageDataUrl, isPreviewImage, kindLabel } from '../src/attachments.js';

test('大小和类型写成人看得懂的', () => {
  assert.equal(formatBytes(1023), '1023 B');
  assert.equal(formatBytes(1536), '1.5 KB');
  assert.equal(formatBytes(3 * 1024 * 1024), '3.0 MB');
  assert.equal(kindLabel('image/png'), '图片');
  assert.equal(kindLabel('application/pdf'), 'PDF');
  assert.equal(kindLabel('application/vnd.openxmlformats-officedocument.wordprocessingml.document'), 'Word 文档');
  assert.equal(kindLabel('text/markdown'), '文字');
  assert.equal(kindLabel('application/octet-stream'), '文件');
  assert.equal(describe({ id: 'a1', name: '季报.pdf', mime: 'application/pdf', bytes: 2048 }), '季报.pdf · PDF · 2.0 KB');
});

test('只有主机认得出的几种图片能预览，别的不当图片塞进页面', () => {
  for (const m of ['image/png', 'image/jpeg', 'image/gif', 'image/webp']) assert.ok(isPreviewImage(m), m);
  for (const m of ['image/svg+xml', 'text/html', 'application/pdf']) assert.ok(!isPreviewImage(m), m);
  assert.equal(imageDataUrl('image/png', 'iVBO'), 'data:image/png;base64,iVBO');
  assert.equal(imageDataUrl('text/html', 'PGgxPg=='), null);
});

test('base64 还原成原来的字节', () => {
  assert.deepEqual([...decodeBase64('AAEC/w==')], [0, 1, 2, 255]);
  assert.equal(new TextDecoder().decode(decodeBase64('6KaB54K5')), '要点');
});

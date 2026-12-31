import { after, before, beforeEach, test } from 'node:test';
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { mkdir, mkdtemp, readFile, rm } from 'node:fs/promises';
import { createServer } from 'node:net';
import { resolve } from 'node:path';
import { inflateSync } from 'node:zlib';
import { chromium, webkit, devices } from 'playwright';
import AxeBuilder from '@axe-core/playwright';

const A11Y = '[data-sendly-ui]';
let server, browser, origin, temporary, dataDir;

async function freePort() {
  const probe = createServer();
  probe.listen(0, '127.0.0.1');
  await once(probe, 'listening');
  const port = probe.address().port;
  await new Promise((done) => probe.close(done));
  return port;
}
async function waitForServer() {
  for (let attempt = 0; attempt < 100; attempt++) {
    if (server.exitCode !== null) throw new Error('server exited during startup');
    try {
      if ((await fetch(`${origin}/healthz`)).ok) return;
    } catch {
      /* startup */
    }
    await new Promise((done) => setTimeout(done, 50));
  }
  throw new Error('server startup timeout');
}
async function newPage(options = {}) {
  const context = await browser.newContext({
    viewport: { width: 1280, height: 1100 },
    ...options,
  });
  const page = await context.newPage();
  return { context, page };
}
async function waitForText(page, text, timeout = 30000) {
  await page.waitForFunction(
    ({ selector, expected }) =>
      (document.querySelector(selector)?.textContent || '').includes(expected),
    { selector: A11Y, expected: text },
    { timeout },
  );
}
async function waitForTextGone(page, text, timeout = 10000) {
  await page.waitForFunction(
    ({ selector, expected }) =>
      !(document.querySelector(selector)?.textContent || '').includes(expected),
    { selector: A11Y, expected: text },
    { timeout },
  );
}
async function waitForTitle(page, title, timeout = 10000) {
  await page.waitForFunction((expected) => document.title === expected, title, { timeout });
}
async function a11yText(page) {
  return page.evaluate((selector) => document.querySelector(selector)?.textContent || '', A11Y);
}
async function waitForRole(page, role, name, timeout = 30000) {
  const locator = page.getByRole(role, { name, exact: true }).first();
  await locator.waitFor({ state: 'attached', timeout });
  return locator;
}
async function waitForNoRole(page, role, name) {
  await page.waitForFunction(
    ({ role, name }) => {
      const mirrors = document.querySelectorAll('[data-sendly-ui]');
      if (!mirrors.length) return true;
      const nodes = [...document.querySelectorAll(`[role="${role}"]`)];
      return !nodes.some((node) => (node.getAttribute('aria-label') || node.textContent || '').trim() === name);
    },
    { role, name },
    { timeout: 10000 },
  );
}
async function ensureVisible(page, locator) {
  await locator.waitFor({ state: 'attached' });
  const viewport = page.viewportSize();
  for (let attempt = 0; attempt < 30; attempt++) {
    const box = await locator.boundingBox();
    if (!box) {
      await page.waitForTimeout(50);
      continue;
    }
    const center = box.y + box.height / 2;
    if (center >= 10 && center <= viewport.height - 10) return box;
    await page.mouse.move(viewport.width / 2, viewport.height / 2);
    await page.mouse.wheel(0, center < 10 ? -450 : 450);
    await page.waitForTimeout(100);
  }
  throw new Error('element could not be scrolled into view');
}
async function clickLocator(page, locator) {
  const box = await ensureVisible(page, locator);
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
}
async function clickRole(page, role, name) {
  await clickLocator(page, page.getByRole(role, { name, exact: true }).first());
}
async function fieldBox(page, name) {
  return page.evaluate((label) => {
    const nodes = [...document.querySelectorAll('[role="textbox"], input, textarea')];
    const visible = nodes
      .filter((node) => node.getAttribute('aria-label') === label)
      .map((node) => node.getBoundingClientRect())
      .find((rect) => rect.width > 4 && rect.height > 4);
    return visible ? { x: visible.x, y: visible.y, width: visible.width, height: visible.height } : null;
  }, name);
}
async function fillField(page, name, value) {
  const box = await fieldBox(page, name);
  if (box) {
    const viewport = page.viewportSize();
    if (box.y + box.height / 2 > viewport.height - 10) {
      await page.mouse.move(viewport.width / 2, viewport.height / 2);
      await page.mouse.wheel(0, 400);
      await page.waitForTimeout(120);
    }
    const positioned = (await fieldBox(page, name)) || box;
    await page.mouse.click(positioned.x + Math.min(18, positioned.width / 2), positioned.y + positioned.height / 2);
    await page.waitForTimeout(60);
  } else {
    const active = await page.evaluate(() => ({
      label: document.activeElement?.getAttribute?.('aria-label') || '',
      tag: document.activeElement?.tagName || '',
    }));
    if (!(active.label === name && (active.tag === 'INPUT' || active.tag === 'TEXTAREA'))) {
      const locator = page.getByRole('textbox', { name, exact: true }).first();
      const fallback = await ensureVisible(page, locator);
      await page.mouse.click(fallback.x + Math.min(18, fallback.width / 2), fallback.y + fallback.height / 2);
      await page.waitForTimeout(60);
    }
  }
  await page.keyboard.press(process.platform === 'darwin' ? 'Meta+A' : 'Control+A');
  await page.keyboard.press('Backspace');
  if (value) await page.keyboard.insertText(value);
}
async function activeFieldLabel(page) {
  return page.evaluate(() => {
    const element = document.activeElement;
    return element && /^(INPUT|TEXTAREA)$/.test(element.tagName)
      ? element.getAttribute('aria-label') || ''
      : '';
  });
}
async function activeElementLabel(page) {
  return page.evaluate(() => document.activeElement?.getAttribute?.('aria-label') || '');
}
async function readField(page, name) {
  return page
    .getByRole('textbox', { name, exact: true })
    .first()
    .evaluate((node) => (node.value !== undefined ? node.value : (node.textContent || '').trim()));
}
async function chooseFiles(page, files, trigger = 'Выберите файлы или перетащите их сюда') {
  const chooserPromise = page.waitForEvent('filechooser');
  await clickRole(page, 'button', trigger);
  const chooser = await chooserPromise;
  await chooser.setFiles(files);
}
async function waitForUploadReady(page) {
  await waitForText(page, 'До 10 файлов, общий размер до 100 МБ');
}
async function submitUpload(page) {
  await clickRole(page, 'button', 'Создать ссылку');
}
async function submitUploadCode(page) {
  await clickRole(page, 'button', 'Создать код');
}
async function shareValue(page, pattern) {
  const text = await a11yText(page);
  const match = text.match(pattern);
  assert.ok(match, `expected share value matching ${pattern} in ${text}`);
  return match[0];
}
async function readShareLink(page) {
  await waitForRole(page, 'button', 'Скопировать ссылку');
  return shareValue(
    page,
    /https?:\/\/[A-Za-z0-9.:-]+\/f\/[A-Za-z0-9_-]{32}#v=1&(?:k|p)=[A-Za-z0-9_-]+/,
  );
}
async function readRecoveryCode(page) {
  await waitForRole(page, 'button', 'Скопировать код');
  return shareValue(page, /[2-9A-HJ-NP-Z]{5}-[2-9A-HJ-NP-Z]{5}/);
}
async function clickDialogButton(page, dialog, button) {
  const locator = page
    .getByRole('dialog', { name: dialog, exact: true })
    .getByRole('button', { name: button, exact: true })
    .first();
  await clickLocator(page, locator);
}
function fileEntry(name, buffer) {
  return { name, mimeType: 'application/octet-stream', buffer };
}
async function downloadWith(page, action) {
  const pending = page.waitForEvent('download');
  pending.catch(() => {});
  await action();
  return pending;
}
async function clickDownload(page, name) {
  return downloadWith(page, () => clickRole(page, 'button', name));
}
function paethPredictor(left, up, upperLeft) {
  const estimate = left + up - upperLeft;
  const leftDistance = Math.abs(estimate - left);
  const upDistance = Math.abs(estimate - up);
  const upperLeftDistance = Math.abs(estimate - upperLeft);
  if (leftDistance <= upDistance && leftDistance <= upperLeftDistance) return left;
  return upDistance <= upperLeftDistance ? up : upperLeft;
}
function decodePng(png) {
  const signature = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  assert.ok(png.subarray(0, 8).equals(signature), 'invalid PNG signature');
  let offset = 8;
  let width = 0;
  let height = 0;
  let bitDepth = 0;
  let colorType = 0;
  let interlace = 0;
  const idat = [];
  while (offset < png.length) {
    const length = png.readUInt32BE(offset);
    const type = png.subarray(offset + 4, offset + 8).toString('ascii');
    const data = png.subarray(offset + 8, offset + 8 + length);
    offset += 12 + length;
    if (type === 'IHDR') {
      width = data.readUInt32BE(0);
      height = data.readUInt32BE(4);
      bitDepth = data[8];
      colorType = data[9];
      interlace = data[12];
    } else if (type === 'IDAT') {
      idat.push(data);
    } else if (type === 'IEND') {
      break;
    }
  }
  assert.equal(bitDepth, 8, 'only 8-bit PNG pixels are supported');
  assert.ok(colorType === 2 || colorType === 6, `unsupported PNG color type ${colorType}`);
  assert.equal(interlace, 0, 'interlaced PNG is not supported');
  const bytesPerPixel = colorType === 6 ? 4 : 3;
  const stride = width * bytesPerPixel;
  const raw = inflateSync(Buffer.concat(idat));
  assert.equal(raw.length, (stride + 1) * height, 'unexpected PNG image data length');
  const pixels = Buffer.alloc(stride * height);
  let previous = Buffer.alloc(stride);
  let current = Buffer.alloc(stride);
  for (let row = 0; row < height; row++) {
    const start = row * (stride + 1);
    const filter = raw[start];
    for (let index = 0; index < stride; index++) {
      const value = raw[start + 1 + index];
      const left = index >= bytesPerPixel ? current[index - bytesPerPixel] : 0;
      const up = previous[index];
      const upperLeft = index >= bytesPerPixel ? previous[index - bytesPerPixel] : 0;
      const predictors = [
        value,
        value + left,
        value + up,
        value + Math.floor((left + up) / 2),
        value + paethPredictor(left, up, upperLeft),
      ];
      assert.ok(filter < predictors.length, `unsupported PNG filter ${filter}`);
      current[index] = predictors[filter] & 0xff;
    }
    current.copy(pixels, row * stride);
    [previous, current] = [current, previous];
  }
  return { width, height, bytesPerPixel, pixels };
}
function readPngPixel(png, x, y) {
  const image = decodePng(png);
  assert.ok(
    x >= 0 && x < image.width && y >= 0 && y < image.height,
    `pixel (${x}, ${y}) outside ${image.width}x${image.height}`,
  );
  const offset = (y * image.width + x) * image.bytesPerPixel;
  const pixel = image.pixels.subarray(offset, offset + image.bytesPerPixel);
  return {
    r: pixel[0],
    g: pixel[1],
    b: pixel[2],
    a: image.bytesPerPixel === 4 ? pixel[3] : 255,
  };
}
function darkBands(png) {
  const image = decodePng(png);
  const bands = [];
  for (let y = 0; y < image.height; y++) {
    let count = 0;
    let minX = image.width;
    let maxX = -1;
    for (let x = 0; x < image.width; x++) {
      const offset = (y * image.width + x) * image.bytesPerPixel;
      const brightness =
        (image.pixels[offset] + image.pixels[offset + 1] + image.pixels[offset + 2]) / 3;
      if (brightness < 128) {
        count += 1;
        minX = Math.min(minX, x);
        maxX = Math.max(maxX, x);
      }
    }
    if (!count) continue;
    const previous = bands[bands.length - 1];
    if (previous && y === previous.bottom + 1) {
      previous.bottom = y;
      previous.minX = Math.min(previous.minX, minX);
      previous.maxX = Math.max(previous.maxX, maxX);
    } else {
      bands.push({ top: y, bottom: y, minX, maxX });
    }
  }
  return bands.map((band) => ({
    ...band,
    height: band.bottom - band.top + 1,
    width: band.maxX - band.minX + 1,
  }));
}
function assertNearPixel(pixel, expected, label) {
  for (const channel of ['r', 'g', 'b']) {
    assert.ok(
      Math.abs(pixel[channel] - expected[channel]) <= 2,
      `${label} ${channel} channel ${pixel[channel]} is not within 2 of ${expected[channel]}`,
    );
  }
  assert.equal(pixel.a, 255, `${label} pixel is opaque`);
}
async function sampleCornerPixel(page) {
  const viewport = page.viewportSize();
  const png = await page.screenshot();
  return readPngPixel(png, 4, viewport.height - 5);
}
async function locatorBox(locator) {
  await locator.waitFor({ state: 'attached' });
  const box = await locator.boundingBox();
  assert.ok(box, 'expected a measurable box');
  return box;
}
async function leafTextBox(page, text) {
  const box = await page.evaluate((expected) => {
    const nodes = [...document.querySelectorAll('[data-sendly-ui] *')];
    const candidates = nodes.filter(
      (node) =>
        (node.textContent || '').trim() === expected &&
        node.getBoundingClientRect().width > 0 &&
        node.getBoundingClientRect().height > 0,
    );
    if (!candidates.length) return null;
    const rect = candidates[0].getBoundingClientRect();
    return { x: rect.x, y: rect.y, width: rect.width, height: rect.height };
  }, text);
  assert.ok(box, `expected visible text ${JSON.stringify(text)}`);
  return box;
}
async function leafTextStyle(page, text, tag = null) {
  return page.evaluate(({ expected, tag }) => {
    const node = [...document.querySelectorAll('[data-sendly-ui] *')].find(
      (item) =>
        item.children.length === 0 &&
        (item.textContent || '').trim() === expected &&
        (!tag || item.tagName === tag),
    );
    if (!node) return null;
    const rect = node.getBoundingClientRect();
    const style = getComputedStyle(node);
    return {
      x: rect.x,
      y: rect.y,
      width: rect.width,
      height: rect.height,
      fontSize: style.fontSize,
      lineHeight: style.lineHeight,
      textAlign: style.textAlign,
    };
  }, { expected: text, tag });
}
async function leafTextStyleOrFail(page, text, tag = null) {
  const info = await leafTextStyle(page, text, tag);
  assert.ok(info, `expected visible leaf text ${JSON.stringify(text)}${tag ? ` (${tag})` : ''}`);
  return info;
}
async function childTextLines(page, label) {
  return page.evaluate((expected) => {
    const button = [...document.querySelectorAll('[data-sendly-ui] button')].find(
      (item) =>
        item.getAttribute('aria-label') === expected ||
        (item.textContent || '').trim() === expected ||
        (item.textContent || '').trim().toLocaleUpperCase('ru') === expected.toLocaleUpperCase('ru'),
    );
    if (!button) return null;
    return [...button.querySelectorAll('span')].map((span) => {
      const rect = span.getBoundingClientRect();
      return { x: rect.x, y: rect.y, width: rect.width, height: rect.height };
    });
  }, label);
}
async function placeholderMetrics(page, label) {
  return page.evaluate((label) => {
    const node = [...document.querySelectorAll('[data-sendly-ui] [role="textbox"]')].find(
      (item) => item.getAttribute('aria-label') === label,
    );
    if (!node) return null;
    const context = document.createElement('canvas').getContext('2d');
    context.font = '440 15px sans-serif';
    const placeholder = node.getAttribute('aria-placeholder') || '';
    const rect = node.getBoundingClientRect();
    return {
      placeholder,
      textWidth: context.measureText(placeholder).width,
      innerWidth: rect.width - 24 - 84,
    };
  }, label);
}
function assertBoxInside(box, parent, label) {
  assert.ok(
    box.x >= parent.x - 0.5 && box.x + box.width <= parent.x + parent.width + 0.5,
    `${label} must stay inside its parent horizontally`,
  );
  assert.ok(
    box.y >= parent.y - 0.5 && box.y + box.height <= parent.y + parent.height + 0.5,
    `${label} must stay inside its parent vertically`,
  );
}
function centerY(box) {
  return box.y + box.height / 2;
}
function assertHorizontallyInside(box, width, label) {
  assert.ok(box.x >= -0.5, `${label} starts outside the viewport (${box.x})`);
  assert.ok(
    box.x + box.width <= width + 0.5,
    `${label} overflows the viewport (${box.x + box.width} > ${width})`,
  );
}
function assertSameHeight(box, height, label) {
  assert.ok(
    Math.abs(box.height - height) <= 1,
    `${label} height ${box.height} is not ${height}`,
  );
}
async function metadataRoute(page, id, patch) {
  await page.route(`**/api/v1/files/${id}`, async (route) => {
    if (route.request().method() !== 'GET') return route.continue();
    const response = await route.fetch();
    const metadata = await response.json();
    await route.fulfill({ json: { ...metadata, ...patch } });
  });
}
async function motionInfo(page, selector) {
  return page.evaluate((selector) => {
    const node = document.querySelector(`[data-sendly-ui] ${selector}`);
    if (!node) return null;
    const style = getComputedStyle(node);
    return {
      className: node.getAttribute('class') || '',
      animationName: style.animationName,
      animationDuration: style.animationDuration,
      transitionDuration: style.transitionDuration,
    };
  }, selector);
}
async function waitForMotion(page, selector) {
  await page.evaluate(
    (selector) =>
      Promise.all(
        [...document.querySelectorAll(`[data-sendly-ui] ${selector}`)].flatMap((node) =>
          node.getAnimations().map((animation) => animation.finished.catch(() => {})),
        ),
      ),
    selector,
  );
}
async function uploadLayoutBoxes(page) {
  return page.evaluate(() => {
    const box = (selector) => {
      const rect = document.querySelector(`[data-sendly-ui] ${selector}`)?.getBoundingClientRect();
      return rect ? { x: rect.x, y: rect.y, width: rect.width, height: rect.height } : null;
    };
    return {
      form: box('.primary-form'),
      panel: box('.selected-files-panel'),
      scrollWidth: document.documentElement.scrollWidth,
      innerWidth: window.innerWidth,
    };
  });
}
async function computedStyle(locator, properties) {
  return locator.evaluate((node, properties) => {
    const style = getComputedStyle(node);
    return Object.fromEntries(properties.map((property) => [property, style[property]]));
  }, properties);
}
async function pressScale(locator) {
  return locator.evaluate((node) => {
    const transform = getComputedStyle(node).transform;
    if (transform === 'none') return 1;
    const match = transform.match(/matrix\(([^)]+)\)/);
    return match ? Number.parseFloat(match[1].split(',')[0]) : Number.NaN;
  });
}
async function motionFrames(page, selector) {
  return page.evaluate((selector) => {
    const node = document.querySelector(`[data-sendly-ui] ${selector}`);
    const animation = node?.getAnimations?.()[0];
    return animation ? animation.effect.getKeyframes() : [];
  }, selector);
}
async function exitGhosts(page, selector) {
  return page.evaluate((selector) => {
    const layer = document.querySelector('#sendly-exit-layer');
    if (!layer) return [];
    return [...layer.querySelectorAll(selector)].map((node) => {
      const style = getComputedStyle(node);
      return {
        className: node.className,
        animationName: style.animationName,
        animationDuration: style.animationDuration,
      };
    });
  }, selector);
}
function assertOpacityFade(frames, label, { allowTransform = false } = {}) {
  assert.ok(frames.length >= 2, `${label} must expose keyframes`);
  const first = frames[0];
  const last = frames[frames.length - 1];
  assert.equal(Number(first.opacity), 0, `${label} must start transparent`);
  assert.equal(Number(last.opacity), 1, `${label} must end opaque`);
  if (!allowTransform) {
    assert.ok(
      frames.every((frame) => !frame.transform || frame.transform === 'none'),
      `${label} must fade opacity only`,
    );
  }
}

before(async () => {
  await mkdir(resolve('work'), { recursive: true });
  temporary = await mkdtemp(resolve('work/e2e-sendly-'));
  const port = await freePort();
  origin = `http://127.0.0.1:${port}`;
  browser = await chromium.launch();
});
beforeEach(async () => {
  if (server && server.exitCode === null) {
    server.kill('SIGTERM');
    await once(server, 'exit');
  }
  dataDir = `${temporary}/data-${Date.now()}-${Math.random().toString(16).slice(2)}`;
  server = spawn(resolve('bin/sendly'), [], {
    env: {
      ...process.env,
      SENDLY_MASTER_KEY: '',
      SENDLY_ADDR: new URL(origin).host,
      SENDLY_PUBLIC_URL: origin,
      SENDLY_DATA_DIR: dataDir,
      SENDLY_MAX_FILE_BYTES: '104857600',
    },
    stdio: 'ignore',
  });
  await waitForServer();
});
after(async () => {
  await browser?.close();
  if (server && server.exitCode === null) {
    server.kill('SIGTERM');
    await once(server, 'exit');
  }
  if (temporary) await rm(temporary, { recursive: true, force: true });
});

test('unprotected upload roundtrip, secrecy, tamper, incomplete link and downgrade rejection', async () => {
  const { context, page } = await newPage({ acceptDownloads: true });
  const requests = [];
  context.on('request', (request) => {
    if (request.url().includes('/api/'))
      requests.push({
        url: request.url(),
        headers: request.headers(),
        body: request.postDataBuffer(),
      });
  });
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  try {
    await page.goto(origin);
    await waitForUploadReady(page);
    const payload = Buffer.from('binary\0data\n'.repeat(1000));
    await chooseFiles(page, [fileEntry('пример.bin', payload)]);
    await waitForText(page, 'пример.bin');
    await submitUpload(page);
    const link = await readShareLink(page);
    assert.equal(await page.title(), 'Файлы загружены | Sendly');
    assert.equal(await page.getByRole('heading', { name: 'Файлы загружены', exact: true }).count(), 1);
    assert.equal(await page.getByRole('button', { name: 'Скопировать код', exact: true }).count(), 0);
    assert.equal(await page.getByRole('img', { name: 'QR-код ссылки', exact: true }).count(), 0);
    assert.equal((await a11yText(page)).includes('QR-код'), false);
    assert.match(link, /\/f\/[A-Za-z0-9_-]{32}#v=1&k=[A-Za-z0-9_-]{43}$/);
    const id = new URL(link).pathname.split('/').at(-1);
    const uploadRequest = requests.find((request) => request.headers['x-sendly-encryption']);
    assert.ok(uploadRequest);
    assert.equal(uploadRequest.headers['x-file-name'], undefined);
    assert.equal(uploadRequest.headers['x-file-password'], undefined);
    for (const request of requests) {
      assert.equal(request.url.includes('#'), false);
      assert.equal(request.url.includes('пример'), false);
    }
    const blob = await readFile(`${dataDir}/files/${id}/blob`);
    assert.equal(blob.subarray(0, 8).toString(), 'SDENC001');
    assert.equal(blob.includes(payload), false);
    const metadata = await readFile(`${dataDir}/files/${id}/metadata.json`, 'utf8');
    assert.equal(metadata.includes('пример.bin'), false);
    assert.equal(metadata.includes(new URL(link).hash), false);
    assert.equal(JSON.parse(metadata).recovery_capsule, undefined);

    const recipient = await context.newPage();
    let previewDownloads = 0;
    recipient.on('download', () => previewDownloads++);
    await recipient.goto(link);
    await waitForRole(recipient, 'heading', 'Файл готов');
    assert.equal(await recipient.title(), 'Файл готов | Sendly');
    assert.equal(previewDownloads, 0);
    assert.equal(await recipient.getByRole('img', { name: 'QR-код ссылки', exact: true }).count(), 0);
    const downloaded = await clickDownload(recipient, 'Скачать: пример.bin');
    assert.equal(downloaded.suggestedFilename(), 'пример.bin');
    assert.deepEqual(await readFile(await downloaded.path()), payload);
    await recipient.close();

    const damaged = await context.newPage();
    let damagedDownloads = 0;
    damaged.on('download', () => damagedDownloads++);
    await damaged.route('**/download', async (route) => {
      const response = await route.fetch();
      const bytes = await response.body();
      bytes[bytes.length - 1] ^= 1;
      await route.fulfill({ response, body: bytes });
    });
    await damaged.goto(link);
    await waitForRole(damaged, 'heading', 'Не удалось открыть файл');
    await waitForText(damaged, 'Не удалось расшифровать файл: неверный ключ или файл поврежден');
    assert.equal(await damaged.getByRole('button', { name: 'Скачать: пример.bin', exact: true }).count(), 0);
    assert.equal(damagedDownloads, 0);
    await damaged.close();

    const incomplete = await context.newPage();
    await incomplete.goto(link.split('#')[0]);
    await waitForRole(incomplete, 'heading', 'Не удалось открыть файл');
    await waitForText(incomplete, 'Ссылка неполная или повреждена. Скопируйте её целиком, включая часть после #');
    assert.equal(await incomplete.getByRole('button', { name: 'Скачать: пример.bin', exact: true }).count(), 0);
    await incomplete.close();

    const downgrade = await context.newPage();
    await metadataRoute(downgrade, id, {
      encryption: 'server_side_aes_256_gcm',
      password_protected: true,
    });
    await downgrade.goto(link);
    await waitForRole(downgrade, 'heading', 'Не удалось открыть файл');
    await waitForText(downgrade, 'Формат файла не соответствует зашифрованной ссылке');
    assert.equal(await downgrade.getByRole('button', { name: 'Получить', exact: true }).count(), 0);
    assert.equal(await downgrade.getByRole('textbox', { name: 'Пароль', exact: true }).count(), 0);
    await downgrade.close();
    assert.deepEqual(errors, []);
  } finally {
    await context.close();
  }
});

test('protected link upload hides code and QR, password gates recipient, and link form recovers', async () => {
  const { context, page } = await newPage({ acceptDownloads: true });
  const requests = [];
  context.on('request', (request) => {
    if (request.url().includes('/api/'))
      requests.push({
        url: request.url(),
        headers: request.headers(),
        body: request.postDataBuffer(),
      });
  });
  try {
    await page.goto(origin);
    await waitForUploadReady(page);
    const password = 'лаба дома 123';
    const payload = Buffer.from('private lab\0binary\n'.repeat(100));
    await chooseFiles(page, [fileEntry('лаба.bin', payload)]);
    await waitForText(page, 'лаба.bin');
    await fillField(page, 'Пароль (необязательно)', password);
    await clickRole(page, 'combobox', 'Срок хранения');
    await clickRole(page, 'option', '14 дней');
    await page.waitForFunction(
      () =>
        (document.querySelector('[role="combobox"][aria-label="Срок хранения"]')?.textContent || '').includes(
          '14 дней',
        ) && !document.querySelector('[role="option"]'),
    );
    await submitUpload(page);
    const link = await readShareLink(page);
    assert.match(link, /\/f\/[A-Za-z0-9_-]{32}#v=1&p=[A-Za-z0-9_-]+$/);
    assert.equal(await page.title(), 'Файлы загружены | Sendly');
    await leafTextBox(page, 'Доступ по ссылке');
    assert.equal(await page.getByRole('button', { name: 'Скопировать код', exact: true }).count(), 0);
    assert.equal(await page.getByRole('textbox', { name: 'Код получения', exact: true }).count(), 0);
    assert.equal(await page.getByRole('img', { name: 'QR-код ссылки', exact: true }).count(), 0);
    assert.equal((await a11yText(page)).includes('QR-код'), false);
    assert.equal((await a11yText(page)).includes('Доступ по коду'), false);
    const id = new URL(link).pathname.split('/').at(-1);
    const rawMetadata = await readFile(`${dataDir}/files/${id}/metadata.json`, 'utf8');
    const metadata = JSON.parse(rawMetadata);
    assert.equal(metadata.recovery_capsule, undefined);
    const expiryDays = (Date.parse(metadata.expires_at) - Date.parse(metadata.created_at)) / 86400000;
    assert.ok(expiryDays > 13.9 && expiryDays < 14.1, `expiry days ${expiryDays}`);
    for (const secret of [password, new URL(link).hash, 'лаба.bin'])
      assert.equal(rawMetadata.includes(secret), false);
    for (const request of requests) {
      assert.equal(request.url.includes('#'), false);
      assert.equal(request.headers['x-file-name'], undefined);
      assert.equal(request.headers['x-file-password'], undefined);
      assert.equal(request.headers['x-recovery-id'], undefined);
      assert.equal(request.headers['x-recovery-capsule'], undefined);
      for (const secret of [password, new URL(link).hash]) {
        assert.equal(request.url.includes(secret), false);
        assert.equal(JSON.stringify(request.headers).includes(secret), false);
        if (request.body) assert.equal(request.body.includes(Buffer.from(secret)), false);
      }
    }

    const recipient = await context.newPage();
    let previewDownloads = 0;
    recipient.on('download', () => previewDownloads++);
    await recipient.goto(link);
    await waitForRole(recipient, 'heading', 'Получение файла');
    await waitForRole(recipient, 'textbox', 'Пароль');
    assert.equal(await recipient.title(), 'Получение файла | Sendly');
    assert.equal(previewDownloads, 0);
    await fillField(recipient, 'Пароль', 'wrong pass');
    await clickRole(recipient, 'button', 'Получить');
    await waitForText(recipient, 'Неверный пароль или поврежден ключ в ссылке');
    assert.equal(
      await recipient.getByRole('textbox', { name: 'Пароль', exact: true }).first().getAttribute('aria-invalid'),
      'true',
    );
    await recipient.waitForFunction(() => {
      const element = document.activeElement;
      return element && /^(INPUT|TEXTAREA)$/.test(element.tagName) &&
        element.getAttribute('aria-label') === 'Пароль';
    });
    await fillField(recipient, 'Пароль', password);
    await clickRole(recipient, 'button', 'Получить');
    await waitForRole(recipient, 'heading', 'Файл готов');
    assert.equal(await recipient.title(), 'Файл готов | Sendly');
    assert.equal(previewDownloads, 0);
    assert.equal(await recipient.getByRole('textbox', { name: 'Пароль', exact: true }).count(), 0);
    const directDownload = await clickDownload(recipient, 'Скачать: лаба.bin');
    assert.deepEqual(await readFile(await directDownload.path()), payload);
    await recipient.close();

    const receiver = await context.newPage();
    await receiver.goto(`${origin}/#receive`);
    await waitForRole(receiver, 'heading', 'Получить по ссылке');
    assert.equal(await receiver.title(), 'Получить по ссылке | Sendly');
    assert.equal(await receiver.getByRole('textbox', { name: 'Код получения', exact: true }).count(), 0);
    assert.equal(await receiver.getByRole('textbox', { name: 'Пароль', exact: true }).count(), 0);
    await fillField(receiver, 'Ссылка на файлы', 'not a link');
    await clickRole(receiver, 'button', 'Продолжить');
    await waitForText(receiver, 'Вставьте полную ссылку на файл с этого сайта');
    assert.equal(
      await receiver.getByRole('textbox', { name: 'Ссылка на файлы', exact: true }).first().getAttribute('aria-invalid'),
      'true',
    );
    await fillField(receiver, 'Ссылка на файлы', link);
    await clickRole(receiver, 'button', 'Продолжить');
    await waitForRole(receiver, 'heading', 'Получение файла');
    await waitForRole(receiver, 'textbox', 'Пароль');
    await fillField(receiver, 'Пароль', password);
    await clickRole(receiver, 'button', 'Получить');
    await waitForRole(receiver, 'heading', 'Файл готов');
    const receiverDownload = await clickDownload(receiver, 'Скачать: лаба.bin');
    assert.deepEqual(await readFile(await receiverDownload.path()), payload);
    await receiver.close();
  } finally {
    await context.close();
  }
});

test('code upload requires password, shows code and copy-code, and receive-code recovers with normalized code', async () => {
  const { context, page } = await newPage({
    acceptDownloads: true,
    permissions: ['clipboard-read', 'clipboard-write'],
  });
  const requests = [];
  context.on('request', (request) => {
    if (request.url().includes('/api/'))
      requests.push({
        url: request.url(),
        headers: request.headers(),
        body: request.postDataBuffer(),
      });
  });
  try {
    await page.goto(`${origin}/#send-code`);
    await waitForRole(page, 'heading', 'Отправить по коду');
    await waitForUploadReady(page);
    assert.equal(await page.title(), 'Отправить по коду | Sendly');
    assert.equal(await page.getByRole('textbox', { name: 'Пароль (обязательно)', exact: true }).count(), 1);
    const password = 'код дома 456';
    const payload = Buffer.from('private code\0binary\n'.repeat(100));
    await chooseFiles(page, [fileEntry('код.bin', payload)]);
    await waitForText(page, 'код.bin');
    await clickRole(page, 'button', 'Создать код');
    await waitForText(page, 'Заполните это поле');
    assert.notEqual(
      await page.getByRole('textbox', { name: 'Пароль (обязательно)', exact: true }).first().getAttribute('aria-invalid'),
      'true',
    );
    await page.waitForFunction(() => {
      const element = document.activeElement;
      return element && /^(INPUT|TEXTAREA)$/.test(element.tagName) &&
        element.getAttribute('aria-label') === 'Пароль (обязательно)';
    });
    assert.equal(
      requests.filter((request) => request.url.endsWith('/api/v1/files')).length,
      0,
    );
    await fillField(page, 'Пароль (обязательно)', password);
    const uploadResponsePromise = page.waitForResponse(
      (response) =>
        response.url().endsWith('/api/v1/files') && response.request().method() === 'POST',
    );
    await submitUploadCode(page);
    const uploadResponse = await uploadResponsePromise;
    const uploaded = await uploadResponse.json();
    const code = await readRecoveryCode(page);
    assert.match(code, /^[2-9A-HJ-NP-Z]{5}-[2-9A-HJ-NP-Z]{5}$/);
    assert.equal(await page.title(), 'Файлы загружены | Sendly');
    assert.equal(await page.getByRole('heading', { name: 'Файлы загружены', exact: true }).count(), 1);
    await leafTextBox(page, 'Доступ по коду');
    assert.equal((await a11yText(page)).includes('Доступ по ссылке'), false);
    assert.equal(await page.getByRole('button', { name: 'Скопировать ссылку', exact: true }).count(), 0);
    assert.equal(await page.getByRole('button', { name: 'Скопировать код', exact: true }).count(), 1);
    assert.equal(await page.getByRole('img', { name: 'QR-код ссылки', exact: true }).count(), 0);
    assert.equal((await a11yText(page)).includes('QR-код'), false);
    assert.equal((await a11yText(page)).includes('/f/'), false);
    await clickRole(page, 'button', 'Скопировать код');
    await waitForRole(page, 'button', 'Скопировано');
    assert.equal(await page.evaluate(() => navigator.clipboard.readText()), code);

    const id = uploaded.file.id;
    const rawMetadata = await readFile(`${dataDir}/files/${id}/metadata.json`, 'utf8');
    const metadata = JSON.parse(rawMetadata);
    assert.equal(typeof metadata.recovery_capsule, 'string');
    for (const secret of [password, code, code.replace('-', ''), 'код.bin'])
      assert.equal(rawMetadata.includes(secret), false);
    for (const request of requests) {
      assert.equal(request.url.includes('#'), false);
      assert.equal(request.headers['x-file-name'], undefined);
      assert.equal(request.headers['x-file-password'], undefined);
      for (const secret of [password, code, code.replace('-', '')]) {
        assert.equal(request.url.includes(secret), false);
        assert.equal(JSON.stringify(request.headers).includes(secret), false);
        if (request.body) assert.equal(request.body.includes(Buffer.from(secret)), false);
      }
    }

    const recovered = await context.newPage();
    await recovered.goto(`${origin}/#receive-code`);
    await waitForRole(recovered, 'heading', 'Получить по коду');
    assert.equal(await recovered.title(), 'Получить по коду | Sendly');
    assert.equal(await recovered.getByRole('textbox', { name: 'Ссылка на файлы', exact: true }).count(), 0);
    await fillField(recovered, 'Код получения', 'abc');
    await clickRole(recovered, 'button', 'Продолжить');
    await waitForText(recovered, 'Введите код из 10 символов');
    assert.equal(
      await recovered.getByRole('textbox', { name: 'Код получения', exact: true }).first().getAttribute('aria-invalid'),
      'true',
    );
    await fillField(recovered, 'Код получения', code.toLowerCase().replace('-', ' '));
    await clickRole(recovered, 'button', 'Продолжить');
    await waitForText(recovered, 'Заполните это поле');
    await recovered.waitForFunction(() => {
      const element = document.activeElement;
      return element && /^(INPUT|TEXTAREA)$/.test(element.tagName) &&
        element.getAttribute('aria-label') === 'Пароль';
    });
    await fillField(recovered, 'Пароль', 'wrong password');
    await clickRole(recovered, 'button', 'Продолжить');
    await waitForText(recovered, 'Неверный пароль или код получения');
    assert.equal(
      await recovered.getByRole('textbox', { name: 'Пароль', exact: true }).first().getAttribute('aria-invalid'),
      'true',
    );
    assert.equal(await recovered.getByRole('button', { name: 'Скачать: код.bin', exact: true }).count(), 0);
    await fillField(recovered, 'Пароль', password);
    await clickRole(recovered, 'button', 'Продолжить');
    await waitForRole(recovered, 'heading', 'Файл готов');
    const recoveredUrl = new URL(recovered.url());
    assert.equal(recoveredUrl.pathname, `/f/${id}`);
    assert.match(recoveredUrl.hash, /^#v=1&p=[A-Za-z0-9_-]+$/);
    assert.equal(await recovered.title(), 'Файл готов | Sendly');
    assert.equal(await recovered.getByRole('textbox', { name: 'Пароль', exact: true }).count(), 0);
    const recoveredDownload = await clickDownload(recovered, 'Скачать: код.bin');
    assert.deepEqual(await readFile(await recoveredDownload.path()), payload);
    await recovered.close();

    const corrupted = await context.newPage();
    await corrupted.route('**/recovery', async (route) => {
      const response = await route.fetch();
      const json = await response.json();
      const bytes = Buffer.from(json.capsule.slice(2), 'base64url');
      bytes[40] ^= 1;
      await route.fulfill({ json: { capsule: `1.${bytes.toString('base64url')}` } });
    });
    await corrupted.goto(`${origin}/#receive-code`);
    await waitForRole(corrupted, 'heading', 'Получить по коду');
    await fillField(corrupted, 'Код получения', code);
    await fillField(corrupted, 'Пароль', password);
    await clickRole(corrupted, 'button', 'Продолжить');
    await waitForText(corrupted, 'Неверный пароль или код получения');
    assert.equal(await corrupted.getByRole('button', { name: 'Скачать: код.bin', exact: true }).count(), 0);
    await corrupted.close();
  } finally {
    await context.close();
  }
});

test('ten files download individually and as ZIP; deletion dialog and save recheck work', async () => {
  const { context, page } = await newPage({ acceptDownloads: true });
  try {
    await page.goto(origin);
    await waitForUploadReady(page);
    const files = Array.from({ length: 10 }, (_, index) => ({
      name: index < 2 ? 'повтор.bin' : `частный-файл-${index}.bin`,
      buffer: index === 0 ? Buffer.alloc(0) : Buffer.from(`private-content-${index}\0`.repeat(30)),
    }));
    await chooseFiles(page, files.map((file) => fileEntry(file.name, file.buffer)));
    await waitForText(page, 'частный-файл-9.bin');
    await submitUpload(page);
    const link = await readShareLink(page);
    await waitForText(page, 'частный-файл-9.bin');
    const recipient = await context.newPage();
    await recipient.goto(link);
    await waitForRole(recipient, 'heading', 'Файлы готовы');
    assert.equal(await recipient.title(), 'Файлы готовы | Sendly');

    const archiveRecipient = await context.newPage();
    await archiveRecipient.goto(link);
    await waitForRole(archiveRecipient, 'heading', 'Файлы готовы');

    for (const [index, file] of files.entries()) {
      const buttons = recipient.getByRole('button', { name: `Скачать: ${file.name}`, exact: true });
      const secondButton = recipient.getByRole('button', { name: `Скачать: ${files[1].name}`, exact: true }).nth(1);
      const occurrence = index === 1 ? 1 : 0;
      const secondBefore = index === 0 ? await secondButton.boundingBox() : null;
      const downloaded = await downloadWith(recipient, () => clickLocator(recipient, buttons.nth(occurrence)));
      assert.equal(downloaded.suggestedFilename(), file.name);
      assert.deepEqual(await readFile(await downloaded.path()), file.buffer);
      if (index === 0) {
        await waitForText(recipient, 'Скачивание началось');
        const secondAfter = await secondButton.boundingBox();
        assert.ok(secondBefore && secondAfter, 'second download button must be measurable');
        assert.ok(
          Math.abs(secondAfter.y - secondBefore.y) <= 1,
          `second download button moved from y=${secondBefore.y} to y=${secondAfter.y}`,
        );
      }
    }
    await new Promise((done) => setTimeout(done, 1200));
    const zipDownload = await downloadWith(recipient, () =>
      clickRole(recipient, 'button', 'Скачать все'),
    );
    await waitForText(recipient, 'Скачивание началось');
    assert.equal(zipDownload.suggestedFilename(), 'sendly.zip');
    const extracted = spawnSync(
      'python3',
      [
        '-c',
        `
import json, sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as archive:
    assert archive.testzip() is None
    print(json.dumps([{'name': item.filename, 'bytes': list(archive.read(item))} for item in archive.infolist()]))
`,
        await zipDownload.path(),
      ],
      { encoding: 'utf8' },
    );
    assert.equal(extracted.status, 0, extracted.stderr);
    const entries = JSON.parse(extracted.stdout);
    assert.equal(entries.length, 10);
    for (const [index, entry] of entries.entries()) {
      const expectedName = index === 1 ? 'повтор (2).bin' : files[index].name;
      assert.equal(entry.name, expectedName);
      assert.deepEqual(Buffer.from(entry.bytes), files[index].buffer);
    }

    await clickRole(page, 'button', 'Удалить');
    await waitForRole(page, 'dialog', 'Удалить передачу?');
    assert.equal(await activeElementLabel(page), 'Отмена');
    await page.keyboard.press('Escape');
    await waitForNoRole(page, 'dialog', 'Удалить передачу?');
    assert.equal(await activeElementLabel(page), 'Удалить');
    await clickRole(page, 'button', 'Удалить');
    await waitForRole(page, 'dialog', 'Удалить передачу?');
    await clickDialogButton(page, 'Удалить передачу?', 'Отмена');
    await waitForNoRole(page, 'dialog', 'Удалить передачу?');
    assert.equal(await activeElementLabel(page), 'Удалить');

    let deleteAttempts = 0;
    await page.route('**/api/v1/files/*', async (route) => {
      if (route.request().method() !== 'DELETE') return route.continue();
      deleteAttempts++;
      if (deleteAttempts === 1) {
        await new Promise((done) => setTimeout(done, 1000));
        return route.fulfill({ status: 503, json: { error: 'busy' } });
      }
      return route.continue();
    });
    await clickRole(page, 'button', 'Удалить');
    await waitForRole(page, 'dialog', 'Удалить передачу?');
    await clickDialogButton(page, 'Удалить передачу?', 'Удалить');
    await waitForRole(page, 'button', 'Удаление…');
    await waitForText(page, 'Сервис занят');
    await waitForNoRole(page, 'dialog', 'Удалить передачу?');
    assert.equal(await activeElementLabel(page), 'Удалить');
    await clickRole(page, 'button', 'Удалить');
    await waitForRole(page, 'dialog', 'Удалить передачу?');
    await clickDialogButton(page, 'Удалить передачу?', 'Удалить');
    await waitForRole(page, 'heading', 'Передача удалена');
    assert.equal(await page.title(), 'Передача удалена | Sendly');
    assert.equal(deleteAttempts, 2);

    for (const [target, button] of [
      [recipient, 'Скачать: частный-файл-9.bin'],
      [archiveRecipient, 'Скачать все'],
    ]) {
      let lateDownloads = 0;
      target.on('download', () => lateDownloads++);
      await clickRole(target, 'button', button);
      await waitForText(target, 'Файл удален или срок ссылки истек');
      assert.equal(lateDownloads, 0);
    }
    await recipient.reload();
    await waitForText(recipient, 'Файл удален или срок ссылки истек');
    await clickRole(page, 'button', 'Отправить другие файлы');
    await waitForRole(page, 'heading', 'Отправить по ссылке');
  } finally {
    await context.close();
  }
});

test('recovery code conflict retries once with fresh capsule and identical ciphertext', async () => {
  const { context, page } = await newPage({ acceptDownloads: true });
  const posts = [];
  const payload = Buffer.from('retry payload\0binary');
  try {
    await page.route('**/api/v1/files', async (route) => {
      const request = route.request();
      if (request.method() !== 'POST') return route.continue();
      posts.push({
        id: request.headers()['x-recovery-id'],
        capsule: request.headers()['x-recovery-capsule'],
        body: request.postDataBuffer(),
      });
      if (posts.length === 1)
        return route.fulfill({
          status: 409,
          contentType: 'application/json',
          body: JSON.stringify({ error: 'code_conflict' }),
        });
      await new Promise((done) => setTimeout(done, 350));
      return route.continue();
    });
    await page.goto(`${origin}/#send-code`);
    await waitForRole(page, 'heading', 'Отправить по коду');
    await waitForUploadReady(page);
    await chooseFiles(page, [fileEntry('retry.bin', payload)]);
    await waitForText(page, 'retry.bin');
    await fillField(page, 'Пароль (обязательно)', 'retry pass');
    await submitUploadCode(page);
    const code = await readRecoveryCode(page);
    assert.equal(posts.length, 2);
    assert.ok(posts[0].id && posts[0].capsule);
    assert.notEqual(posts[0].id, posts[1].id);
    assert.notEqual(posts[0].capsule, posts[1].capsule);
    assert.deepEqual(posts[0].body, posts[1].body);
    assert.match(code, /^[2-9A-HJ-NP-Z]{5}-[2-9A-HJ-NP-Z]{5}$/);
    const recipient = await context.newPage();
    await recipient.goto(`${origin}/#receive-code`);
    await waitForRole(recipient, 'heading', 'Получить по коду');
    await fillField(recipient, 'Код получения', code.toLowerCase());
    await fillField(recipient, 'Пароль', 'retry pass');
    await clickRole(recipient, 'button', 'Продолжить');
    await waitForRole(recipient, 'heading', 'Файл готов');
    assert.match(new URL(recipient.url()).hash, /^#v=1&p=/);
    const download = await clickDownload(recipient, 'Скачать: retry.bin');
    assert.deepEqual(await readFile(await download.path()), payload);
  } finally {
    await context.close();
  }
});

test('limits, invalid file names and live password validation preserve selection', async () => {
  const { context, page } = await newPage({ acceptDownloads: true });
  let uploads = 0;
  page.on('request', (request) => {
    if (request.method() === 'POST' && request.url().endsWith('/api/v1/files')) uploads++;
  });
  try {
    await page.route('**/api/v1/config', async (route) => {
      const response = await route.fetch();
      await route.fulfill({ json: { ...(await response.json()), max_file_size: 12 } });
    });
    await page.goto(origin);
    await waitForText(page, 'До 10 файлов, общий размер до 12 Б');
    await fillField(page, 'Пароль (необязательно)', 'x'.repeat(33));
    await waitForText(page, 'Пароль должен содержать до 32 символов');
    assert.equal(
      await page.getByRole('textbox', { name: 'Пароль (необязательно)', exact: true }).first().getAttribute('aria-invalid'),
      'true',
    );
    await fillField(page, 'Пароль (необязательно)', 'short');
    await waitForTextGone(page, 'Пароль должен содержать до 32 символов');
    assert.notEqual(
      await page.getByRole('textbox', { name: 'Пароль (необязательно)', exact: true }).first().getAttribute('aria-invalid'),
      'true',
    );
    await fillField(page, 'Пароль (необязательно)', '');

    const first = fileEntry('first.txt', Buffer.from('12345'));
    await chooseFiles(page, [first]);
    await waitForText(page, 'first.txt');
    await chooseFiles(page, [fileEntry('big.txt', Buffer.from('12345678'))], 'Добавить файлы');
    await waitForText(page, 'Общий размер файлов превышает допустимый лимит');
    assert.equal(await page.getByRole('button', { name: 'Убрать first.txt', exact: true }).count(), 1);
    await chooseFiles(page, [fileEntry('bad:name.txt', Buffer.from('x'))], 'Добавить файлы');
    await waitForText(page, 'Измените имя файла: без служебных символов, до 240 байт');
    assert.equal(await page.getByRole('button', { name: 'Убрать bad:name.txt', exact: true }).count(), 0);
    await chooseFiles(
      page,
      Array.from({ length: 10 }, (_, index) => fileEntry(`extra-${index}.txt`, Buffer.from('x'))),
      'Добавить файлы',
    );
    await waitForText(page, 'Можно выбрать до 10 файлов');
    assert.equal(await page.getByRole('button', { name: 'Убрать extra-0.txt', exact: true }).count(), 0);
    assert.equal(await page.getByRole('button', { name: 'Убрать first.txt', exact: true }).count(), 1);
    await clickRole(page, 'button', 'Убрать first.txt');
    await waitForTextGone(page, 'Убрать first.txt');
    await submitUpload(page);
    await waitForText(page, 'Выберите файлы');
    assert.equal(uploads, 0);

    await chooseFiles(page, [
      fileEntry('first.txt', Buffer.from('12345')),
      fileEntry('second.txt', Buffer.from('1234567')),
    ]);
    await waitForText(page, 'second.txt');
    await submitUpload(page);
    const link = await readShareLink(page);
    assert.equal(uploads, 1);
    assert.match(link, /\/f\/[A-Za-z0-9_-]{32}#v=1&k=/);
  } finally {
    await context.close();
  }
});

test('configuration failure disables upload controls and recovers on retry', async () => {
  const { context, page } = await newPage({ acceptDownloads: true });
  let ready = false;
  try {
    await page.route('**/api/v1/config', async (route) => {
      if (ready) return route.continue();
      return route.fulfill({ status: 503, json: { error: 'busy' } });
    });
    await page.goto(origin);
    await waitForText(page, 'Сервис занят');
    const configError = await motionInfo(page, '.inline-error');
    assert.ok(
      configError && configError.className.includes('motion-fade-enter'),
      'configuration failure must fade in',
    );
    assert.match(configError.animationName, /fade-enter/);
    const picker = page.getByRole('button', { name: 'Выберите файлы или перетащите их сюда', exact: true }).first();
    assert.equal(await picker.isDisabled(), true);
    assert.equal(await page.getByRole('button', { name: 'Создать ссылку', exact: true }).first().isDisabled(), true);
    const retry = await waitForRole(page, 'button', 'Повторить');
    assert.match(
      (await computedStyle(retry, ['animationName'])).animationName,
      /fade-enter/,
      'configuration retry must fade in',
    );
    ready = true;
    await clickRole(page, 'button', 'Повторить');
    const configExit = await exitGhosts(page, '.inline-error');
    assert.equal(configExit.length, 1, 'cleared config error must fade out as a ghost');
    assert.ok(configExit[0].className.includes('exit-fade'));
    await waitForUploadReady(page);
    const enabled = page.getByRole('button', { name: 'Выберите файлы или перетащите их сюда', exact: true }).first();
    assert.equal(await enabled.isDisabled(), false);
    await chooseFiles(page, [fileEntry('after-retry.txt', Buffer.from('ok'))]);
    await waitForText(page, 'after-retry.txt');
    await submitUpload(page);
    assert.match(await readShareLink(page), /\/f\/[A-Za-z0-9_-]{32}#v=1&k=/);
  } finally {
    await context.close();
  }
});

test('legacy server-encrypted files warn, unlock and download; fragment mismatch rejects', async () => {
  const { context, page } = await newPage({ acceptDownloads: true });
  const id = 'abcdefghijklmnopqrstuvwxyz123456';
  const now = Date.now();
  let unlockCalls = 0;
  let downloadAuthorization = '';
  const legacyBytes = Buffer.from('legacy-server-encrypted-bytes');
  try {
    await page.route(`**/api/v1/files/${id}`, (route) =>
      route.fulfill({
        json: {
          id,
          name: 'old.txt',
          size: legacyBytes.length,
          created_at: new Date(now).toISOString(),
          expires_at: new Date(now + 3600000).toISOString(),
          password_protected: true,
          encryption: 'server_side_aes_256_gcm',
        },
      }),
    );
    await page.route(`**/api/v1/files/${id}/unlock`, async (route) => {
      unlockCalls++;
      if (unlockCalls === 1)
        return route.fulfill({ status: 401, json: { error: 'access_denied' } });
      return route.fulfill({ json: { token: 'legacy-token', expires_at: new Date(now + 60000).toISOString() } });
    });
    await page.route(`**/api/v1/files/${id}/download`, (route) => {
      downloadAuthorization = route.request().headers()['authorization'] || '';
      return route.fulfill({
        status: 200,
        contentType: 'application/octet-stream',
        body: legacyBytes,
      });
    });
    await page.goto(`${origin}/f/${id}`);
    await waitForText(
      page,
      'Этот файл загружен до перехода на сквозное шифрование. Он расшифровывается сервером.',
    );
    await waitForRole(page, 'heading', 'Получение файла');
    await waitForRole(page, 'textbox', 'Пароль');
    await fillField(page, 'Пароль', 'wrong');
    await clickRole(page, 'button', 'Получить');
    await waitForText(page, 'Неверный пароль');
    assert.equal(
      await page.getByRole('textbox', { name: 'Пароль', exact: true }).first().getAttribute('aria-invalid'),
      'true',
    );
    assert.equal(await activeFieldLabel(page), 'Пароль');
    await fillField(page, 'Пароль', 'legacy-pass');
    await clickRole(page, 'button', 'Получить');
    await waitForRole(page, 'heading', 'Файл готов');
    await waitForRole(page, 'button', 'Скачать файл');
    assert.equal(unlockCalls, 2);
    const downloaded = await downloadWith(page, () => clickRole(page, 'button', 'Скачать файл'));
    assert.equal(downloaded.suggestedFilename(), 'old.txt');
    assert.deepEqual(await readFile(await downloaded.path()), legacyBytes);
    assert.equal(downloadAuthorization, 'Bearer legacy-token');

    const mismatch = await context.newPage();
    await mismatch.route(`**/api/v1/files/${id}`, (route) =>
      route.fulfill({
        json: {
          id,
          name: 'old.txt',
          size: legacyBytes.length,
          created_at: new Date(now).toISOString(),
          expires_at: new Date(now + 3600000).toISOString(),
          password_protected: true,
          encryption: 'server_side_aes_256_gcm',
        },
      }),
    );
    await mismatch.goto(`${origin}/f/${id}#v=1&k=${'A'.repeat(43)}`);
    await waitForText(mismatch, 'Формат файла не соответствует зашифрованной ссылке');
    assert.equal(await mismatch.getByRole('button', { name: 'Получить', exact: true }).count(), 0);
    assert.equal(await mismatch.getByRole('textbox', { name: 'Пароль', exact: true }).count(), 0);
    await mismatch.close();
  } finally {
    await context.close();
  }
});

test('dark mode, keyboard expiry picker, dropped files, not-found routes and basic accessibility', async () => {
  const { context, page } = await newPage({
    acceptDownloads: true,
    colorScheme: 'dark',
  });
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  try {
    await page.goto(origin);
    await waitForUploadReady(page);
    const audit = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa']).analyze();
    assert.deepEqual(
      audit.violations.map((violation) => violation.id),
      [],
      JSON.stringify(audit.violations.map(({ id, nodes }) => ({ id, nodes }))),
    );

    await clickRole(page, 'combobox', 'Срок хранения');
    await waitForRole(page, 'option', '1 час');
    await page.keyboard.press('Escape');
    await page.waitForFunction(() => !document.querySelector('[role="option"]'));
    await clickRole(page, 'combobox', 'Срок хранения');
    await waitForRole(page, 'option', '1 час');
    await page.keyboard.press('End');
    await page.keyboard.press('Enter');
    await page.waitForFunction(() =>
      (document.querySelector('[role="combobox"][aria-label="Срок хранения"]')?.textContent || '').includes(
        '14 дней',
      ),
    );

    const entered = await page.evaluate(() => {
      const target = document.querySelector('[data-sendly-ui]');
      window.__dropData = new DataTransfer();
      window.__dropData.items.add(
        new File(['dropped, kept private'], 'drop-secret.txt', { type: 'text/plain' }),
      );
      const rect = target.getBoundingClientRect();
      const init = {
        bubbles: true,
        cancelable: true,
        dataTransfer: window.__dropData,
        clientX: rect.left + rect.width / 2,
        clientY: rect.top + 120,
      };
      const enter = new DragEvent('dragenter', init);
      target.dispatchEvent(enter);
      return { prevented: enter.defaultPrevented };
    });
    assert.equal(entered.prevented, true);
    await waitForRole(page, 'button', 'Отпустите файлы, чтобы добавить');
    await page.evaluate(() => {
      const target = document.querySelector('[data-sendly-ui]');
      const rect = target.getBoundingClientRect();
      const drop = new DragEvent('drop', {
        bubbles: true,
        cancelable: true,
        dataTransfer: window.__dropData,
        clientX: rect.left + rect.width / 2,
        clientY: rect.top + 120,
      });
      target.dispatchEvent(drop);
      delete window.__dropData;
    });
    await waitForText(page, 'drop-secret.txt');
    await submitUpload(page);
    const link = await readShareLink(page);
    assert.match(link, /#v=1&k=/);
    const recipient = await context.newPage();
    await recipient.goto(link);
    await waitForRole(recipient, 'heading', 'Файл готов');
    const downloaded = await clickDownload(recipient, 'Скачать: drop-secret.txt');
    assert.equal((await readFile(await downloaded.path())).toString(), 'dropped, kept private');
    await recipient.close();

    await page.goto(`${origin}/unknown`);
    await waitForRole(page, 'heading', 'Страница не найдена');
    await waitForTitle(page, 'Страница не найдена | Sendly');
    assert.equal(await page.title(), 'Страница не найдена | Sendly');
    await page.goto(`${origin}/f/bad`);
    await waitForRole(page, 'heading', 'Страница не найдена');
    await waitForTitle(page, 'Страница не найдена | Sendly');
    assert.equal(await page.title(), 'Страница не найдена | Sendly');
    assert.deepEqual(errors, []);
  } finally {
    await context.close();
  }
});

test('copy confirms with clipboard text and cancelled decryption can be retried', async () => {
  const { context, page } = await newPage({
    acceptDownloads: true,
    permissions: ['clipboard-read', 'clipboard-write'],
  });
  try {
    await page.goto(origin);
    await waitForUploadReady(page);
    await chooseFiles(page, [fileEntry('copy.txt', Buffer.from('copy me'))]);
    await waitForText(page, 'copy.txt');
    await submitUpload(page);
    const link = await readShareLink(page);
    await clickRole(page, 'button', 'Скопировать ссылку');
    await waitForRole(page, 'button', 'Скопировано');
    assert.equal(await page.evaluate(() => navigator.clipboard.readText()), link);

    await clickRole(page, 'button', 'Отправить по коду');
    await waitForRole(page, 'heading', 'Отправить по коду');
    await waitForUploadReady(page);
    await chooseFiles(page, [fileEntry('copy-code.txt', Buffer.from('copy code'))]);
    await waitForText(page, 'copy-code.txt');
    await fillField(page, 'Пароль (обязательно)', 'copy-pass');
    await submitUploadCode(page);
    const code = await readRecoveryCode(page);
    await clickRole(page, 'button', 'Скопировать код');
    await waitForRole(page, 'button', 'Скопировано');
    assert.equal(await page.evaluate(() => navigator.clipboard.readText()), code);

    await clickRole(page, 'button', 'Отправить по ссылке');
    await waitForRole(page, 'heading', 'Отправить по ссылке');
    await waitForUploadReady(page);
    await chooseFiles(page, [fileEntry('cancel.txt', Buffer.from('cancel retry payload'))]);
    await waitForText(page, 'cancel.txt');
    await submitUpload(page);
    const plainLink = await readShareLink(page);
    const id = new URL(plainLink).pathname.split('/').at(-1);
    const recipient = await context.newPage();
    let delayed = true;
    await recipient.route(`**/api/v1/files/${id}/download`, async (route) => {
      if (!delayed) return route.continue();
      delayed = false;
      await new Promise((done) => setTimeout(done, 1200));
      return route.continue();
    });
    await recipient.goto(plainLink);
    await waitForRole(recipient, 'button', 'Отмена');
    await clickRole(recipient, 'button', 'Отмена');
    await waitForText(recipient, 'Операция отменена или время ожидания истекло');
    assert.equal(await recipient.getByRole('button', { name: 'Скачать: cancel.txt', exact: true }).count(), 0);
    let lateDownloads = 0;
    recipient.on('download', () => lateDownloads++);
    await clickRole(recipient, 'button', 'Повторить');
    await waitForRole(recipient, 'heading', 'Файл готов');
    const downloaded = await clickDownload(recipient, 'Скачать: cancel.txt');
    assert.equal((await readFile(await downloaded.path())).toString(), 'cancel retry payload');
    assert.equal(lateDownloads, 1);
    await recipient.close();
  } finally {
    await context.close();
  }
});

test('navigation away during an in-flight upload resets busy controls and ignores the stale result', async () => {
  const { context, page } = await newPage({ acceptDownloads: true });
  let markStarted;
  const started = new Promise((resolve) => {
    markStarted = resolve;
  });
  let releaseUpload;
  const gate = new Promise((resolve) => {
    releaseUpload = resolve;
  });
  let firstPost = true;
  await page.route('**/api/v1/files', async (route) => {
    if (route.request().method() !== 'POST') return route.continue();
    if (!firstPost) return route.continue();
    firstPost = false;
    markStarted();
    await gate;
    return route.continue();
  });
  try {
    await page.goto(origin);
    await waitForUploadReady(page);
    await chooseFiles(page, [fileEntry('stale.txt', Buffer.from('stale upload'))]);
    await waitForText(page, 'stale.txt');
    await submitUpload(page);
    await started;
    await clickRole(page, 'button', 'Отправить по коду');
    await waitForRole(page, 'heading', 'Отправить по коду');
    await clickRole(page, 'button', 'Отправить по ссылке');
    await waitForRole(page, 'heading', 'Отправить по ссылке');

    const preserved = await waitForRole(page, 'button', 'Добавить файлы');
    assert.equal(await preserved.isDisabled(), false);
    await clickRole(page, 'button', 'Убрать stale.txt');
    await waitForTextGone(page, 'Убрать stale.txt');
    const picker = await waitForRole(page, 'button', 'Выберите файлы или перетащите их сюда');
    assert.equal(await picker.isDisabled(), false);

    const staleResponse = page.waitForResponse(
      (response) =>
        response.url().endsWith('/api/v1/files') && response.request().method() === 'POST',
    );
    releaseUpload();
    await staleResponse;
    await page.waitForTimeout(400);
    await waitForRole(page, 'heading', 'Отправить по ссылке');
    assert.equal(await page.getByRole('button', { name: 'Скопировать ссылку', exact: true }).count(), 0);

    await chooseFiles(page, [fileEntry('fresh.txt', Buffer.from('fresh upload'))]);
    await waitForText(page, 'fresh.txt');
    await submitUpload(page);
    const link = await readShareLink(page);
    assert.match(link, /\/f\/[A-Za-z0-9_-]{32}#v=1&k=/);
    await waitForText(page, 'fresh.txt');
    assert.equal((await a11yText(page)).includes('stale.txt'), false);
  } finally {
    releaseUpload();
    await context.close();
  }
});

test('navigation away during in-flight code recovery resets receive controls and ignores the stale result', async () => {
  const { context, page } = await newPage({ acceptDownloads: true });
  let releaseRecovery;
  try {
    await page.goto(`${origin}/#send-code`);
    await waitForRole(page, 'heading', 'Отправить по коду');
    await waitForUploadReady(page);
    await chooseFiles(page, [fileEntry('recover.txt', Buffer.from('recovery navigation'))]);
    await waitForText(page, 'recover.txt');
    const password = 'recovery pass';
    await fillField(page, 'Пароль (обязательно)', password);
    await submitUploadCode(page);
    const code = await readRecoveryCode(page);

    let markStarted;
    const started = new Promise((resolve) => {
      markStarted = resolve;
    });
    const gate = new Promise((resolve) => {
      releaseRecovery = resolve;
    });
    let delayRecovery = true;
    await page.route('**/recovery', async (route) => {
      if (route.request().method() !== 'GET' || !delayRecovery) return route.continue();
      delayRecovery = false;
      markStarted();
      await gate;
      return route.continue();
    });
    await page.goto(`${origin}/#receive-code`);
    await waitForRole(page, 'heading', 'Получить по коду');
    await fillField(page, 'Код получения', code);
    await fillField(page, 'Пароль', password);
    await clickRole(page, 'button', 'Продолжить');
    await started;
    await clickRole(page, 'button', 'Отправить по ссылке');
    await waitForRole(page, 'heading', 'Отправить по ссылке');
    await clickRole(page, 'button', 'Получить по коду');
    await waitForRole(page, 'heading', 'Получить по коду');

    const codeInput = page.getByRole('textbox', { name: 'Код получения', exact: true }).first();
    const passwordInput = page.getByRole('textbox', { name: 'Пароль', exact: true }).first();
    const submit = page.getByRole('button', { name: 'Продолжить', exact: true }).first();
    assert.equal(await codeInput.isDisabled(), false);
    assert.equal(await passwordInput.isDisabled(), false);
    assert.equal(await submit.isDisabled(), false);

    const staleResponse = page.waitForResponse(
      (response) => response.url().includes('/recovery') && response.request().method() === 'GET',
    );
    releaseRecovery();
    await staleResponse;
    await page.waitForTimeout(400);
    await waitForRole(page, 'heading', 'Получить по коду');
    const url = new URL(page.url());
    assert.equal(url.pathname, '/');
    assert.equal(url.hash, '#receive-code');
    assert.equal(await page.getByRole('heading', { name: 'Файл готов', exact: true }).count(), 0);
    assert.equal(await codeInput.isDisabled(), false);
    assert.equal(await passwordInput.isDisabled(), false);
    assert.equal(await submit.isDisabled(), false);
  } finally {
    releaseRecovery?.();
    await context.close();
  }
});

test('language switch updates titles and labels between Russian and English', async () => {
  const { context, page } = await newPage();
  try {
    await page.goto(origin);
    await waitForUploadReady(page);
    assert.equal(await page.title(), 'Отправить по ссылке | Sendly');
    assert.equal((await a11yText(page)).includes('SENDLY'), true);
    await waitForRole(page, 'heading', 'Отправить по ссылке');
    await waitForRole(page, 'button', 'Отправить по коду');
    await waitForRole(page, 'textbox', 'Пароль (необязательно)');
    await clickRole(page, 'button', 'Language');
    await waitForRole(page, 'option', 'English');
    await clickRole(page, 'option', 'English');
    await waitForTitle(page, 'Send via link | Sendly');
    await waitForRole(page, 'heading', 'Send via link');
    await waitForRole(page, 'button', 'Send via code');
    await waitForRole(page, 'button', 'Receive via link');
    await waitForRole(page, 'button', 'Receive via code');
    await waitForRole(page, 'textbox', 'Password (optional)');
    await waitForRole(page, 'button', 'Create link');
    assert.equal(await page.getByRole('button', { name: 'Отправить по коду', exact: true }).count(), 0);
    await clickRole(page, 'button', 'Language');
    await waitForRole(page, 'option', 'Русский');
    await clickRole(page, 'option', 'Русский');
    await waitForTitle(page, 'Отправить по ссылке | Sendly');
    await waitForRole(page, 'heading', 'Отправить по ссылке');
    await waitForRole(page, 'button', 'Отправить по коду');
    await waitForRole(page, 'textbox', 'Пароль (необязательно)');
  } finally {
    await context.close();
  }
});

test('language switch translates visible API errors both ways', async () => {
  const { context, page } = await newPage();
  try {
    await page.route('**/api/v1/files', (route) => {
      if (route.request().method() !== 'POST') return route.continue();
      return route.fulfill({ status: 503, json: { error: 'busy' } });
    });
    await page.goto(origin);
    await waitForUploadReady(page);
    await clickRole(page, 'button', 'Language');
    await waitForRole(page, 'option', 'English');
    await clickRole(page, 'option', 'English');
    await waitForTitle(page, 'Send via link | Sendly');
    await chooseFiles(page, [fileEntry('error.txt', Buffer.from('x'))], 'Choose files or drop them here');
    await waitForText(page, 'error.txt');
    await clickRole(page, 'button', 'Create link');
    await waitForText(page, 'Service is busy. Try again later');
    await clickRole(page, 'button', 'Language');
    await waitForRole(page, 'option', 'Русский');
    await clickRole(page, 'option', 'Русский');
    await waitForTitle(page, 'Отправить по ссылке | Sendly');
    await waitForText(page, 'Сервис занят. Повторите позже');
    assert.equal((await a11yText(page)).includes('Service is busy'), false);
  } finally {
    await context.close();
  }
});

test('English share view translates file sizes and expiry dates', async () => {
  const { context, page } = await newPage();
  try {
    await page.goto(origin);
    await waitForUploadReady(page);
    await chooseFiles(page, [fileEntry('lang-size.txt', Buffer.from('12345'))]);
    await waitForText(page, 'lang-size.txt');
    await submitUpload(page);
    await readShareLink(page);
    await clickRole(page, 'button', 'Language');
    await waitForRole(page, 'option', 'English');
    await clickRole(page, 'option', 'English');
    await waitForTitle(page, 'Files uploaded | Sendly');
    await page.waitForFunction(() => {
      const text = document.querySelector('[data-sendly-ui]')?.textContent || '';
      return /Total: 5 B · Available until \d+ [A-Z][a-z]+ \d{4}, \d{2}:\d{2}/.test(text);
    });
    const text = await a11yText(page);
    assert.equal(text.includes('5 Б'), false);
    assert.equal(
      /(января|февраля|марта|апреля|мая|июня|июля|августа|сентября|октября|ноября|декабря)/.test(text),
      false,
    );
  } finally {
    await context.close();
  }
});

test('Sendly visual tokens use the neutral light and dark canvas', async () => {
  const light = await newPage();
  try {
    await light.page.goto(origin);
    await waitForUploadReady(light.page);
    const meta = await light.page.evaluate(() => ({
      light: document.querySelector('meta[name="theme-color"][media*="light"]')?.content,
      dark: document.querySelector('meta[name="theme-color"][media*="dark"]')?.content,
      icon: document.querySelector('link[rel="icon"]')?.getAttribute('href'),
      title: document.title,
    }));
    assert.equal(meta.light, '#fbfbfb');
    assert.equal(meta.dark, '#0c0c0c');
    assert.equal(meta.icon, '/assets/favicon.svg');
    assert.equal(meta.title, 'Отправить по ссылке | Sendly');
    const lightPixel = await sampleCornerPixel(light.page);
    assertNearPixel(lightPixel, { r: 0xfb, g: 0xfb, b: 0xfb }, 'light canvas');
    assert.notDeepEqual(
      [lightPixel.r, lightPixel.g, lightPixel.b],
      [0xff, 0xf2, 0xcf],
      'light canvas must not use the old cartoon cream',
    );
  } finally {
    await light.context.close();
  }
  const dark = await newPage({ colorScheme: 'dark' });
  try {
    await dark.page.goto(origin);
    await waitForUploadReady(dark.page);
    const darkMeta = await dark.page.evaluate(
      () => document.querySelector('meta[name="theme-color"][media*="dark"]')?.content,
    );
    assert.equal(darkMeta, '#0c0c0c');
    const darkPixel = await sampleCornerPixel(dark.page);
    assertNearPixel(darkPixel, { r: 0x0c, g: 0x0c, b: 0x0c }, 'dark canvas');
    assert.notDeepEqual(
      [darkPixel.r, darkPixel.g, darkPixel.b],
      [0x21, 0x12, 0x49],
      'dark canvas must not use the old cartoon indigo',
    );
  } finally {
    await dark.context.close();
  }
});

test('boots without WebAssembly JSPI like mobile Safari', async () => {
  const { context, page } = await newPage({ viewport: { width: 390, height: 900 } });
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.addInitScript(() => {
    Object.defineProperty(WebAssembly, 'Suspending', { value: undefined, configurable: true });
    Object.defineProperty(WebAssembly, 'promising', { value: undefined, configurable: true });
  });
  try {
    await page.goto(origin);
    await waitForRole(page, 'heading', 'Отправить по ссылке', 10000);
    await waitForUploadReady(page);
    assert.equal(await page.locator('#boot-status').count(), 0, 'boot status clears after startup');
    const menu = await roleBox(page, 'button', 'Открыть меню');
    assertSameHeight(menu, 44, 'menu button without JSPI');
    assert.deepEqual(errors, [], 'mobile Safari startup must not throw');
  } finally {
    await context.close();
  }
});

test('boots without WebGPU or WebGL and renders a native DOM interface', async () => {
  const { context, page } = await newPage({ viewport: { width: 390, height: 900 } });
  const errors = [];
  const requested = [];
  page.on('pageerror', (error) => errors.push(error.message));
  page.on('request', (request) => requested.push(request.url()));
  await page.addInitScript(() => {
    Object.defineProperty(navigator, 'gpu', { value: undefined, configurable: true });
    Object.defineProperty(WebAssembly, 'Suspending', { value: undefined, configurable: true });
    Object.defineProperty(WebAssembly, 'promising', { value: undefined, configurable: true });
    const original = HTMLCanvasElement.prototype.getContext;
    HTMLCanvasElement.prototype.getContext = function (type, ...args) {
      if (/webgl|webgpu|bitmaprenderer/.test(String(type))) return null;
      return original.call(this, type, ...args);
    };
  });
  try {
    await page.goto(origin);
    await waitForRole(page, 'heading', 'Отправить по ссылке', 10000);
    await waitForUploadReady(page);
    assert.equal(await page.locator('#boot-status').count(), 0, 'boot status clears after startup');
    assert.equal(await page.locator('canvas').count(), 0, 'UI must be native DOM, not a canvas');
    assert.equal(
      await page.locator('[data-sendly-ui]').count(),
      1,
      'native UI root exposes data-sendly-ui',
    );
    assert.deepEqual(errors, [], 'native DOM startup must not throw without GPU APIs');
    const assets = await page.evaluate(() =>
      performance
        .getEntriesByType('resource')
        .filter((entry) => /\/assets\/(?:app(?:_bg\.wasm)?|ui|boot|app\.css)/.test(entry.name))
        .map((entry) => ({ name: entry.name, bytes: entry.encodedBodySize })),
    );
    const totalAssetBytes = assets.reduce((sum, asset) => sum + asset.bytes, 0);
    assert.ok(totalAssetBytes < 1_500_000, `mobile asset payload ${totalAssetBytes} exceeds 1.5 MB`);
    assert.equal(
      requested.some((url) => url.includes('/assets/snippets/')),
      false,
      'Legacy runtime snippets must not be requested',
    );
  } finally {
    await context.close();
  }
});

test('boots and completes an upload roundtrip in mobile WebKit without GPU APIs', async () => {
  const webkitBrowser = await webkit.launch();
  const errors = [];
  try {
    const context = await webkitBrowser.newContext({ ...devices['iPhone 13'] });
    const page = await context.newPage();
    page.on('pageerror', (error) => errors.push(error.message));
    await page.addInitScript(() => {
      Object.defineProperty(navigator, 'gpu', { value: undefined, configurable: true });
      Object.defineProperty(WebAssembly, 'Suspending', { value: undefined, configurable: true });
      Object.defineProperty(WebAssembly, 'promising', { value: undefined, configurable: true });
      const original = HTMLCanvasElement.prototype.getContext;
      HTMLCanvasElement.prototype.getContext = function (type, ...args) {
        if (/webgl|webgpu|bitmaprenderer/.test(String(type))) return null;
        return original.call(this, type, ...args);
      };
    });
    await page.goto(origin);
    await waitForUploadReady(page);
    assert.equal(await page.locator('canvas').count(), 0);
    assert.equal(await page.locator('[data-sendly-ui]').count(), 1);
    await chooseFiles(page, [fileEntry('webkit-mobile.txt', Buffer.from('webkit mobile'))]);
    await waitForText(page, 'webkit-mobile.txt');
    await submitUpload(page);
    const link = await readShareLink(page);
    const recipient = await context.newPage();
    recipient.on('pageerror', (error) => errors.push(error.message));
    await recipient.goto(link);
    await waitForRole(recipient, 'heading', 'Файл готов');
    assert.equal(await recipient.locator('canvas').count(), 0);
    assert.deepEqual(errors, [], 'mobile WebKit must not throw');
    await context.close();
  } finally {
    await webkitBrowser.close();
  }
});

async function roleBox(page, role, name) {
  return locatorBox(page.getByRole(role, { name, exact: true }).first());
}
async function pickerBox(page) {
  return roleBox(page, 'button', 'Выберите файлы или перетащите их сюда');
}
async function uploadSupportBox(page) {
  return leafTextBox(page, 'До 10 файлов, общий размер до 100 МБ');
}
async function assertDesktopNavigation(page) {
  const headingBox = await locatorBox(await waitForRole(page, 'heading', 'Отправить по ссылке'));
  const uploadNav = await roleBox(page, 'button', 'Отправить по ссылке');
  const uploadCodeNav = await roleBox(page, 'button', 'Отправить по коду');
  const receiveNav = await roleBox(page, 'button', 'Получить по ссылке');
  const receiveCodeNav = await roleBox(page, 'button', 'Получить по коду');
  assert.ok(
    uploadNav.x + uploadNav.width <= headingBox.x,
    'desktop numbered navigation must sit to the left of the content column',
  );
  for (const nav of [uploadCodeNav, receiveNav, receiveCodeNav]) {
    assert.ok(
      Math.abs(uploadNav.x - nav.x) <= 1 && nav.y > uploadNav.y,
      'desktop navigation items must stack vertically',
    );
  }
  for (const [first, second, label] of [
    [uploadNav, uploadCodeNav, 'send link to send code'],
    [uploadCodeNav, receiveNav, 'send code to receive link'],
    [receiveNav, receiveCodeNav, 'receive link to receive code'],
  ]) {
    assert.ok(
      Math.abs(second.y - first.y - 32) <= 1,
      `${label} step must be 32px, got ${second.y - first.y}`,
    );
  }
  return headingBox;
}
async function assertDesktopPanel(page, headingBox) {
  const support = await uploadSupportBox(page);
  const picker = await pickerBox(page);
  assert.ok(
    Math.abs(support.x - picker.x) <= 1.5,
    `supporting text x ${support.x} must align with the picker x ${picker.x}`,
  );
  assert.ok(
    picker.x >= headingBox.x && picker.x - headingBox.x <= 26,
    'panel outer edge must align with the title',
  );
}
async function desktopPasswordFields(page) {
  const passwordLabel = await leafTextBox(page, 'Пароль (необязательно)');
  const passwordInput = await roleBox(page, 'textbox', 'Пароль (необязательно)');
  const reveal = await roleBox(page, 'button', 'Показать пароль');
  const expiry = await roleBox(page, 'combobox', 'Срок хранения');
  const expiryValue = await leafTextBox(page, '1 день');
  const submit = await roleBox(page, 'button', 'Создать ссылку');
  const submitLabel = await leafTextBox(page, 'СОЗДАТЬ ССЫЛКУ');
  return { passwordLabel, passwordInput, reveal, expiry, expiryValue, submit, submitLabel };
}
function assertDesktopFieldHeights(fields) {
  for (const [box, height, label] of [
    [fields.passwordInput, 40, 'password input'],
    [fields.reveal, 24, 'password reveal button'],
    [fields.expiry, 40, 'expiry selector'],
    [fields.submit, 40, 'primary action'],
  ]) {
    assertSameHeight(box, height, label);
  }
}
function assertDesktopFieldCenters(fields) {
  assert.ok(
    Math.abs(centerY(fields.passwordInput) - centerY(fields.reveal)) <= 1.5,
    'password input and reveal button must share a vertical center',
  );
  assert.ok(
    fields.passwordLabel.x >= fields.passwordInput.x - 1 &&
      fields.passwordLabel.x <= fields.passwordInput.x + 1 &&
      fields.passwordLabel.y + fields.passwordLabel.height <= fields.passwordInput.y + 1 &&
      fields.passwordInput.y - (fields.passwordLabel.y + fields.passwordLabel.height) <= 12,
    'password must have an explicit visible label directly above the input',
  );
  assert.ok(
    Math.abs(centerY(fields.expiryValue) - centerY(fields.expiry)) <= 1.5,
    'expiry selector text must be vertically centered',
  );
  assert.ok(
    Math.abs(centerY(fields.submitLabel) - centerY(fields.submit)) <= 1.5,
    'primary action text must be vertically centered',
  );
}
async function assertDesktopExpiryDropdown(page, expiry) {
  await clickRole(page, 'combobox', 'Срок хранения');
  const option = await waitForRole(page, 'option', '1 час');
  const optionBox = await locatorBox(option);
  const optionLabel = await leafTextBox(page, '1 час');
  assertSameHeight(optionBox, 28, 'expiry option');
  assert.ok(
    Math.abs(centerY(optionLabel) - centerY(optionBox)) <= 1.5,
    'expiry option text must be vertically centered',
  );
  assert.ok(optionBox.y >= expiry.y + expiry.height, 'dropdown must open below the selector');
  await page.keyboard.press('Escape');
  await page.waitForFunction(() => !document.querySelector('[role="option"]'));
}
async function assertNarrowTopbar(page, width) {
  const brand = await leafTextBox(page, 'SENDLY');
  const github = await roleBox(page, 'link', 'Sendly на GitHub');
  const menu = await roleBox(page, 'button', 'Открыть меню');
  for (const [box, label] of [
    [brand, 'brand'],
    [github, 'github link'],
    [menu, 'menu button'],
  ]) {
    assertHorizontallyInside(box, width, label);
    assert.ok(
      box.y >= 0 && box.y + box.height <= 57,
      `${label} must fit in the compact 56px top navigation`,
    );
  }
  assertSameHeight(menu, 44, 'menu button');
  assert.ok(Math.abs(menu.width - 44) <= 1, `menu button width ${menu.width} is not 44`);
  assertSameHeight(github, 40, 'github link');
  assert.ok(Math.abs(github.width - 40) <= 1, `github link width ${github.width} is not 40`);
  assert.ok(github.x > brand.x, 'github link must sit to the right of the brand');
  assert.ok(
    github.x + github.width <= menu.x + 0.5,
    'github link must sit to the left of the menu button',
  );
  assert.ok(
    menu.x - (github.x + github.width) <= 3,
    'github link must sit next to the menu button',
  );
  assert.ok(
    Math.abs(centerY(github) - centerY(menu)) <= 1,
    'github link and menu button must share a vertical center',
  );
  assert.ok(
    Math.abs(menu.x + menu.width - (width - 12)) <= 1,
    'menu button must use the compact topbar right offset',
  );
  await clickRole(page, 'button', 'Открыть меню');
  const navBoxes = [];
  for (const label of [
    'Отправить по ссылке',
    'Отправить по коду',
    'Получить по ссылке',
    'Получить по коду',
  ]) {
    const box = await roleBox(page, 'button', label);
    assertHorizontallyInside(box, width, `menu navigation ${label}`);
    navBoxes.push(box);
  }
  assert.ok(
    navBoxes.every((box, index) => index === 0 || box.y > navBoxes[index - 1].y),
    'menu navigation items must stack vertically',
  );
  await clickRole(page, 'button', 'Закрыть меню');
  await waitForNoRole(page, 'button', 'Отправить по коду');
  await page.waitForFunction(
    () => {
      const rect = document.querySelector('[data-sendly-ui] h2')?.getBoundingClientRect();
      return rect && rect.top < 160;
    },
    undefined,
    { timeout: 5000 },
  );
  return { menu };
}
async function assertNarrowContent(page, width, nav) {
  const headingBox = await locatorBox(await waitForRole(page, 'heading', 'Отправить по ссылке'));
  assert.ok(
    nav.menu.y + nav.menu.height <= headingBox.y,
    'compact navigation must sit above the page content',
  );
  assertHorizontallyInside(headingBox, width, 'title');
  const support = await uploadSupportBox(page);
  const picker = await pickerBox(page);
  assert.ok(
    Math.abs(support.x - picker.x) <= 1.5,
    `supporting text must align with the picker at ${width}px`,
  );
  assertHorizontallyInside(support, width, 'supporting text');
  assertHorizontallyInside(picker, width, 'file picker');
  assert.ok(
    picker.x >= headingBox.x && picker.x - headingBox.x <= 26,
    `panel must align with title at ${width}px`,
  );
}
async function narrowFieldBoxes(page) {
  const passwordInput = await roleBox(page, 'textbox', 'Пароль (необязательно)');
  const reveal = await roleBox(page, 'button', 'Показать пароль');
  const expiry = await roleBox(page, 'combobox', 'Срок хранения');
  const submit = await roleBox(page, 'button', 'Создать ссылку');
  return { passwordInput, reveal, expiry, submit };
}
async function assertNarrowFields(page, width) {
  const fields = await narrowFieldBoxes(page);
  for (const [box, height, label] of [
    [fields.passwordInput, 40, 'password input'],
    [fields.reveal, 24, 'password reveal button'],
    [fields.expiry, 40, 'expiry selector'],
    [fields.submit, 40, 'primary action'],
  ]) {
    assertHorizontallyInside(box, width, `${label} at ${width}px`);
    assertSameHeight(box, height, `${label} at ${width}px`);
  }
  assert.ok(
    Math.abs(centerY(fields.passwordInput) - centerY(fields.reveal)) <= 1.5,
    `password row must stay aligned at ${width}px`,
  );
}
async function assertNarrowLongName(page, width) {
  const longName = `очень-длинное-имя-файла-${'a'.repeat(110)}.bin`;
  await chooseFiles(page, [fileEntry(longName, Buffer.from('long-name'))]);
  await waitForText(page, longName);
  const name = await leafTextBox(page, longName);
  assertHorizontallyInside(name, width, `long file name at ${width}px`);
  const remove = await locatorBox(
    page.getByRole('button', { name: `Убрать ${longName}`, exact: true }).first(),
  );
  assertHorizontallyInside(remove, width, `remove action at ${width}px`);
  assert.ok(
    name.x + name.width <= remove.x + 1,
    `long file name must not overlap the remove action at ${width}px`,
  );
}
async function assertNarrowReceiveFields(page, width) {
  await clickRole(page, 'button', 'Открыть меню');
  await clickRole(page, 'button', 'Получить по ссылке');
  await waitForRole(page, 'heading', 'Получить по ссылке');
  for (const [role, name, label] of [
    ['textbox', 'Ссылка на файлы', 'link field'],
    ['button', 'Продолжить', 'open link action'],
  ]) {
    const box = await roleBox(page, role, name);
    assertHorizontallyInside(box, width, `${label} at ${width}px`);
  }
  assert.equal(await page.getByRole('textbox', { name: 'Код получения', exact: true }).count(), 0);
  assert.equal(await page.getByRole('textbox', { name: 'Пароль', exact: true }).count(), 0);

  await clickRole(page, 'button', 'Открыть меню');
  await clickRole(page, 'button', 'Получить по коду');
  await waitForRole(page, 'heading', 'Получить по коду');
  for (const [role, name, label] of [
    ['textbox', 'Код получения', 'code field'],
    ['textbox', 'Пароль', 'receive password field'],
    ['button', 'Показать пароль', 'receive reveal button'],
    ['button', 'Продолжить', 'receive action'],
  ]) {
    const box = await roleBox(page, role, name);
    assertHorizontallyInside(box, width, `${label} at ${width}px`);
  }
}
async function headerMenuBands(page, box) {
  const png = await page.screenshot({
    clip: {
      x: Math.round(box.x),
      y: Math.round(box.y),
      width: Math.round(box.width),
      height: Math.round(box.height),
    },
  });
  return darkBands(png);
}
async function assertNarrowViewport(width) {
  const narrow = await newPage({ viewport: { width, height: 900 } });
  try {
    await narrow.page.goto(origin);
    await waitForUploadReady(narrow.page);
    const nav = await assertNarrowTopbar(narrow.page, width);
    await assertNarrowContent(narrow.page, width, nav);
    await assertNarrowFields(narrow.page, width);
    await assertNarrowLongName(narrow.page, width);
    await assertNarrowReceiveFields(narrow.page, width);
  } finally {
    await narrow.context.close();
  }
}
async function assertPickerWraps(page) {
  const picker = await pickerBox(page);
  const lines = await childTextLines(page, 'Выберите файлы или перетащите их сюда');
  assert.ok(lines && lines.length > 1, 'picker text must wrap inside the control');
  for (const line of lines) {
    assertBoxInside(line, picker, 'picker text line');
    assert.ok(
      Math.abs(line.x + line.width / 2 - (picker.x + picker.width / 2)) <= 1.5,
      'each wrapped picker line must stay centered in its control',
    );
  }
}
async function assertReceiveLabel(page) {
  const label = await leafTextStyleOrFail(page, 'Пароль');
  const input = await roleBox(page, 'textbox', 'Пароль');
  assert.ok(
    label.x >= input.x - 1 &&
      label.x <= input.x + 1 &&
      label.y + label.height <= input.y + 1 &&
      input.y - (label.y + label.height) <= 12,
    'receive password must keep its explicit label directly above the input',
  );
}
async function assertReceiveHint(page) {
  const hint = await placeholderMetrics(page, 'Пароль');
  assert.ok(hint, 'receive password input must exist');
  assert.equal(hint.placeholder, '••••••••••••');
  assert.ok(
    hint.textWidth <= hint.innerWidth - 4,
    `hint ${JSON.stringify(hint.placeholder)} width ${hint.textWidth} must fit input ${hint.innerWidth}`,
  );
}
async function assertDesktopTypography(page) {
  const heading = await leafTextStyleOrFail(page, 'Отправить по ссылке', 'H2');
  const support = await leafTextStyleOrFail(page, 'До 10 файлов, общий размер до 100 МБ');
  assert.equal(heading.fontSize, '32px', 'wide heading size');
  assert.equal(support.fontSize, '12px', 'desktop supporting caption size');
}
async function sidebarNavStyles(page) {
  const indexOne = await leafTextStyleOrFail(page, '[1]');
  const indexTwo = await leafTextStyleOrFail(page, '[2]');
  const indexThree = await leafTextStyleOrFail(page, '[3]');
  const indexFour = await leafTextStyleOrFail(page, '[4]');
  const upload = await leafTextStyleOrFail(page, 'Отправить по ссылке');
  const uploadCode = await leafTextStyleOrFail(page, 'Отправить по коду');
  const receive = await leafTextStyleOrFail(page, 'Получить по ссылке');
  const receiveCode = await leafTextStyleOrFail(page, 'Получить по коду');
  return { indexOne, indexTwo, indexThree, indexFour, upload, uploadCode, receive, receiveCode };
}
function assertSidebarNavFonts(nav) {
  for (const [node, label] of [
    [nav.indexOne, '[1]'],
    [nav.indexTwo, '[2]'],
    [nav.indexThree, '[3]'],
    [nav.indexFour, '[4]'],
    [nav.upload, 'send link navigation'],
    [nav.uploadCode, 'send code navigation'],
    [nav.receive, 'receive link navigation'],
    [nav.receiveCode, 'receive code navigation'],
  ]) {
    assert.equal(node.fontSize, '15px', `${label} font size`);
    assert.equal(node.lineHeight, '20px', `${label} line height`);
  }
}
function assertSidebarNavSpacing(nav) {
  for (const [indexNode, labelNode, label] of [
    [nav.indexOne, nav.upload, 'send link'],
    [nav.indexTwo, nav.uploadCode, 'send code'],
    [nav.indexThree, nav.receive, 'receive link'],
    [nav.indexFour, nav.receiveCode, 'receive code'],
  ]) {
    assert.ok(
      Math.abs(indexNode.y - labelNode.y) <= 0.5,
      `navigation index and ${label} label must share a starting baseline`,
    );
  }
  for (const [first, second, label] of [
    [nav.indexOne, nav.indexTwo, 'index step 1'],
    [nav.indexTwo, nav.indexThree, 'index step 2'],
    [nav.indexThree, nav.indexFour, 'index step 3'],
    [nav.upload, nav.uploadCode, 'send label step'],
    [nav.uploadCode, nav.receive, 'receive label step'],
    [nav.receive, nav.receiveCode, 'receive code label step'],
  ]) {
    assert.ok(
      Math.abs(second.y - first.y - 32) <= 1,
      `desktop navigation steps must be 32px (${label} ${second.y - first.y})`,
    );
  }
}
async function wideDesktopBoxes(page) {
  const brand = await leafTextStyleOrFail(page, 'SENDLY');
  const heading = await leafTextStyleOrFail(page, 'Отправить по ссылке', 'H2');
  const support = await leafTextStyleOrFail(page, 'До 10 файлов, общий размер до 100 МБ');
  const picker = await pickerBox(page);
  return { brand, heading, support, picker };
}
function assertWideRegionStart(boxes, width) {
  const regionLeft = boxes.brand.x - 61;
  const expectedLeft = (width - 1728) / 2;
  assert.ok(
    Math.abs(regionLeft - expectedLeft) <= 1.5,
    `1728px region left ${regionLeft} must be centered at ${expectedLeft}`,
  );
}
function assertWideRegionContains(boxes) {
  const regionLeft = boxes.brand.x - 61;
  for (const [box, label] of [
    [boxes.brand, 'brand'],
    [boxes.heading, 'heading'],
    [boxes.support, 'supporting text'],
    [boxes.picker, 'picker'],
  ]) {
    assert.ok(
      box.x >= regionLeft - 0.5 && box.x + box.width <= regionLeft + 1728 + 0.5,
      `${label} must stay inside the centered 1728px region`,
    );
  }
}

test('responsive shell aligns navigation, titles, panels and fields including long names', async () => {
  const desktop = await newPage({ viewport: { width: 1440, height: 1100 } });
  try {
    await desktop.page.goto(origin);
    await waitForUploadReady(desktop.page);
    const headingBox = await assertDesktopNavigation(desktop.page);
    await assertDesktopPanel(desktop.page, headingBox);
    const fields = await desktopPasswordFields(desktop.page);
    assertDesktopFieldHeights(fields);
    assertDesktopFieldCenters(fields);
    await assertDesktopExpiryDropdown(desktop.page, fields.expiry);
  } finally {
    await desktop.context.close();
  }
  for (const width of [320, 390, 768]) {
    await assertNarrowViewport(width);
  }
});

test('narrow header uses a two-line menu toggle and GitHub link', async () => {
  const { context, page } = await newPage({ viewport: { width: 390, height: 900 } });
  try {
    await page.goto(origin);
    await waitForUploadReady(page);
    const menu = await roleBox(page, 'button', 'Открыть меню');
    const github = await roleBox(page, 'link', 'Sendly на GitHub');
    assert.equal(
      await page.getByRole('link', { name: 'Sendly на GitHub', exact: true }).getAttribute('href'),
      'https://github.com/vexner67/sendly',
    );
    const closed = await headerMenuBands(page, menu);
    assert.equal(closed.length, 2, 'closed menu toggle must show exactly two lines');
    for (const band of closed) {
      assert.ok(
        band.width >= 14 && band.width <= 18,
        `menu line width ${band.width} must match the 16px two-line toggle`,
      );
      assert.ok(band.height <= 3, `menu line height ${band.height} must stay thin`);
    }
    assert.ok(
      closed[1].top - closed[0].bottom - 1 >= 4,
      'menu lines must be separated vertically',
    );
    await context.route('https://github.com/vexner67/sendly', (route) =>
      route.fulfill({ status: 200, contentType: 'text/html', body: '<title>GitHub</title>' }),
    );
    const popupPromise = context.waitForEvent('page');
    await clickRole(page, 'link', 'Sendly на GitHub');
    const popup = await popupPromise;
    await popup.waitForLoadState('domcontentloaded');
    assert.equal(popup.url(), 'https://github.com/vexner67/sendly');
    assert.equal(await popup.evaluate(() => window.opener), null, 'GitHub link must not expose an opener');
    await popup.close();
    await clickRole(page, 'button', 'Открыть меню');
    const close = await waitForRole(page, 'button', 'Закрыть меню');
    const expanded = await page.evaluate(
      () => document.querySelector('[aria-label="Закрыть меню"]')?.getAttribute('aria-expanded'),
    );
    assert.equal(expanded, 'true', 'menu toggle must expose its expanded state');
    await page.waitForTimeout(300);
    const opened = await headerMenuBands(page, await locatorBox(close));
    assert.equal(opened.length, 1, 'open menu toggle must form a single X mark');
    assert.ok(opened[0].height >= 10, 'open menu toggle must rotate both lines into an X');
    assert.ok(opened[0].width >= 10, 'open menu toggle must rotate both lines into an X');
    assert.ok(github.x + github.width <= menu.x, 'GitHub link stays left of the menu toggle');
  } finally {
    await context.close();
  }
});

test('picker label stays inside its control and centers wrapped lines at 320px', async () => {
  const { context, page } = await newPage({ viewport: { width: 320, height: 900 } });
  try {
    await page.goto(origin);
    await waitForUploadReady(page);
    await assertPickerWraps(page);
  } finally {
    await context.close();
  }
});

test('receive password hint fits its input and keeps the explicit label at 320px', async () => {
  const { context, page } = await newPage({ viewport: { width: 320, height: 900 } });
  try {
    await page.goto(`${origin}/#receive-code`);
    await waitForRole(page, 'heading', 'Получить по коду');
    await assertReceiveLabel(page);
    await assertReceiveHint(page);
  } finally {
    await context.close();
  }
});

test('desktop typography and numbered sidebar match the site scale', async () => {
  const { context, page } = await newPage({ viewport: { width: 1440, height: 1100 } });
  try {
    await page.goto(origin);
    await waitForUploadReady(page);
    await assertDesktopTypography(page);
    const nav = await sidebarNavStyles(page);
    assertSidebarNavFonts(nav);
    assertSidebarNavSpacing(nav);
  } finally {
    await context.close();
  }
});

test('wide desktop centers sidebar and content inside a 1728px region', async () => {
  const width = 2200;
  const { context, page } = await newPage({ viewport: { width, height: 1100 } });
  try {
    await page.goto(origin);
    await waitForUploadReady(page);
    const boxes = await wideDesktopBoxes(page);
    assertWideRegionStart(boxes, width);
    assertWideRegionContains(boxes);
  } finally {
    await context.close();
  }
});

test('selected files dock right of the desktop form and stack below on narrow layouts', async () => {
  for (const width of [1440, 1021]) {
    const { context, page } = await newPage({ viewport: { width, height: 1000 } });
    try {
      await page.goto(origin);
      await waitForUploadReady(page);
      await chooseFiles(page, [
        fileEntry('dock-a.txt', Buffer.from('alpha')),
        fileEntry('dock-b.txt', Buffer.from('beta')),
      ]);
      await waitForText(page, 'dock-b.txt');
      await waitForMotion(page, '.selected-files-panel');
      const boxes = await uploadLayoutBoxes(page);
      assert.ok(boxes.form && boxes.panel, `upload form and files panel must exist at ${width}px`);
      assert.ok(
        Math.abs(boxes.panel.width - 240) <= 1,
        `selected files panel width ${boxes.panel.width} must be 240px at ${width}px`,
      );
      assert.ok(
        Math.abs(boxes.panel.x - (boxes.form.x + boxes.form.width + 16)) <= 1.5,
        `panel x ${boxes.panel.x} must be 16px right of form right ${boxes.form.x + boxes.form.width} at ${width}px`,
      );
      assert.ok(
        Math.abs(boxes.panel.y - boxes.form.y) <= 1.5,
        `panel top ${boxes.panel.y} must align with form top ${boxes.form.y} at ${width}px`,
      );
      assert.ok(
        boxes.scrollWidth <= width + 1,
        `desktop layout must not overflow ${width}px (scrollWidth ${boxes.scrollWidth})`,
      );
    } finally {
      await context.close();
    }
  }
  for (const width of [1020, 390]) {
    const { context, page } = await newPage({ viewport: { width, height: 1000 } });
    try {
      await page.goto(origin);
      await waitForUploadReady(page);
      await chooseFiles(page, [fileEntry('stack-a.txt', Buffer.from('alpha'))]);
      await waitForText(page, 'stack-a.txt');
      await waitForMotion(page, '.selected-files-panel');
      const boxes = await uploadLayoutBoxes(page);
      assert.ok(boxes.form && boxes.panel, `upload form and files panel must exist at ${width}px`);
      assert.ok(
        Math.abs(boxes.panel.x - boxes.form.x) <= 1.5 &&
          Math.abs(boxes.panel.width - boxes.form.width) <= 1.5,
        `panel must be full width below the form at ${width}px`,
      );
      assert.ok(
        Math.abs(boxes.panel.y - (boxes.form.y + boxes.form.height + 16)) <= 1.5,
        `panel top ${boxes.panel.y} must sit 16px below form bottom at ${width}px`,
      );
      assert.ok(
        boxes.scrollWidth <= width + 1,
        `stacked layout must not overflow ${width}px (scrollWidth ${boxes.scrollWidth})`,
      );
    } finally {
      await context.close();
    }
  }
});

test('screen and selected-files transitions animate once without replay while typing', async () => {
  const { context, page } = await newPage({ viewport: { width: 1440, height: 1100 } });
  try {
    await page.goto(origin);
    await waitForUploadReady(page);
    const initial = await motionInfo(page, '.screen');
    assert.ok(initial, 'screen wrapper must exist');
    assert.equal(initial.className.includes('screen-enter'), false, 'initial screen must not animate');
    await clickRole(page, 'button', 'Отправить по коду');
    await waitForRole(page, 'heading', 'Отправить по коду');
    const screen = await motionInfo(page, '.screen');
    assert.ok(screen.className.includes('screen-enter'), 'route change must fade in the screen');
    assert.match(screen.animationName, /screen-enter/);
    const screenMs = parseFloat(screen.animationDuration) * 1000;
    assert.ok(screenMs >= 120 && screenMs <= 180, `screen fade ${screenMs}ms must be 120-180ms`);
    assertOpacityFade(await motionFrames(page, '.screen'), 'screen');
    const exitingScreen = await exitGhosts(page, '.screen');
    assert.equal(exitingScreen.length, 1, 'previous screen must fade out as an exit ghost');
    assert.ok(exitingScreen[0].className.includes('exit-screen'));
    assert.match(exitingScreen[0].animationName, /screen-exit/);
    assert.ok(Math.abs(parseFloat(exitingScreen[0].animationDuration) - 0.12) < 0.001);
    await waitForMotion(page, '.screen');
    await fillField(page, 'Пароль (обязательно)', 'motion-pass');
    const afterTyping = await motionInfo(page, '.screen');
    assert.equal(
      afterTyping.className.includes('screen-enter'),
      false,
      'typing must not replay the screen fade',
    );
    assert.equal(afterTyping.animationName, 'none');

    await chooseFiles(page, [fileEntry('motion-a.txt', Buffer.from('a'))]);
    await waitForText(page, 'motion-a.txt');
    const panel = await motionInfo(page, '.selected-files-panel');
    assert.ok(panel, 'selected files panel must exist');
    assert.ok(panel.className.includes('motion-panel-enter'), 'new files panel must slide/fade in');
    assert.match(panel.animationName, /panel-enter/);
    const panelMs = parseFloat(panel.animationDuration) * 1000;
    assert.ok(panelMs >= 120 && panelMs <= 180, `panel enter ${panelMs}ms must be 120-180ms`);
    const panelFrames = await motionFrames(page, '.selected-files-panel');
    assertOpacityFade(panelFrames, 'selected files panel', { allowTransform: true });
    assert.ok(
      panelFrames[0].transform?.includes('translateX(12px)'),
      `panel enter must start 12px right, got ${panelFrames[0].transform}`,
    );
    await waitForMotion(page, '.selected-files-panel');
    await fillField(page, 'Пароль (обязательно)', 'motion-pass-2');
    const afterPanelTyping = await motionInfo(page, '.selected-files-panel');
    assert.ok(afterPanelTyping, 'selected files panel must survive typing');
    assert.equal(
      afterPanelTyping.className.includes('motion-panel-enter'),
      false,
      'typing must not replay the selected files panel animation',
    );
    assert.equal(afterPanelTyping.animationName, 'none');

    await chooseFiles(page, [fileEntry('motion-b.txt', Buffer.from('b'))], 'Добавить файлы');
    await waitForText(page, 'motion-b.txt');
    const added = await motionInfo(page, '.selected-files-panel');
    assert.ok(added.className.includes('motion-panel-enter'), 'adding a file must animate the panel');
    await waitForMotion(page, '.selected-files-panel');
    await clickRole(page, 'button', 'Убрать motion-a.txt');
    await waitForTextGone(page, 'motion-a.txt');
    const removed = await motionInfo(page, '.selected-files-panel');
    assert.ok(
      removed.className.includes('motion-panel-enter'),
      'removing a file must animate the panel',
    );
    await waitForMotion(page, '.selected-files-panel');
  } finally {
    await context.close();
  }
});

test('error notices, menus and delete dialog animate only when newly shown', async () => {
  const { context, page } = await newPage({ viewport: { width: 1280, height: 1100 } });
  try {
    await page.route('**/api/v1/files', (route) => {
      if (route.request().method() !== 'POST') return route.continue();
      return route.fulfill({ status: 503, json: { error: 'busy' } });
    });
    await page.goto(origin);
    await waitForUploadReady(page);
    await clickRole(page, 'combobox', 'Срок хранения');
    await waitForRole(page, 'option', '1 час');
    let ttl = await motionInfo(page, '.ttl-menu');
    assert.ok(ttl && ttl.className.includes('motion-fade-enter'), 'opening the expiry menu fades it in');
    assert.match(ttl.animationName, /fade-enter/);
    assert.ok(Math.abs(parseFloat(ttl.animationDuration) - 0.18) < 0.001);
    assertOpacityFade(await motionFrames(page, '.ttl-menu'), 'expiry menu');
    await page.evaluate(() => {
      document.querySelector('.ttl-menu').dataset.hoverMarker = 'keep';
    });
    const hourOption = page.getByRole('option', { name: '1 час', exact: true }).first();
    const hourBox = await locatorBox(hourOption);
    await page.mouse.move(hourBox.x + hourBox.width / 2, hourBox.y + hourBox.height / 2);
    await page.waitForTimeout(220);
    const hoverState = await page.evaluate(() => {
      const menu = document.querySelector('[data-sendly-ui] .ttl-menu');
      const options = [...menu.querySelectorAll('.menu-option')];
      return {
        marker: menu.dataset.hoverMarker,
        highlighted: options
          .filter((option) => option.classList.contains('highlighted'))
          .map((option) => option.getAttribute('aria-label') || option.textContent.trim()),
        highlightedBackgrounds: options
          .filter((option) => getComputedStyle(option).backgroundColor === 'rgb(245, 245, 245)')
          .map((option) => option.getAttribute('aria-label') || option.textContent.trim()),
      };
    });
    assert.equal(hoverState.marker, 'keep', 'hovering must update highlight without re-rendering');
    assert.deepEqual(hoverState.highlighted, ['1 час'], 'exactly the hovered option stays highlighted');
    assert.deepEqual(hoverState.highlightedBackgrounds, ['1 час']);
    await page.keyboard.press('ArrowDown');
    await page.waitForFunction(
      () =>
        (document.querySelector('.ttl-menu .menu-option.highlighted')?.textContent || '').includes(
          '12 часов',
        ),
    );
    await page.waitForTimeout(220);
    const keyboardState = await page.evaluate(() => {
      const menu = document.querySelector('[data-sendly-ui] .ttl-menu');
      const options = [...menu.querySelectorAll('.menu-option')];
      return {
        highlighted: options
          .filter((option) => option.classList.contains('highlighted'))
          .map((option) => option.getAttribute('aria-label') || option.textContent.trim()),
        highlightedBackgrounds: options
          .filter((option) => getComputedStyle(option).backgroundColor === 'rgb(245, 245, 245)')
          .map((option) => option.getAttribute('aria-label') || option.textContent.trim()),
      };
    });
    assert.deepEqual(keyboardState.highlighted, ['12 часов']);
    assert.deepEqual(
      keyboardState.highlightedBackgrounds,
      ['12 часов'],
      'keyboard selection must not double-highlight the resting pointer option',
    );
    ttl = await motionInfo(page, '.ttl-menu');
    assert.ok(
      ttl && !ttl.className.includes('motion-fade-enter'),
      'changing expiry highlight must not replay the open animation',
    );
    assert.equal(ttl.animationName, 'none');
    await page.keyboard.press('Escape');
    await waitForNoRole(page, 'option', '1 час');
    const ttlExit = await exitGhosts(page, '.ttl-menu');
    assert.equal(ttlExit.length, 1, 'closed expiry menu must fade out as an exit ghost');
    assert.ok(ttlExit[0].className.includes('exit-fade'));
    assert.match(ttlExit[0].animationName, /fade-exit/);
    assert.ok(Math.abs(parseFloat(ttlExit[0].animationDuration) - 0.12) < 0.001);

    await clickRole(page, 'button', 'Language');
    await waitForRole(page, 'option', 'English');
    const language = await motionInfo(page, '.language-menu');
    assert.ok(
      language && language.className.includes('motion-fade-enter'),
      'opening the language menu fades it in',
    );
    assert.match(language.animationName, /fade-enter/);
    assertOpacityFade(await motionFrames(page, '.language-menu'), 'language menu');
    await page.keyboard.press('Escape');
    await waitForNoRole(page, 'option', 'English');
    const languageExit = await exitGhosts(page, '.language-menu');
    assert.equal(languageExit.length, 1, 'closed language menu must fade out as an exit ghost');
    assert.ok(languageExit[0].className.includes('exit-fade'));

    await chooseFiles(page, [fileEntry('notice.txt', Buffer.from('x'))]);
    await waitForText(page, 'notice.txt');
    await submitUpload(page);
    await waitForText(page, 'Сервис занят. Повторите позже');
    const notice = await motionInfo(page, '.error-notice');
    assert.ok(notice && notice.className.includes('motion-notice-enter'), 'new notice must rise in');
    assert.match(notice.animationName, /notice-enter/);
    const noticeMs = parseFloat(notice.animationDuration) * 1000;
    assert.ok(noticeMs >= 120 && noticeMs <= 180, `notice enter ${noticeMs}ms must be 120-180ms`);
    const noticeFrames = await motionFrames(page, '.error-notice');
    assertOpacityFade(noticeFrames, 'error notice', { allowTransform: true });
    assert.ok(
      noticeFrames[0].transform?.includes('translateY(8px)'),
      `notice must start 8px below, got ${noticeFrames[0].transform}`,
    );
    const noticeClose = page.locator('[data-sendly-ui] .error-notice-close');
    assert.equal(
      (await computedStyle(noticeClose, ['fontSize'])).fontSize,
      '13px',
      'notice close glyph must use the Rune body size',
    );
    await waitForMotion(page, '.error-notice');
    await clickRole(page, 'button', 'Language');
    await waitForRole(page, 'option', 'English');
    const stableNotice = await motionInfo(page, '.error-notice');
    assert.ok(stableNotice, 'error notice must stay visible while switching menus');
    assert.equal(
      stableNotice.className.includes('motion-notice-enter'),
      false,
      'unrelated renders must not replay the error notice animation',
    );
    assert.equal(stableNotice.animationName, 'none');
    await page.keyboard.press('Escape');
    await waitForNoRole(page, 'option', 'English');
  } finally {
    await context.close();
  }
});

test('delete confirmation fades as one overlay each time it opens', async () => {
  const { context, page } = await newPage({ viewport: { width: 1280, height: 1100 } });
  try {
    await page.goto(origin);
    await waitForUploadReady(page);
    await chooseFiles(page, [fileEntry('dialog.txt', Buffer.from('dialog'))]);
    await waitForText(page, 'dialog.txt');
    await submitUpload(page);
    await readShareLink(page);
    await clickRole(page, 'button', 'Удалить');
    await waitForRole(page, 'dialog', 'Удалить передачу?');
    const dialog = await motionInfo(page, '.dialog');
    assert.equal(dialog.animationName, 'none', 'dialog itself must not run a separate animation');
    const overlay = await motionInfo(page, '.dialog-overlay');
    assert.ok(
      overlay && overlay.className.includes('motion-fade-enter'),
      'dialog overlay must fade in',
    );
    assert.match(overlay.animationName, /fade-enter/);
    assert.ok(Math.abs(parseFloat(overlay.animationDuration) - 0.18) < 0.001);
    assertOpacityFade(await motionFrames(page, '.dialog-overlay'), 'dialog overlay');
    await page.keyboard.press('Escape');
    const dialogExit = await exitGhosts(page, '.dialog-overlay');
    assert.equal(dialogExit.length, 1, 'closed dialog must fade out as an exit ghost');
    assert.ok(dialogExit[0].className.includes('exit-fade'));
    assert.match(dialogExit[0].animationName, /fade-exit/);
    await waitForNoRole(page, 'dialog', 'Удалить передачу?');
    await clickRole(page, 'button', 'Удалить');
    await waitForRole(page, 'dialog', 'Удалить передачу?');
    const reopened = await motionInfo(page, '.dialog-overlay');
    assert.ok(
      reopened.className.includes('motion-fade-enter'),
      'reopening the delete dialog must fade it in again',
    );
  } finally {
    await context.close();
  }
});

test('reduced motion disables enter animations and control transitions', async () => {
  const { context, page } = await newPage({
    viewport: { width: 1440, height: 1100 },
    reducedMotion: 'reduce',
  });
  try {
    await page.goto(origin);
    await waitForUploadReady(page);
    await clickRole(page, 'button', 'Отправить по коду');
    await waitForRole(page, 'heading', 'Отправить по коду');
    assert.equal(
      (await exitGhosts(page, '.screen')).length,
      0,
      'reduced motion must skip exit ghosts',
    );
    const screen = await motionInfo(page, '.screen');
    assert.ok(screen.className.includes('screen-enter'));
    assert.equal(parseFloat(screen.animationDuration), 0, 'reduced motion must zero screen fade');
    await chooseFiles(page, [fileEntry('reduced.txt', Buffer.from('x'))]);
    await waitForText(page, 'reduced.txt');
    const panel = await motionInfo(page, '.selected-files-panel');
    assert.ok(panel.className.includes('motion-panel-enter'));
    assert.equal(parseFloat(panel.animationDuration), 0, 'reduced motion must zero panel slide');
    const button = await motionInfo(page, '.btn');
    assert.ok(
      button.transitionDuration.split(',').every((value) => parseFloat(value) === 0),
      `reduced motion must zero control transitions (${button.transitionDuration})`,
    );
  } finally {
    await context.close();
  }
});

test('desktop shell keeps a fixed sidebar, legacy language coordinates and card spacing', async () => {
  const { context, page } = await newPage({ viewport: { width: 1440, height: 380 } });
  try {
    await page.goto(origin);
    await waitForUploadReady(page);
    await page.evaluate(() => window.scrollTo(0, document.documentElement.scrollHeight));
    await page.waitForFunction(() => window.scrollY > 0);
    const shell = await page.evaluate(() => {
      const sidebar = document.querySelector('[data-sendly-ui] .desktop-sidebar');
      const trigger = document.querySelector('[data-sendly-ui] .language-trigger');
      const sidebarRect = sidebar.getBoundingClientRect();
      const triggerRect = trigger.getBoundingClientRect();
      return {
        scrollY: window.scrollY,
        innerWidth: window.innerWidth,
        innerHeight: window.innerHeight,
        sidebarPosition: getComputedStyle(sidebar).position,
        sidebarTop: sidebarRect.top,
        sidebarHeight: sidebarRect.height,
        triggerRight: triggerRect.right,
        triggerBottom: triggerRect.bottom,
      };
    });
    assert.ok(shell.scrollY > 0);
    assert.equal(shell.sidebarPosition, 'sticky');
    assert.ok(Math.abs(shell.sidebarTop) <= 1, `sidebar must stay at viewport top, got ${shell.sidebarTop}`);
    assert.ok(
      Math.abs(shell.sidebarHeight - shell.innerHeight) <= 1,
      `sidebar must be viewport height, got ${shell.sidebarHeight}`,
    );
    assert.ok(
      Math.abs(shell.triggerRight - (shell.innerWidth - 24)) <= 1,
      `language trigger right ${shell.triggerRight} must be 24px from edge`,
    );
    assert.ok(
      Math.abs(shell.triggerBottom - (shell.innerHeight - 20)) <= 1,
      `language trigger bottom ${shell.triggerBottom} must be 20px from edge`,
    );
    await clickRole(page, 'button', 'Language');
    await waitForRole(page, 'option', 'English');
    const menu = await page.evaluate(() => {
      const trigger = document.querySelector('[data-sendly-ui] .language-trigger').getBoundingClientRect();
      const list = document.querySelector('[data-sendly-ui] .language-menu').getBoundingClientRect();
      return { right: list.right, bottom: list.bottom, width: list.width, triggerTop: trigger.top };
    });
    assert.ok(
      Math.abs(menu.right - (shell.innerWidth - 24)) <= 1.5,
      `language menu right ${menu.right} must align with trigger right`,
    );
    assert.ok(
      Math.abs(menu.bottom - (menu.triggerTop - 6)) <= 1.5,
      `language menu bottom ${menu.bottom} must sit 6px above trigger`,
    );
    assert.ok(Math.abs(menu.width - 160) <= 1, `language menu width ${menu.width} must be 160px`);
    await page.keyboard.press('Escape');
    await page.goto(`${origin}/unknown`);
    await waitForRole(page, 'heading', 'Страница не найдена');
    const notFoundGap = await page.evaluate(
      () => getComputedStyle(document.querySelector('[data-sendly-ui] .card')).rowGap,
    );
    assert.equal(notFoundGap, '12px', 'plain cards must keep the 12px Rune card gap');
  } finally {
    await context.close();
  }
});

test('desktop disabled controls keep normal appearance and default cursor', async () => {
  const { context, page } = await newPage({ viewport: { width: 1440, height: 900 } });
  try {
    await page.route('**/api/v1/config', (route) =>
      route.fulfill({ status: 503, json: { error: 'busy' } }),
    );
    await page.goto(origin);
    await waitForText(page, 'Сервис занят');
    for (const name of ['Создать ссылку', 'Выберите файлы или перетащите их сюда']) {
      const control = page.getByRole('button', { name, exact: true }).first();
      assert.equal(await control.isDisabled(), true);
      const style = await computedStyle(control, ['opacity', 'cursor']);
      assert.equal(style.opacity, '1', `${name} must not be dimmed when disabled`);
      assert.equal(style.cursor, 'default', `${name} must show the default disabled cursor`);
    }
  } finally {
    await context.close();
  }
});

test('desktop legacy cards, metadata and password errors keep Rune spacing', async () => {
  const { context, page } = await newPage({ viewport: { width: 1440, height: 1000 } });
  try {
    await page.goto(origin);
    await waitForUploadReady(page);
    await fillField(page, 'Пароль (необязательно)', 'x'.repeat(33));
    await waitForText(page, 'Пароль должен содержать до 32 символов');
    const passwordError = await page.evaluate(() => {
      const error = [...document.querySelectorAll('[data-sendly-ui] .inline-error')].find((node) =>
        (node.textContent || '').includes('Пароль должен содержать'),
      );
      if (!error) return null;
      return {
        parentClass: error.parentElement.className,
        previousClass: error.previousElementSibling?.className || '',
      };
    });
    assert.ok(passwordError, 'over-long password error must render');
    assert.ok(
      passwordError.parentClass.includes('form-body'),
      `password error must live in the form body, got ${passwordError.parentClass}`,
    );
    assert.ok(
      passwordError.previousClass.includes('upload-row'),
      `password error must follow the expiry/password row, got ${passwordError.previousClass}`,
    );

    const id = 'abcdefghijklmnopqrstuvwxyz123456';
    await page.route(`**/api/v1/files/${id}`, (route) =>
      route.fulfill({
        json: {
          id,
          name: 'old.txt',
          size: 3,
          created_at: new Date().toISOString(),
          expires_at: new Date(Date.now() + 3600000).toISOString(),
          password_protected: true,
          encryption: 'server_side_aes_256_gcm',
        },
      }),
    );
    await page.goto(`${origin}/f/${id}`);
    await waitForRole(page, 'heading', 'Получение файла');
    await waitForText(page, 'Этот файл загружен');
    const spacing = await page.evaluate(() => {
      const card = document.querySelector('[data-sendly-ui] .card');
      const metadata = document.querySelector('[data-sendly-ui] .metadata-summary');
      return {
        cardGap: card ? getComputedStyle(card).rowGap : null,
        metadataGap: metadata ? getComputedStyle(metadata).rowGap : null,
      };
    });
    assert.equal(spacing.cardGap, '12px', 'legacy file card must use the 12px Rune card gap');
    assert.equal(spacing.metadataGap, '4px', 'legacy metadata summary must use a 4px gap');
  } finally {
    await context.close();
  }
});

test('required password bubble floats above its input without shifting layout', async () => {
  const { context, page } = await newPage({ viewport: { width: 1440, height: 1000 } });
  try {
    await page.goto(`${origin}/#send-code`);
    await waitForRole(page, 'heading', 'Отправить по коду');
    await waitForUploadReady(page);
    const card = page.locator('[data-sendly-ui] .primary-form').first();
    const heightBefore = (await locatorBox(card)).height;
    await clickRole(page, 'button', 'Создать код');
    await waitForText(page, 'Заполните это поле');
    const info = await page.evaluate(() => {
      const input = document.querySelector('[data-sendly-ui] [data-field="upload-password"]');
      const alert = document.querySelector('[data-sendly-ui] .required-alert');
      const panel = document.querySelector('[data-sendly-ui] .primary-form');
      if (!input || !alert || !panel) return null;
      const inputRect = input.getBoundingClientRect();
      const alertRect = alert.getBoundingClientRect();
      const style = getComputedStyle(alert);
      const animation = alert.getAnimations()[0];
      return {
        gapAbove: inputRect.top - alertRect.bottom,
        centerDelta: Math.abs(inputRect.left + inputRect.width / 2 - (alertRect.left + alertRect.width / 2)),
        cardHeight: panel.getBoundingClientRect().height,
        alertClass: alert.className,
        animationName: style.animationName,
        animationDuration: style.animationDuration,
        frames: animation ? animation.effect.getKeyframes() : [],
        activeLabel: document.activeElement?.getAttribute('aria-label') || '',
      };
    });
    assert.ok(info, 'required alert must render');
    assert.ok(Math.abs(info.gapAbove - 8) <= 1.5, `bubble must sit 8px above input, got ${info.gapAbove}`);
    assert.ok(info.centerDelta <= 1.5, `bubble must center on input, got delta ${info.centerDelta}`);
    assert.ok(Math.abs(info.cardHeight - heightBefore) <= 0.5, 'bubble must not shift layout');
    assert.equal(info.activeLabel, 'Пароль (обязательно)');
    assert.ok(info.alertClass.includes('motion-fade-enter'));
    assert.match(info.animationName, /fade-enter/);
    assert.ok(Math.abs(parseFloat(info.animationDuration) - 0.18) < 0.001);
    assertOpacityFade(info.frames, 'required alert');
    await fillField(page, 'Пароль (обязательно)', 'secret');
    await waitForTextGone(page, 'Заполните это поле');
    const heightAfter = (await locatorBox(card)).height;
    assert.ok(Math.abs(heightAfter - heightBefore) <= 0.5, 'clearing bubble must not shift layout');
  } finally {
    await context.close();
  }
});

test('upload progress status fades once while status text updates stay stable', async () => {
  const { context, page } = await newPage({ viewport: { width: 1440, height: 1000 } });
  let release;
  const gate = new Promise((resolve) => {
    release = resolve;
  });
  try {
    await page.route('**/api/v1/files', async (route) => {
      if (route.request().method() !== 'POST') return route.continue();
      await gate;
      return route.continue();
    });
    await page.goto(origin);
    await waitForUploadReady(page);
    await chooseFiles(page, [fileEntry('status.txt', Buffer.from('status'))]);
    await waitForText(page, 'status.txt');
    const first = await page.evaluate(() => {
      document.querySelector('[data-sendly-ui] [data-action="submit-upload"]')?.click();
      const status = document.querySelector('[data-sendly-ui] .status-box');
      if (!status) return null;
      const style = getComputedStyle(status);
      const animation = status.getAnimations()[0];
      return {
        text: status.textContent,
        className: status.className,
        animationName: style.animationName,
        frames: animation ? animation.effect.getKeyframes() : [],
        panelVisible: Boolean(document.querySelector('[data-sendly-ui] .selected-files-panel')),
      };
    });
    assert.ok(first, 'upload status must render immediately');
    assert.ok(first.text.includes('Подготовка'), `expected preparation status, got ${first.text}`);
    assert.ok(first.className.includes('motion-fade-enter'), 'upload status must fade in');
    assert.match(first.animationName, /fade-enter/);
    assertOpacityFade(first.frames, 'upload status');
    assert.equal(first.panelVisible, false, 'selected-files panel hides while upload is busy');
    await waitForText(page, 'Отправка…');
    const updated = await motionInfo(page, '.status-box');
    assert.ok(updated, 'upload status must remain visible while sending');
    assert.equal(updated.className.includes('motion-fade-enter'), false, 'status update must not replay fade');
    assert.equal(updated.animationName, 'none');
    release();
    await readShareLink(page);
  } finally {
    release();
    await context.close();
  }
});

test('narrow upload keeps the selected-files panel visible while busy', async () => {
  const { context, page } = await newPage({ viewport: { width: 390, height: 900 } });
  let release;
  const gate = new Promise((resolve) => {
    release = resolve;
  });
  try {
    await page.route('**/api/v1/files', async (route) => {
      if (route.request().method() !== 'POST') return route.continue();
      await gate;
      return route.continue();
    });
    await page.goto(origin);
    await waitForUploadReady(page);
    await chooseFiles(page, [fileEntry('narrow-busy.txt', Buffer.from('busy'))]);
    await waitForText(page, 'narrow-busy.txt');
    const first = await page.evaluate(() => {
      document.querySelector('[data-sendly-ui] [data-action="submit-upload"]')?.click();
      return {
        status: document.querySelector('[data-sendly-ui] .status-box')?.textContent || '',
        panelVisible: Boolean(document.querySelector('[data-sendly-ui] .selected-files-panel')),
      };
    });
    assert.ok(first.status.includes('Подготовка'), `expected preparation status, got ${first.status}`);
    assert.equal(first.panelVisible, true, 'narrow selected-files panel must remain during upload');
    assert.equal(
      (await exitGhosts(page, '.selected-files-panel')).length,
      0,
      'narrow upload must not spawn a panel exit ghost',
    );
    release();
    await readShareLink(page);
  } finally {
    release();
    await context.close();
  }
});

test('file download and cancel status boxes fade in and out', async () => {
  const { context, page } = await newPage({
    viewport: { width: 1440, height: 1000 },
    acceptDownloads: true,
  });
  try {
    await page.goto(origin);
    await waitForUploadReady(page);
    await chooseFiles(page, [fileEntry('status-file.txt', Buffer.from('file status'))]);
    await waitForText(page, 'status-file.txt');
    await submitUpload(page);
    const link = await readShareLink(page);
    const id = new URL(link).pathname.split('/').at(-1);

    const recipient = await context.newPage();
    await recipient.goto(link);
    await waitForRole(recipient, 'heading', 'Файл готов');
    const downloadPromise = recipient.waitForEvent('download');
    await clickRole(recipient, 'button', 'Скачать: status-file.txt');
    await downloadPromise;
    await waitForText(recipient, 'Скачивание началось');
    const readyStatus = await motionInfo(recipient, '.status-box');
    assert.ok(
      readyStatus && readyStatus.className.includes('motion-fade-enter'),
      'download status must fade in',
    );
    assert.match(readyStatus.animationName, /fade-enter/);
    await recipient.close();

    const cancelled = await context.newPage();
    await cancelled.route(`**/api/v1/files/${id}/download`, async (route) => {
      await new Promise((done) => setTimeout(done, 1500));
      return route.continue();
    });
    await cancelled.goto(link);
    await waitForRole(cancelled, 'button', 'Отмена');
    await clickRole(cancelled, 'button', 'Отмена');
    await waitForText(cancelled, 'Операция отменена или время ожидания истекло');
    const cancelStatus = await motionInfo(cancelled, '.status-box');
    assert.ok(
      cancelStatus && cancelStatus.className.includes('motion-fade-enter'),
      'cancel status must fade in',
    );
    assert.match(cancelStatus.animationName, /fade-enter/);
    await clickRole(cancelled, 'button', 'Повторить');
    const cancelExit = await exitGhosts(cancelled, '.status-box');
    assert.equal(cancelExit.length, 1, 'cleared file status must fade out as an exit ghost');
    assert.ok(cancelExit[0].className.includes('exit-fade'));
    assert.match(cancelExit[0].animationName, /fade-exit/);
    await cancelled.close();
  } finally {
    await context.close();
  }
});

test('closing menus, dismissing notices and clearing transient UI fade out', async () => {
  const { context, page } = await newPage({ viewport: { width: 1440, height: 1000 } });
  try {
    await page.goto(origin);
    await waitForUploadReady(page);
    await clickRole(page, 'button', 'Создать ссылку');
    await waitForText(page, 'Выберите файлы');
    await clickRole(page, 'button', 'Закрыть ошибку');
    const noticeExit = await exitGhosts(page, '.error-notice');
    assert.equal(noticeExit.length, 1, 'dismissed notice must fade out as an exit ghost');
    assert.ok(noticeExit[0].className.includes('exit-notice'));
    assert.match(noticeExit[0].animationName, /notice-exit/);
    assert.ok(Math.abs(parseFloat(noticeExit[0].animationDuration) - 0.12) < 0.001);

    await page.goto(`${origin}/#send-code`);
    await waitForRole(page, 'heading', 'Отправить по коду');
    await waitForUploadReady(page);
    await clickRole(page, 'button', 'Создать код');
    await waitForText(page, 'Заполните это поле');
    await fillField(page, 'Пароль (обязательно)', 'secret');
    const requiredExit = await exitGhosts(page, '.required-alert');
    assert.equal(requiredExit.length, 1, 'cleared required bubble must fade out as a ghost');
    assert.ok(requiredExit[0].className.includes('exit-fade'));
    assert.match(requiredExit[0].animationName, /fade-exit/);
    await waitForTextGone(page, 'Заполните это поле');

    await page.goto(origin);
    await waitForUploadReady(page);
    await chooseFiles(page, [fileEntry('last.txt', Buffer.from('x'))]);
    await waitForText(page, 'last.txt');
    await waitForMotion(page, '.selected-files-panel');
    await clickRole(page, 'button', 'Убрать last.txt');
    const panelExit = await exitGhosts(page, '.selected-files-panel');
    assert.equal(panelExit.length, 1, 'removed last-file panel must fade out as a ghost');
    assert.ok(panelExit[0].className.includes('exit-panel'));
    assert.match(panelExit[0].animationName, /panel-exit/);
    assert.ok(Math.abs(parseFloat(panelExit[0].animationDuration) - 0.12) < 0.001);
    await waitForTextGone(page, 'last.txt');
    await page.waitForTimeout(300);
    assert.equal((await exitGhosts(page, '*')).length, 0, 'exit ghost layer clears after transitions');
  } finally {
    await context.close();
  }
});

test('desktop navigation, inputs and buttons keep Rune highlights and focus rings', async () => {
  const { context, page } = await newPage({ viewport: { width: 1440, height: 1000 } });
  try {
    await page.goto(origin);
    await waitForUploadReady(page);
    const navUpload = page.getByRole('button', { name: 'Отправить по ссылке', exact: true }).first();
    const navCode = page.getByRole('button', { name: 'Отправить по коду', exact: true }).first();
    const navColors = async (locator) =>
      locator.evaluate((node) => ({
        label: getComputedStyle(node.querySelector('.nav-label')).color,
        index: getComputedStyle(node.querySelector('.nav-index')).color,
      }));
    const activeNav = await navColors(navUpload);
    assert.equal(activeNav.label, 'rgb(22, 22, 22)');
    assert.equal(activeNav.index, 'rgb(22, 22, 22)');
    const inactiveNav = await navColors(navCode);
    assert.equal(inactiveNav.label, 'rgb(92, 92, 92)', 'inactive nav label must stay muted');
    assert.equal(inactiveNav.index, 'rgb(116, 116, 116)', 'inactive nav index must use faint');
    const codeBox = await locatorBox(navCode);
    await page.mouse.move(codeBox.x + codeBox.width / 2, codeBox.y + codeBox.height / 2);
    await page.waitForTimeout(220);
    const hoveredNav = await navColors(navCode);
    assert.equal(hoveredNav.label, 'rgb(22, 22, 22)');
    assert.equal(hoveredNav.index, 'rgb(22, 22, 22)');
    await page.mouse.down();
    await page.waitForTimeout(180);
    assert.ok(
      Math.abs((await pressScale(navCode)) - 0.985) < 0.002,
      'navigation must press-scale to 0.985',
    );
    await page.mouse.move(1, 1);
    await page.mouse.up();
    await page.waitForTimeout(200);

    await page.evaluate(() => document.activeElement?.blur());
    await page.keyboard.press('Tab');
    const navFocus = await page.evaluate(() => {
      const active = document.activeElement;
      const style = getComputedStyle(active);
      return {
        className: active.getAttribute('class') || '',
        width: style.outlineWidth,
        style: style.outlineStyle,
        color: style.outlineColor,
        offset: style.outlineOffset,
      };
    });
    assert.ok(navFocus.className.includes('nav-item'), 'Tab must focus a navigation item');
    assert.equal(navFocus.width, '2px');
    assert.equal(navFocus.style, 'solid');
    assert.equal(navFocus.color, 'rgb(59, 92, 246)');
    assert.equal(navFocus.offset, '2px');

    const password = page.getByRole('textbox', { name: 'Пароль (необязательно)', exact: true }).first();
    const passwordBox = await locatorBox(password);
    await page.mouse.move(passwordBox.x + passwordBox.width / 2, passwordBox.y + passwordBox.height / 2);
    await page.waitForTimeout(220);
    assert.equal(
      (await computedStyle(password, ['backgroundColor'])).backgroundColor,
      'rgb(245, 245, 245)',
      'input hover must use input-hover fill',
    );
    await page.mouse.click(passwordBox.x + passwordBox.width / 2, passwordBox.y + passwordBox.height / 2);
    await page.waitForTimeout(220);
    const inputFocus = await computedStyle(password, ['backgroundColor', 'outlineStyle', 'boxShadow']);
    assert.equal(inputFocus.backgroundColor, 'rgb(255, 255, 255)');
    assert.equal(inputFocus.outlineStyle, 'none', 'text input must not show the browser outline');
    assert.ok(
      inputFocus.boxShadow.includes('rgb(59, 92, 246) 0px 0px 0px 1px inset'),
      `text input focus must use an inset 1px accent ring, got ${inputFocus.boxShadow}`,
    );

    await page.goto(`${origin}/#receive`);
    await waitForRole(page, 'heading', 'Получить по ссылке');
    const linkField = page.getByRole('textbox', { name: 'Ссылка на файлы', exact: true }).first();
    await fillField(page, 'Ссылка на файлы', 'not-a-link');
    await clickRole(page, 'button', 'Продолжить');
    await waitForText(page, 'Вставьте полную ссылку');
    const linkError = await motionInfo(page, '.inline-error');
    assert.ok(
      linkError && linkError.className.includes('motion-fade-enter'),
      'inline validation error must fade in',
    );
    assert.match(linkError.animationName, /fade-enter/);
    const linkBox = await locatorBox(linkField);
    await page.mouse.move(linkBox.x + linkBox.width / 2, linkBox.y + linkBox.height / 2);
    await page.waitForTimeout(220);
    const invalidFocus = await computedStyle(linkField, [
      'borderColor',
      'backgroundColor',
      'outlineStyle',
      'boxShadow',
    ]);
    assert.equal(invalidFocus.borderColor, 'rgb(242, 187, 183)');
    assert.equal(invalidFocus.backgroundColor, 'rgb(255, 255, 255)', 'invalid input must not hover-dim');
    assert.equal(invalidFocus.outlineStyle, 'none');
    assert.ok(
      invalidFocus.boxShadow.includes('rgb(184, 45, 53) 0px 0px 0px 1px inset'),
      `invalid focus ring must be inset danger, got ${invalidFocus.boxShadow}`,
    );
    await page.keyboard.press('Escape');
    await page.evaluate(() => document.activeElement?.blur());
    await page.waitForTimeout(50);
    const invalidBlurred = await computedStyle(linkField, ['boxShadow']);
    assert.equal(
      invalidBlurred.boxShadow.includes('rgb(184, 45, 53)'),
      false,
      'blurred invalid input must not keep the focus ring',
    );
    await fillField(page, 'Ссылка на файлы', '');
    const linkErrorExit = await exitGhosts(page, '.inline-error');
    assert.equal(linkErrorExit.length, 1, 'cleared inline error must fade out as a ghost');
    assert.ok(linkErrorExit[0].className.includes('exit-fade'));
    assert.match(linkErrorExit[0].animationName, /fade-exit/);
    await waitForTextGone(page, 'Вставьте полную ссылку');

    await page.goto(origin);
    await waitForUploadReady(page);
    await page.evaluate(() => document.activeElement?.blur());
    for (let step = 0; step < 6; step++) await page.keyboard.press('Tab');
    const comboboxFocus = await page.evaluate(() => {
      const active = document.activeElement;
      const style = getComputedStyle(active);
      return {
        label: active.getAttribute('aria-label') || '',
        width: style.outlineWidth,
        style: style.outlineStyle,
        color: style.outlineColor,
        offset: style.outlineOffset,
        shadow: style.boxShadow,
      };
    });
    assert.equal(comboboxFocus.label, 'Срок хранения');
    assert.equal(comboboxFocus.width, '2px');
    assert.equal(comboboxFocus.style, 'solid');
    assert.equal(comboboxFocus.color, 'rgb(59, 92, 246)');
    assert.equal(comboboxFocus.offset, '2px');
    assert.equal(
      comboboxFocus.shadow.includes('rgb(59, 92, 246)'),
      false,
      'combobox focus ring must be an outer ring, not an inset shadow',
    );
    await page.keyboard.press('Tab');
    const inputTab = await page.evaluate(() => document.activeElement?.getAttribute('aria-label'));
    assert.equal(inputTab, 'Пароль (необязательно)');
    await page.keyboard.press('Tab');
    const toggleFocus = await page.evaluate(() => {
      const active = document.activeElement;
      const style = getComputedStyle(active);
      return {
        label: active.getAttribute('aria-label') || '',
        width: style.outlineWidth,
        offset: style.outlineOffset,
        color: style.outlineColor,
      };
    });
    assert.equal(toggleFocus.label, 'Показать пароль');
    assert.equal(toggleFocus.width, '2px');
    assert.equal(toggleFocus.offset, '1px');
    assert.equal(toggleFocus.color, 'rgb(59, 92, 246)');

    await clickRole(page, 'button', 'Создать ссылку');
    await waitForText(page, 'Выберите файлы');
    await page.getByRole('button', { name: 'Создать ссылку', exact: true }).first().focus();
    await page.keyboard.press('Tab');
    const languageFocus = await page.evaluate(() => {
      const active = document.activeElement;
      const style = getComputedStyle(active);
      return {
        label: active.getAttribute('aria-label') || '',
        width: style.outlineWidth,
        color: style.outlineColor,
        offset: style.outlineOffset,
      };
    });
    assert.equal(languageFocus.label, 'Language');
    assert.equal(languageFocus.width, '2px');
    assert.equal(languageFocus.color, 'rgb(59, 92, 246)');
    assert.equal(languageFocus.offset, '2px');
    await page.keyboard.press('Tab');
    const closeFocus = await page.evaluate(() => {
      const active = document.activeElement;
      const style = getComputedStyle(active);
      return {
        label: active.getAttribute('aria-label') || '',
        width: style.outlineWidth,
        color: style.outlineColor,
        offset: style.outlineOffset,
      };
    });
    assert.equal(closeFocus.label, 'Закрыть ошибку');
    assert.equal(closeFocus.width, '2px');
    assert.equal(closeFocus.color, 'rgb(59, 92, 246)');
    assert.equal(closeFocus.offset, '1px');
  } finally {
    await context.close();
  }
});

test('desktop button, picker, file remove, share and dialog states match Rune', async () => {
  const { context, page } = await newPage({ viewport: { width: 1440, height: 1100 } });
  try {
    await page.goto(origin);
    await waitForUploadReady(page);
    const submit = page.getByRole('button', { name: 'Создать ссылку', exact: true }).first();
    const submitBase = await computedStyle(submit, ['backgroundColor', 'transitionDuration']);
    assert.equal(submitBase.backgroundColor, 'rgb(22, 22, 22)');
    assert.ok(
      submitBase.transitionDuration.split(',').some((value) => Math.abs(parseFloat(value) - 0.16) < 0.001),
      `button release timing must include 0.16s (${submitBase.transitionDuration})`,
    );
    const submitBox = await locatorBox(submit);
    await page.mouse.move(submitBox.x + submitBox.width / 2, submitBox.y + submitBox.height / 2);
    await page.waitForTimeout(220);
    const submitHover = await computedStyle(submit, ['backgroundColor', 'borderColor']);
    assert.equal(submitHover.backgroundColor, 'rgb(58, 58, 58)');
    assert.equal(submitHover.borderColor, 'rgb(58, 58, 58)');
    await page.mouse.down();
    await page.waitForTimeout(180);
    const submitPress = await computedStyle(submit, ['backgroundColor', 'transitionDuration']);
    assert.equal(submitPress.backgroundColor, 'rgb(92, 92, 92)');
    assert.ok(
      submitPress.transitionDuration.split(',').some((value) => Math.abs(parseFloat(value) - 0.12) < 0.001),
      `button press timing must include 0.12s (${submitPress.transitionDuration})`,
    );
    assert.ok(Math.abs((await pressScale(submit)) - 0.985) < 0.002);
    await page.mouse.move(1, 1);
    await page.mouse.up();
    await page.waitForTimeout(220);

    const picker = page
      .getByRole('button', { name: 'Выберите файлы или перетащите их сюда', exact: true })
      .first();
    assert.equal((await computedStyle(picker, ['backgroundColor'])).backgroundColor, 'rgb(255, 255, 255)');
    const pickerBox = await locatorBox(picker);
    await page.mouse.move(pickerBox.x + pickerBox.width / 2, pickerBox.y + pickerBox.height / 2);
    await page.waitForTimeout(220);
    const pickerHover = await computedStyle(picker, ['backgroundColor', 'borderColor']);
    assert.equal(pickerHover.backgroundColor, 'rgb(245, 245, 245)');
    assert.equal(pickerHover.borderColor, 'rgb(210, 210, 210)');
    await page.mouse.down();
    await page.waitForTimeout(180);
    const pickerPress = await computedStyle(picker, ['backgroundColor']);
    assert.equal(pickerPress.backgroundColor, 'rgb(238, 238, 238)');
    assert.ok(Math.abs((await pressScale(picker)) - 0.985) < 0.002);
    await page.mouse.move(1, 1);
    await page.mouse.up();
    await page.waitForTimeout(200);

    await chooseFiles(page, [fileEntry('hover.txt', Buffer.from('hover'))]);
    await waitForText(page, 'hover.txt');
    await waitForMotion(page, '.selected-files-panel');
    const remove = page.getByRole('button', { name: 'Убрать hover.txt', exact: true }).first();
    const removeBox = await locatorBox(remove);
    await page.mouse.move(removeBox.x + removeBox.width / 2, removeBox.y + removeBox.height / 2);
    await page.waitForTimeout(220);
    const removeHover = await computedStyle(remove, ['backgroundColor', 'borderColor']);
    assert.equal(removeHover.backgroundColor, 'rgb(255, 255, 255)', 'file remove hover must keep surface fill');
    assert.equal(removeHover.borderColor, 'rgb(210, 210, 210)');
    await page.mouse.down();
    await page.waitForTimeout(180);
    assert.equal(
      (await computedStyle(remove, ['backgroundColor'])).backgroundColor,
      'rgb(238, 238, 238)',
    );
    assert.ok(Math.abs((await pressScale(remove)) - 0.985) < 0.002);
    await page.mouse.move(1, 1);
    await page.mouse.up();
    await page.waitForTimeout(200);

    await submitUpload(page);
    await readShareLink(page);
    const copy = page.getByRole('button', { name: 'Скопировать ссылку', exact: true }).first();
    assert.equal((await computedStyle(copy, ['backgroundColor'])).backgroundColor, 'rgb(255, 255, 255)');
    const icon = copy.locator('.share-icon');
    assert.equal((await computedStyle(icon, ['color'])).color, 'rgb(92, 92, 92)');
    const copyBox = await locatorBox(copy);
    await page.mouse.move(copyBox.x + copyBox.width / 2, copyBox.y + copyBox.height / 2);
    await page.waitForTimeout(220);
    assert.equal((await computedStyle(copy, ['backgroundColor'])).backgroundColor, 'rgb(245, 245, 245)');
    assert.equal((await computedStyle(icon, ['color'])).color, 'rgb(22, 22, 22)');
    await page.mouse.down();
    await page.waitForTimeout(180);
    assert.ok(Math.abs((await pressScale(copy)) - 0.985) < 0.002);
    await page.mouse.move(1, 1);
    await page.mouse.up();
    await page.waitForTimeout(220);

    const deleteTrigger = page.getByRole('button', { name: 'Удалить', exact: true }).first();
    const deleteBox = await locatorBox(deleteTrigger);
    await page.mouse.move(deleteBox.x + deleteBox.width / 2, deleteBox.y + deleteBox.height / 2);
    await page.waitForTimeout(220);
    const deleteHover = await computedStyle(deleteTrigger, ['backgroundColor', 'borderColor', 'color']);
    assert.equal(deleteHover.backgroundColor, 'rgb(252, 236, 235)');
    assert.equal(deleteHover.borderColor, 'rgb(242, 187, 183)');
    assert.equal(deleteHover.color, 'rgb(184, 45, 53)');
    await page.mouse.down();
    await page.waitForTimeout(180);
    assert.equal(
      (await computedStyle(deleteTrigger, ['backgroundColor'])).backgroundColor,
      'rgb(252, 236, 235)',
    );
    assert.ok(Math.abs((await pressScale(deleteTrigger)) - 0.985) < 0.002);
    await page.mouse.move(1, 1);
    await page.mouse.up();
    await page.waitForTimeout(220);

    await clickRole(page, 'button', 'Удалить');
    await waitForRole(page, 'dialog', 'Удалить передачу?');
    const dialogInfo = await page.evaluate(() => {
      const overlay = document.querySelector('[data-sendly-ui] .dialog-overlay');
      const dialog = document.querySelector('[data-sendly-ui] .dialog');
      const body = dialog.querySelector('.body-text');
      const overlayStyle = getComputedStyle(overlay);
      const dialogStyle = getComputedStyle(dialog);
      const animation = overlay.getAnimations()[0];
      return {
        overlayClass: overlay.className,
        overlayAnimation: overlayStyle.animationName,
        overlayDuration: overlayStyle.animationDuration,
        overlayFrames: animation ? animation.effect.getKeyframes() : [],
        dialogAnimation: dialogStyle.animationName,
        dialogShadow: dialogStyle.boxShadow,
        bodyColor: getComputedStyle(body).color,
      };
    });
    assert.ok(dialogInfo.overlayClass.includes('motion-fade-enter'));
    assert.match(dialogInfo.overlayAnimation, /fade-enter/);
    assert.ok(Math.abs(parseFloat(dialogInfo.overlayDuration) - 0.18) < 0.001);
    assertOpacityFade(dialogInfo.overlayFrames, 'delete dialog overlay');
    assert.equal(dialogInfo.dialogAnimation, 'none');
    assert.equal(dialogInfo.bodyColor, 'rgb(92, 92, 92)', 'dialog body copy must be muted');
    assert.ok(
      dialogInfo.dialogShadow.includes('-1px'),
      `dialog must use the Rune menu shadow spread, got ${dialogInfo.dialogShadow}`,
    );
  } finally {
    await context.close();
  }
});

import { after, before, test } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtemp, rm } from 'node:fs/promises';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { chromium, devices, webkit } from 'playwright';

const root = resolve(import.meta.dirname, '../..');
let server, origin, temporary;

async function freePort() {
  const probe = createServer();
  probe.listen(0, '127.0.0.1');
  await once(probe, 'listening');
  const port = probe.address().port;
  await new Promise((done) => probe.close(done));
  return port;
}

before(async () => {
  temporary = await mkdtemp(join(tmpdir(), 'sendly-mobile-native-'));
  const port = await freePort();
  origin = `http://127.0.0.1:${port}`;
  server = spawn(join(root, 'bin', 'sendly'), [], {
    env: {
      ...process.env,
      SENDLY_ADDR: `127.0.0.1:${port}`,
      SENDLY_PUBLIC_URL: origin,
      SENDLY_DATA_DIR: join(temporary, 'data'),
    },
    stdio: ['ignore', 'pipe', 'pipe'],
  });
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
});

after(async () => {
  if (server && server.exitCode === null) {
    server.kill('SIGTERM');
    await once(server, 'exit');
  }
  if (temporary) await rm(temporary, { recursive: true, force: true });
});

test('desktop browsers load the original Rune interface', async () => {
  const browser = await chromium.launch();
  const errors = [];
  try {
    const page = await browser.newPage({ viewport: { width: 1440, height: 1000 } });
    page.on('pageerror', (error) => errors.push(error.message));
    await page.goto(origin);
    await page.getByRole('heading', { name: 'Отправить по ссылке', exact: true }).first().waitFor();
    assert.equal(await page.locator('[data-rune-a11y]').count(), 1);
    assert.equal(await page.locator('[data-sendly-ui]').count(), 0);
    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
  }
});

test('mobile WebKit loads the fast native DOM interface', async () => {
  const browser = await webkit.launch();
  const errors = [];
  const requested = [];
  try {
    const context = await browser.newContext({ ...devices['iPhone 13'] });
    const page = await context.newPage();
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
    await page.goto(origin);
    await page.getByRole('heading', { name: 'Отправить по ссылке', exact: true }).first().waitFor();
    await page.waitForFunction(() =>
      (document.querySelector('[data-sendly-ui]')?.textContent || '').includes('До 10 файлов'),
    );
    assert.equal(await page.locator('[data-sendly-ui]').count(), 1);
    assert.equal(await page.locator('canvas').count(), 0);
    const brand = await page.locator('.brand-icon').evaluate((node) => ({
      viewBox: node.getAttribute('viewBox'),
      red: !!node.querySelector('path[fill="#fd2127"]'),
    }));
    assert.deepEqual(brand, { viewBox: '0 0 90 90', red: true });
    const uploadPassword = await page.locator('input[data-field="upload-password"]').evaluate((node) => ({
      type: node.type,
      autocomplete: node.getAttribute('autocomplete'),
      name: node.getAttribute('name'),
      textSecurity: getComputedStyle(node).webkitTextSecurity,
    }));
    assert.deepEqual(uploadPassword, {
      type: 'text',
      autocomplete: 'off',
      name: null,
      textSecurity: 'disc',
    });
    await page.getByRole('button', { name: 'Открыть меню', exact: true }).click();
    await page.getByRole('button', { name: 'Получить по коду', exact: true }).click();
    await page.getByRole('heading', { name: 'Получить по коду', exact: true }).first().waitFor();
    assert.equal(page.url(), `${origin}/`);
    const labelFonts = await page.evaluate(() => {
      const font = (selector, text) => {
        const node = [...document.querySelectorAll(selector)].find((item) => item.textContent.trim() === text);
        const style = getComputedStyle(node);
        return {
          fontFamily: style.fontFamily,
          fontSize: style.fontSize,
          fontWeight: style.fontWeight,
          lineHeight: style.lineHeight,
          letterSpacing: style.letterSpacing,
        };
      };
      return {
        code: font('.section-title', 'Код'),
        password: font('.password-field .field-label', 'Пароль'),
      };
    });
    assert.deepEqual(labelFonts.password, labelFonts.code);
    assert.equal(requested.some((url) => url.includes('/assets/rune/')), false);
    assert.deepEqual(errors, []);
    await context.close();
  } finally {
    await browser.close();
  }
});

test('mobile keeps every notification in a top-right side stack', async () => {
  const browser = await webkit.launch();
  const errors = [];
  try {
    const context = await browser.newContext({ ...devices['iPhone 13'] });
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
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto(origin);
    await page.getByRole('heading', { name: 'Отправить по ссылке', exact: true }).first().waitFor();
    await page.waitForFunction(() =>
      (document.querySelector('[data-sendly-ui]')?.textContent || '').includes('До 10 файлов'),
    );
    await page.getByRole('button', { name: 'Создать ссылку', exact: true }).click();
    await page.locator('.notification-stack .error-notice').waitFor();
    const errorNotice = await page.evaluate(() => {
      const stack = document.querySelector('.notification-stack');
      const notice = stack?.querySelector('.error-notice');
      if (!stack || !notice) return null;
      const stackStyle = getComputedStyle(stack);
      const noticeStyle = getComputedStyle(notice);
      const stackRect = stack.getBoundingClientRect();
      const noticeRect = notice.getBoundingClientRect();
      return {
        role: notice.getAttribute('role'),
        text: (notice.textContent || '').trim(),
        animationName: noticeStyle.animationName,
        stack: {
          position: stackStyle.position,
          top: stackRect.top,
          right: window.innerWidth - stackRect.right,
        },
        noticeTop: noticeRect.top,
      };
    });
    assert.ok(errorNotice);
    assert.equal(errorNotice.role, 'alert');
    assert.ok(errorNotice.text.includes('Выберите файлы'));
    assert.equal(errorNotice.stack.position, 'fixed');
    assert.ok(Math.abs(errorNotice.stack.top - 64) <= 1);
    assert.ok(Math.abs(errorNotice.stack.right - 16) <= 1);
    assert.ok(Math.abs(errorNotice.noticeTop - errorNotice.stack.top) <= 1);
    assert.equal(errorNotice.animationName, 'notice-enter');
    await page.locator('.error-notice-close').click();
    await page.route('**/api/v1/files', async (route) => {
      await new Promise((resolve) => setTimeout(resolve, 1200));
      await route.continue();
    });
    await page.locator('input[type="file"]').setInputFiles({
      name: 'note.txt',
      mimeType: 'text/plain',
      buffer: Buffer.from('notification'),
    });
    await page.getByRole('button', { name: 'Создать ссылку', exact: true }).click();
    await page.locator('.notification-stack .status-box').waitFor();
    const statusNotice = await page.evaluate(() => {
      const stack = document.querySelector('.notification-stack');
      const notice = stack?.querySelector('.status-box');
      if (!stack || !notice) return null;
      const noticeStyle = getComputedStyle(notice);
      const stackRect = stack.getBoundingClientRect();
      return {
        role: notice.getAttribute('role'),
        text: (notice.textContent || '').trim(),
        animationName: noticeStyle.animationName,
        stackTop: stackRect.top,
      };
    });
    assert.ok(statusNotice);
    assert.equal(statusNotice.role, 'status');
    assert.ok(statusNotice.text.includes('Отправка') || statusNotice.text.includes('Подготовка'));
    assert.equal(statusNotice.animationName, 'notice-enter');
    assert.ok(Math.abs(statusNotice.stackTop - 64) <= 1);
    assert.deepEqual(errors, []);
    await context.close();
  } finally {
    await browser.close();
  }
});

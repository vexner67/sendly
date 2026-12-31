const status = document.querySelector('#boot-status');

function usesMobileInterface() {
  const userAgent = navigator.userAgent || '';
  if (/Android|iPhone|iPad|iPod|Mobile/i.test(userAgent)) return true;
  if (navigator.userAgentData?.mobile === true) return true;
  const coarse = window.matchMedia?.('(pointer: coarse)').matches ?? false;
  const fine = window.matchMedia?.('(any-pointer: fine)').matches ?? false;
  return coarse && !fine;
}

async function startDesktop() {
  const { default: init } = await import('/assets/rune/app.js');
  await init();
}

async function startMobile() {
  const stylesheet = document.createElement('link');
  stylesheet.rel = 'stylesheet';
  stylesheet.href = '/assets/app.css';
  const stylesLoaded = new Promise((resolve) => {
    stylesheet.addEventListener('load', resolve, { once: true });
    stylesheet.addEventListener('error', resolve, { once: true });
  });
  document.head.append(stylesheet);
  await stylesLoaded;
  const [{ default: init }, { start }] = await Promise.all([
    import('/assets/app.js'),
    import('/assets/ui.js'),
  ]);
  await init();
  start();
}

try {
  await (usesMobileInterface() ? startMobile() : startDesktop());
  status?.remove();
} catch (error) {
  if (status) status.textContent = 'Не удалось запустить приложение: ' + error;
  console.error(error);
}

import init from '/assets/app.js';

const status = document.querySelector('#boot-status');
try {
  await init();
  status?.remove();
} catch (error) {
  if (status) status.textContent = 'Не удалось запустить приложение: ' + error;
  console.error(error);
}

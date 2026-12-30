import init from '/assets/app.js';
import { start } from '/assets/ui.js';

const status = document.querySelector('#boot-status');
try {
  await init();
  start();
  status?.remove();
} catch (error) {
  if (status) status.textContent = 'Не удалось запустить приложение: ' + error;
  console.error(error);
}

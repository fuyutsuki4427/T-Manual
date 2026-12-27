import { createApp, defineAsyncComponent } from 'vue';
import './style.css';

const params = new URLSearchParams(window.location.search);
const RootComponent = params.get('mode') === 'capture'
  ? defineAsyncComponent(() => import('./components/CaptureFloatingWidget.vue'))
  : defineAsyncComponent(() => import('./WorkspaceHost.vue'));

createApp(RootComponent).mount('#app');

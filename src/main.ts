import { createApp } from 'vue';
import './style.css';
import WorkspaceHost from './WorkspaceHost.vue';
import CaptureFloatingWidget from './components/CaptureFloatingWidget.vue';

const params = new URLSearchParams(window.location.search);
const RootComponent = params.get('mode') === 'capture' ? CaptureFloatingWidget : WorkspaceHost;

createApp(RootComponent).mount('#app');

import { mount } from 'svelte';
import './lib/styles/tokens.css';
import './lib/styles/themes.css';
import App from './App.svelte';
import { createTauriBridge } from './lib/bridge';

const bridge = await createTauriBridge();
const prefs = await bridge.loadPreferences().catch(() => null);
mount(App, { target: document.getElementById('app')!, props: { bridge, initialPrefs: prefs } });

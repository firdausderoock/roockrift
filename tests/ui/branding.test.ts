import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import App from '../../src/App.svelte';
import brand from '../../shared/brand.json';
import { fakeBridge } from './fake-bridge';

const root = resolve(__dirname, '../..');
const read = (p: string) => readFileSync(resolve(root, p), 'utf8');

describe('RIFT branding', () => {
  it('stores each identity field separately', () => {
    expect(brand).toMatchObject({
      productName: 'Roockrift', shortName: 'RIFT', expansion: 'Revision Inspector for Tables', author: 'deroock', tagline: 'See what changed.',
    });
  });

  it('uses RIFT as the window title and Roockrift as the product name', () => {
    const conf = JSON.parse(read('src-tauri/tauri.conf.json'));
    expect(conf.productName).toBe(brand.productName);
    expect(conf.identifier).toBe(brand.identifier);
    expect(conf.app.windows[0].title).toBe(brand.shortName);
    expect(read('index.html')).toContain(`<title>${brand.shortName}</title>`);
    const mac = JSON.parse(read('src-tauri/tauri.macos.conf.json'));
    expect(mac.bundle.targets).toEqual(['app']);
  });

  it('keeps package and crate names lowercase', () => {
    expect(JSON.parse(read('package.json')).name).toBe('roockrift');
    expect(read('crates/rift-core/Cargo.toml')).toContain('name = "rift-core"');
  });

  it('opens the README with the full identity, tagline and pitch', () => {
    const lines = read('README.md').split('\n');
    expect(lines[0]).toBe(`# ${brand.productName} (${brand.shortName}) — ${brand.expansion}`);
    expect(lines[2]).toBe(`*${brand.tagline}*`);
    expect(lines[4]).toBe(brand.pitch);
  });

  it('shows the tagline once on the file picker', () => {
    render(App, { bridge: fakeBridge().bridge });
    expect(screen.getAllByText(brand.tagline)).toHaveLength(1);
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent(brand.tagline);
  });

  it('has an accessible About action showing the full identity and version, restoring focus', async () => {
    render(App, { bridge: fakeBridge().bridge });
    const about = screen.getByRole('button', { name: `About ${brand.productName}` });
    about.focus();
    await fireEvent.click(about);
    const dialog = await screen.findByRole('dialog', { name: `About ${brand.productName}` });
    expect(dialog).toHaveTextContent(`${brand.shortName} — ${brand.expansion}`);
    expect(dialog).toHaveTextContent(`${brand.productName} by ${brand.author} · ${brand.shortName} — ${brand.expansion}`);
    expect(await screen.findByTestId('about-version')).toHaveTextContent('0.1.0');
    await fireEvent.keyDown(dialog, { key: 'Escape' });
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(document.activeElement).toBe(about);
  });

  it('opens About from the native app menu event', async () => {
    const { bridge } = fakeBridge();
    render(App, { bridge });
    await new Promise((r) => setTimeout(r, 0));
    bridge.menu('about');
    expect(await screen.findByRole('dialog', { name: `About ${brand.productName}` })).toBeInTheDocument();
  });
});

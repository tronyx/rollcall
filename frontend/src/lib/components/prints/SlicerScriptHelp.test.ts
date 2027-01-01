// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import { readFileSync } from 'node:fs';
import { expect, it, vi } from 'vitest';
import SlicerScriptHelp from './SlicerScriptHelp.svelte';

vi.mock('$app/state', () => ({
	page: { url: new URL('https://rollcall.example/prints') }
}));

// Vitest runs in frontend/.
const script = readFileSync('static/rollcall-print.py', 'utf8');

it('puts the address and the token in the settings file, not in the line', () => {
	render(SlicerScriptHelp);
	expect(screen.getByText(/Rollcall Connector on your network/)).toBeTruthy();
	expect(screen.getByText('--connector', { selector: 'code' })).toBeTruthy();
	const link = screen.getByText('rollcall-print.json', { selector: 'a' });
	expect(link.getAttribute('download')).toBe('rollcall-print.json');
	const href = link.getAttribute('href') ?? '';
	const settings = JSON.parse(decodeURIComponent(href.slice(href.indexOf(',') + 1)));
	expect(settings.url).toBe('https://rollcall.example');
	// The script tells it's still the placeholder.
	expect(script).toContain(`NO_TOKEN_YET = "${settings.token}"`);

	const line = screen.getByText(/rollcall-print\.py"$/, { selector: 'code' });
	expect(line.textContent).not.toContain('--');
});

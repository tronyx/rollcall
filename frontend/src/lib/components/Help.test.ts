// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { HELP } from '#lib/help.ts';
import { hosting } from '#lib/state/hosting.svelte.ts';
import { HOSTED_ONLY } from '#lib/util/hosted.ts';
import Help from './Help.svelte';

const bubbleOf = (button: HTMLElement) =>
	document.getElementById(button.getAttribute('aria-controls')!) as HTMLElement;

describe('Help', () => {
	afterEach(() => {
		// The Popover API stubbed in a test below.
		delete (HTMLElement.prototype as Partial<HTMLElement>).showPopover;
		delete (HTMLElement.prototype as Partial<HTMLElement>).hidePopover;
	});

	it('is a button named after the field, closed to start with', () => {
		render(Help, { id: 'printer.power', label: 'Power while printing' });
		const button = screen.getByRole('button', { name: 'Help: Power while printing' });
		expect(button.getAttribute('type')).toBe('button');
		expect(button.getAttribute('aria-expanded')).toBe('false');
		expect(bubbleOf(button).hidden).toBe(true);
	});

	it('says internet addresses only on a hosted Rollcall, where a field takes an address', () => {
		try {
			hosting.hosted = true;
			for (const id of ['ai.url', 'email.security', 'mqtt.tls', 'remote.address'] as const) {
				const { unmount } = render(Help, { id });
				const text = bubbleOf(screen.getByRole('button', { name: `Help: ${id}` })).textContent!;
				expect(text, id).toContain(HOSTED_ONLY);
				expect(text, id).not.toMatch(
					/192\.168|ollama|nas\.lan|own network|same machine|this machine/
				);
				unmount();
			}
			// A help with nothing to say about it is as ever.
			render(Help, { id: 'printer.power' });
			expect(
				bubbleOf(screen.getByRole('button', { name: 'Help: printer.power' })).textContent
			).toContain(HELP['printer.power'].text);
		} finally {
			hosting.hosted = false;
		}
	});

	it('keeps the usual text for those fields when not hosted', () => {
		render(Help, { id: 'remote.address' });
		const text = bubbleOf(screen.getByRole('button', { name: 'Help: remote.address' })).textContent;
		expect(text).toContain(HELP['remote.address'].text);
		expect(text).not.toContain(HOSTED_ONLY);
	});

	it('falls back to the help id for its name', () => {
		render(Help, { id: 'printer.power' });
		expect(screen.getByRole('button', { name: 'Help: printer.power' })).toBeTruthy();
	});

	it('opens on a click, with the text and a link to the docs section', async () => {
		const user = userEvent.setup();
		render(Help, { id: 'printer.power', label: 'Power while printing' });
		const button = screen.getByRole('button', { name: 'Help: Power while printing' });
		await user.click(button);
		expect(button.getAttribute('aria-expanded')).toBe('true');
		const bubble = bubbleOf(button);
		expect(bubble.hidden).toBe(false);
		expect(bubble.textContent).toContain(HELP['printer.power'].text);
		const link = screen.getByRole('link', { name: /More in the docs/ });
		expect(link.getAttribute('href')).toBe('https://docs.rollcallapp.dev/prints/#-power-costs');
		expect(link.getAttribute('target')).toBe('_blank');
		expect(link.getAttribute('rel')).toContain('noopener');
	});

	it('closes on Escape and on a click elsewhere', async () => {
		const user = userEvent.setup();
		render(Help, { id: 'printer.power', label: 'Power' });
		const button = screen.getByRole('button', { name: 'Help: Power' });
		await user.click(button);
		await user.keyboard('{Escape}');
		expect(button.getAttribute('aria-expanded')).toBe('false');
		expect(bubbleOf(button).hidden).toBe(true);

		await user.click(button);
		expect(button.getAttribute('aria-expanded')).toBe('true');
		await user.click(document.body);
		expect(button.getAttribute('aria-expanded')).toBe('false');
	});

	it('closes on a second click', async () => {
		const user = userEvent.setup();
		render(Help, { id: 'printer.power', label: 'Power' });
		const button = screen.getByRole('button', { name: 'Help: Power' });
		await user.click(button);
		await user.click(button);
		expect(button.getAttribute('aria-expanded')).toBe('false');
	});

	it('returns focus to the button when Escape closes it from the docs link', async () => {
		const user = userEvent.setup();
		render(Help, { id: 'printer.power', label: 'Power' });
		const button = screen.getByRole('button', { name: 'Help: Power' });
		await user.click(button);
		screen.getByRole('link', { name: /More in the docs/ }).focus();
		await user.keyboard('{Escape}');
		expect(document.activeElement).toBe(button);
	});

	it('keeps one open at a time', async () => {
		const user = userEvent.setup();
		render(Help, { id: 'printer.power', label: 'Power' });
		render(Help, { id: 'printer.slots', label: 'Slots' });
		const power = screen.getByRole('button', { name: 'Help: Power' });
		const slots = screen.getByRole('button', { name: 'Help: Slots' });
		await user.click(power);
		await user.click(slots);
		expect(power.getAttribute('aria-expanded')).toBe('false');
		expect(slots.getAttribute('aria-expanded')).toBe('true');
	});

	it("doesn't submit the form it's in", async () => {
		const user = userEvent.setup();
		const submit = vi.fn((e: Event) => e.preventDefault());
		const form = document.createElement('form');
		form.addEventListener('submit', submit);
		document.body.append(form);
		render(Help, { target: form, props: { id: 'conn.enabled', label: 'Connected' } });
		await user.click(screen.getByRole('button', { name: 'Help: Connected' }));
		expect(submit).not.toHaveBeenCalled();
		form.remove();
	});

	it('shows on pointing with a mouse, and hides on leaving', async () => {
		const user = userEvent.setup();
		render(Help, { id: 'printer.power', label: 'Power' });
		const button = screen.getByRole('button', { name: 'Help: Power' });
		await user.hover(button);
		expect(button.getAttribute('aria-expanded')).toBe('true');
		await user.unhover(button);
		await vi.waitFor(() => expect(button.getAttribute('aria-expanded')).toBe('false'));
	});

	it('lets the pointer through a bubble that pointing opened, so it never covers the field', async () => {
		const user = userEvent.setup();
		render(Help, { id: 'printer.power', label: 'Power' });
		const button = screen.getByRole('button', { name: 'Help: Power' });
		await user.hover(button);
		const bubble = bubbleOf(button);
		expect(bubble.className).toContain('pointer-events-none');
		// Moving on over the bubble doesn't keep it open.
		await user.unhover(button);
		await user.hover(bubble);
		await vi.waitFor(() => expect(button.getAttribute('aria-expanded')).toBe('false'));

		// Clicked, it stays, and the bubble takes the pointer for its link.
		await user.click(button);
		expect(bubble.className).not.toContain('pointer-events-none');
		await user.unhover(button);
		await new Promise((r) => setTimeout(r, 250));
		expect(button.getAttribute('aria-expanded')).toBe('true');
	});

	it('leaves Escape to the dialog while a bubble is only pointed at', async () => {
		const user = userEvent.setup();
		const outside = vi.fn();
		window.addEventListener('keydown', outside);
		render(Help, { id: 'printer.power', label: 'Power' });
		const button = screen.getByRole('button', { name: 'Help: Power' });
		await user.hover(button);
		await user.keyboard('{Escape}');
		expect(outside).toHaveBeenCalledOnce();
		expect(outside.mock.calls[0][0].defaultPrevented).toBe(false);

		// Pinned, Escape closes the bubble and goes no further.
		await user.click(button);
		await user.keyboard('{Escape}');
		expect(outside).toHaveBeenCalledOnce();
		expect(button.getAttribute('aria-expanded')).toBe('false');
		window.removeEventListener('keydown', outside);
	});

	it('uses the Popover API where the browser has it', async () => {
		const shown = vi.fn();
		const hidden = vi.fn();
		Object.assign(HTMLElement.prototype, { showPopover: shown, hidePopover: hidden });
		const user = userEvent.setup();
		render(Help, { id: 'printer.power', label: 'Power' });
		const button = screen.getByRole('button', { name: 'Help: Power' });
		// The browser hides a closed popover itself, so no `hidden` here.
		expect(bubbleOf(button).hidden).toBe(false);
		await user.click(button);
		expect(shown).toHaveBeenCalledOnce();
		await user.keyboard('{Escape}');
		expect(hidden).toHaveBeenCalledOnce();
	});
});

// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fakeServer } from '#lib/testing/server.ts';
import { hosting } from '#lib/state/hosting.svelte.ts';
import { HOSTED_ONLY } from '#lib/util/hosted.ts';
import AiSettingsSection from './AiSettingsSection.svelte';

afterEach(() => {
	vi.unstubAllGlobals();
	hosting.hosted = false;
});

/** A server with a model server of your own picked. */
const server = () =>
	fakeServer(() => ({
		provider: 'local',
		url: 'https://ai.example.com',
		model: 'qwen2.5:7b',
		api_key_set: false,
		environment_key: false,
		from_environment: false
	}));

describe('Settings › AI: a model server of your own', () => {
	it('can be on your own network when not hosted', async () => {
		server();
		render(AiSettingsSection);

		expect(await screen.findByText('OpenAI-compatible (local or hosted)')).toBeTruthy();
		expect(screen.getByText(/photos stay on your network/)).toBeTruthy();
		expect(screen.getByLabelText('Server address').getAttribute('placeholder')).toBe(
			'http://ollama:11434'
		);
		expect(screen.queryByText(new RegExp(HOSTED_ONLY))).toBeNull();
	});

	it('is at an internet address on a hosted Rollcall', async () => {
		hosting.hosted = true;
		server();
		render(AiSettingsSection);

		expect(await screen.findByText('OpenAI-compatible')).toBeTruthy();
		expect(screen.queryByText(/local or hosted/)).toBeNull();
		expect(screen.queryByText(/on your own server|stay on your network/)).toBeNull();
		expect(screen.getByText((t) => t.includes(HOSTED_ONLY) && t.includes('RunPod'))).toBeTruthy();
		expect(screen.getByLabelText('Server address').getAttribute('placeholder')).toBe(
			'https://ai.example.com'
		);
	});
});

import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';
import { svelteTesting } from '@testing-library/svelte/vite';
import { defineConfig } from 'vitest/config';

export default defineConfig({
	plugins: [
		tailwindcss(),
		sveltekit({
			preprocess: vitePreprocess(),
			// A single-page app, served by the connector (backend/connector) from
			// CONNECTOR_STATIC, or /app/ui in its image.
			adapter: adapter({ fallback: 'index.html' })
		}),
		// For the component tests: the browser build of Svelte, and each
		// test's components taken down after it.
		svelteTesting()
	],
	server: {
		// During development, API calls go to a connector running on this
		// machine (`cargo run -p rollcall-connector`), which has its own
		// self-signed certificate.
		proxy: { '/api': { target: 'https://localhost:8443', secure: false } }
	},
	test: { include: ['src/**/*.test.ts'] }
});

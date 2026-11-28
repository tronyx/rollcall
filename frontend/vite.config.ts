import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'vitest/config';
import type { Plugin } from 'vite';
import { createReadStream, readFileSync } from 'node:fs';

/**
 * Tesseract's English data for reading label photos, at a fixed address
 * (`/ocr/eng.traineddata.gz`): Tesseract asks for it by language name, so
 * it can't have a hashed file name like other assets.
 */
function ocrData(): Plugin {
	const file = 'node_modules/@tesseract.js-data/eng/4.0.0_best_int/eng.traineddata.gz';
	return {
		name: 'rollcall-ocr-data',
		configureServer(server) {
			server.middlewares.use('/ocr/eng.traineddata.gz', (_req, res) => {
				res.setHeader('content-type', 'application/gzip');
				createReadStream(file).pipe(res);
			});
		},
		generateBundle(options) {
			// Only the browser build needs it.
			if (!options.dir?.includes('client')) return;
			this.emitFile({
				type: 'asset',
				fileName: 'ocr/eng.traineddata.gz',
				source: readFileSync(file)
			});
		}
	};
}

export default defineConfig({
	plugins: [
		tailwindcss(),
		ocrData(),
		sveltekit({
			preprocess: vitePreprocess(),
			// Built as a single-page app and served by the Rust backend.
			adapter: adapter({ fallback: 'index.html' }),
			// The Docker image builds with a placeholder base path, which the
			// backend swaps for BASE_PATH when it starts.
			paths: { base: (process.env.ROLLCALL_BUILD_BASE ?? '') as '' | `/${string}` }
		})
	],
	server: {
		// Forward API calls to the Rust backend during development.
		proxy: { '/api': process.env.API_URL ?? 'http://localhost:8080' }
	},
	test: { include: ['src/**/*.test.ts'] }
});

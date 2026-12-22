import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';
import { svelteTesting } from '@testing-library/svelte/vite';
import { readFileSync } from 'node:fs';
import { type Plugin, searchForWorkspaceRoot } from 'vite';
import { defineConfig } from 'vitest/config';
import { startupFiles } from './src/lib/util/appShell.ts';

// The versions of the main pieces the web app is built with, for Settings ›
// About: read from what is installed, so they follow the lock file.
const installed = (pkg: string) =>
	(JSON.parse(readFileSync(`node_modules/${pkg}/package.json`, 'utf8')) as { version: string })
		.version;
const FRONTEND_SOFTWARE = [
	['Svelte', 'svelte'],
	['SvelteKit', '@sveltejs/kit'],
	['Tailwind CSS', 'tailwindcss'],
	['Vite', 'vite']
].map(([name, pkg]) => ({ name, version: installed(pkg) }));

// What every page starts with, for the service worker to keep when a
// version is installed: read from the client build, which Vite builds before
// the service worker, and handed to it as `virtual:rollcall-startup`.
function rollcallStartup(): Plugin {
	const ID = 'virtual:rollcall-startup';
	let files: string[] = [];
	return {
		name: 'rollcall-startup',
		resolveId: (id) => (id === ID ? '\0' + ID : undefined),
		load: (id) => (id === '\0' + ID ? `export default ${JSON.stringify(files)};` : undefined),
		generateBundle(_, bundle) {
			if (this.environment.name !== 'client') return;
			files = startupFiles(
				Object.values(bundle).flatMap((c) =>
					c.type === 'chunk' ? [{ fileName: c.fileName, imports: c.imports }] : []
				)
			);
		}
	};
}

export default defineConfig({
	define: { __FRONTEND_SOFTWARE__: JSON.stringify(FRONTEND_SOFTWARE) },
	plugins: [
		tailwindcss(),
		sveltekit({
			preprocess: vitePreprocess(),
			// Built as a single-page app and served by the Rust backend.
			adapter: adapter({ fallback: 'index.html' }),
			// The Docker image builds with a placeholder base path, which the
			// backend swaps for BASE_PATH when it starts.
			paths: { base: (process.env.ROLLCALL_BUILD_BASE ?? '') as '' | `/${string}` }
		}),
		// For the component tests: the browser build of Svelte, and each
		// test's components taken down after it.
		svelteTesting(),
		rollcallStartup()
	],
	build: {
		rollupOptions: {
			// jsPDF loads these only for drawing HTML or SVG into a PDF, which
			// the invoice never does: left out, they aren't built, and the
			// service worker doesn't fetch 106 kB of them onto every device.
			external: ['html2canvas', 'canvg', 'dompurify']
		}
	},
	server: {
		// The What's new window builds in the changelog, the one file it reads
		// from outside frontend/.
		fs: { allow: [searchForWorkspaceRoot(process.cwd()), '../CHANGELOG.md', '../changelog.d'] },
		// Forward API calls to the Rust backend during development.
		proxy: { '/api': process.env.API_URL ?? 'http://localhost:8080' }
	},
	test: { include: ['src/**/*.test.ts'] }
});

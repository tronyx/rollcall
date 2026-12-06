// See https://svelte.dev/docs/kit/types#app.d.ts
declare global {
	namespace App {}
	/** The web app's main libraries and their versions, set at build time. */
	const __FRONTEND_SOFTWARE__: { name: string; version: string }[];
}

export {};

// ESLint looks for mistakes; Prettier, which `npm run lint` runs first,
// looks after the formatting.
import js from '@eslint/js';
import svelte from 'eslint-plugin-svelte';
import globals from 'globals';
import ts from 'typescript-eslint';

export default ts.config(
	{
		ignores: [
			'build/',
			'.svelte-kit/',
			'node_modules/',
			'static/',
			'test-results/',
			// Generated from docs/openapi.json by `npm run gen:api`.
			'src/lib/api/schema.d.ts'
		]
	},
	js.configs.recommended,
	...ts.configs.recommended,
	...svelte.configs.recommended,
	...svelte.configs.prettier,
	{
		languageOptions: {
			globals: { ...globals.browser, ...globals.node, __FRONTEND_SOFTWARE__: 'readonly' }
		},
		rules: {
			// A name that starts with `_` is left out on purpose, as is a
			// field taken out of an object to keep the rest.
			'@typescript-eslint/no-unused-vars': [
				'error',
				{
					argsIgnorePattern: '^_',
					varsIgnorePattern: '^_',
					caughtErrorsIgnorePattern: '^_',
					ignoreRestSiblings: true
				}
			],
			// Every link and `goto` it reports is either built with
			// `resolve()` plus a query or a `#part`, which the rule doesn't
			// follow, or goes to the API or another site, which must not be
			// resolved.
			'svelte/no-navigation-without-resolve': 'off',
			// It reports every `new Set()` and `new Map()` in a component,
			// and all of them here are scratch values inside one function.
			// State that is a set uses `SvelteSet`.
			'svelte/prefer-svelte-reactivity': 'off',
			// `{' '}` keeps a space where the formatter would break the line.
			'svelte/no-useless-mustaches': 'off'
		}
	},
	{
		files: ['**/*.svelte', '**/*.svelte.ts'],
		languageOptions: {
			parserOptions: { parser: ts.parser, extraFileExtensions: ['.svelte'] }
		}
	},
	{
		files: ['src/service-worker/**'],
		languageOptions: { globals: { ...globals.serviceworker } }
	}
);

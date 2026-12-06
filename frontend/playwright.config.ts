// The end-to-end smoke test: a real browser against a running Rollcall
// server. It is run by hand (`npm run e2e`), not by CI; see docs/testing.md.
import { defineConfig, devices } from '@playwright/test';

export default defineConfig({
	testDir: 'e2e',
	// One account's story from sign-up on, so in order and one at a time.
	fullyParallel: false,
	workers: 1,
	timeout: 60_000,
	reporter: 'list',
	outputDir: 'test-results',
	use: {
		// A server started for the test, on an empty database.
		baseURL: process.env.E2E_BASE_URL ?? 'http://127.0.0.1:8080',
		trace: 'retain-on-failure',
		...devices['Desktop Chrome']
	}
});

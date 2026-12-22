// The path a new user takes, start to finish: create the first account, add
// a spool by hand, log a print by hand, and see the print's filament taken
// off the spool. It needs a Rollcall server on an empty database (see
// docs/testing.md): the first account can only be created once.
import { expect, test } from '@playwright/test';

const account = { username: 'smoke', password: 'a long enough password' };
// The setup code the server wrote to its log when it started.
const setupCode = process.env.E2E_SETUP_CODE ?? '';

test('sign up, add a spool, log a print by hand, see it deducted', async ({ page }) => {
	// Nobody is signed in, and there is no account yet: the first one is set up.
	await page.goto('/');
	await expect(page).toHaveURL(/\/login/);
	const create = page.getByRole('button', { name: 'Create account' });
	await expect(
		create,
		'The server already has an account. Start it on an empty database for this test.'
	).toBeVisible();
	const code = page.getByLabel('Setup code');
	if (await code.isVisible()) await code.fill(setupCode);
	await page.getByLabel('Username').fill(account.username);
	await page.getByLabel(/^Password(?! again)/).fill(account.password);
	await page.getByLabel('Password again').fill(account.password);
	await create.click();

	// The dashboard of an empty inventory.
	await expect(page.getByRole('heading', { name: 'Your spools' })).toBeVisible();
	await expect(page.getByText('No spools yet')).toBeVisible();

	// Add a spool, typed in by hand.
	await page.getByRole('button', { name: '+ Add spool' }).first().click();
	const add = page.getByRole('dialog', { name: 'Add spool' });
	await add.getByRole('button', { name: 'Enter manually' }).click();
	const review = page.getByRole('dialog', { name: 'Review and save' });
	await review.getByLabel('Brand *').fill('Smoke Test Filaments');
	await review.getByLabel('Material *').selectOption({ label: 'PLA' });
	await review.getByLabel('Color name *').fill('Signal Orange');
	await review.getByLabel('Net weight (g) *').fill('1000');
	await review.getByRole('button', { name: 'Save spool' }).click();
	await expect(review).toBeHidden();

	const card = page.getByRole('article').filter({ hasText: 'Signal Orange' });
	await expect(card).toBeVisible();
	await expect(card).toContainText('1,000 g');

	// Log a print by hand that used 42 g of it.
	await page.goto('/prints');
	await page.getByRole('button', { name: 'Log by hand' }).click();
	const log = page.getByRole('dialog', { name: 'Log a print' });
	await log.getByLabel('Print name (optional)').fill('Smoke test bracket');
	await log.getByRole('combobox', { name: 'Spool for filament 1' }).click();
	await log.getByRole('option', { name: /Signal Orange/ }).click();
	await log.getByPlaceholder('grams').fill('42');
	await log.getByRole('button', { name: 'Log print' }).click();
	await expect(log).toBeHidden();
	await expect(page.getByText('Smoke test bracket').first()).toBeVisible();

	// The spool holds 42 g less, on the dashboard and on its own page, where
	// the history names the print.
	await page.goto('/');
	await expect(card).toContainText('958 g');
	await card.getByRole('link').first().click();
	await expect(page).toHaveURL(/\/spools\//);
	await expect(page.getByRole('heading', { name: /Signal Orange/ })).toBeVisible();
	await expect(page.getByText('958 g').first()).toBeVisible();
	await expect(page.getByText('Smoke test bracket').first()).toBeVisible();
});

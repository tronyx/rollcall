// Keeps browsers and password managers from filling your Rollcall sign-in
// into other fields. They take any password field for a sign-in form, with
// the field before it as the user name, and ignore autocomplete="off" there.

/** For a field beside a secret, such as a mail server's user name. */
export const notSignIn = {
	autocomplete: 'off',
	// 1Password, LastPass, Bitwarden and Dashlane, in that order.
	'data-1p-ignore': true,
	'data-lpignore': 'true',
	'data-bwignore': 'true',
	'data-form-type': 'other'
} as const;

/** For a password field that isn't your Rollcall password: an API key, a
 * printer's access code. Browsers leave a "new password" empty. */
export const secretField = { ...notSignIn, autocomplete: 'new-password' } as const;

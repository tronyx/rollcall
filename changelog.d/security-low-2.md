### Fixed

- **A planted sign-in cookie no longer signs you in on HTTPS**: at the site's root, Rollcall refuses a plain sign-in cookie, so another site under the same domain can't sign your browser into someone else's account. Sign-ins from before this version still work with theirs, and get the `__Host-` cookie the next time you use them. A later version will refuse those too; sign-ins last 90 days at most.
- **A new password forgets the other browsers you signed in on**: they no longer skip the account's limit on failed sign-ins. The browser you changed it in stays known.
- **Every account signed in on a browser keeps it known**: each account now has its own `rollcall_device_…` cookie, so signing in as a second account no longer failed to remember the browser for it. Registering marks the browser too, and so does opening Rollcall with a sign-in from before this cookie. A failure to remember a browser no longer fails the sign-in.

-- Sign-ins whose plain cookie doesn't count on HTTPS at the site's root,
-- where the sign-in cookie is the `__Host-` one that another site under
-- the same domain can't set: every sign-in from now on, and one from
-- before once its browser has the `__Host-` cookie. A plain cookie there
-- for one of them was planted by another host.
ALTER TABLE sessions ADD COLUMN host_cookie BOOLEAN NOT NULL DEFAULT false;

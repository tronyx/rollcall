-- Non-admins reach the local network only once an admin allows it, on a new
-- install: one with no accounts yet. An install already in use keeps the
-- setting it has, on (the default before) unless an admin turned it off.
UPDATE app_settings SET local_network_for_all = FALSE WHERE NOT EXISTS (SELECT 1 FROM users);

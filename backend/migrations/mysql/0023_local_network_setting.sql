-- Whether non-admins may point notifications and printer connections at
-- local network addresses. On, as before; an admin can turn it off.
ALTER TABLE app_settings ADD COLUMN local_network_for_all BOOLEAN NOT NULL DEFAULT true;

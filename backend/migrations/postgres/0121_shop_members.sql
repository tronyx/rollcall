-- A shop shared with other logins: each member works in the owner's shop,
-- as staff (orders, customers, payments) or a viewer (looks only). One shop
-- per login; their own shop data stays, untouched, until they leave.
CREATE TABLE shop_members (
    user_id    UUID PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    owner_id   UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    role       TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL
);
CREATE INDEX shop_members_owner_idx ON shop_members (owner_id);

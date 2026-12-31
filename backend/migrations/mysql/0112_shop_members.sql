-- A shop shared with other logins: each member works in the owner's shop,
-- as staff (orders, customers, payments) or a viewer (looks only). One shop
-- per login; their own shop data stays, untouched, until they leave.
CREATE TABLE shop_members (
    user_id    BINARY(16) PRIMARY KEY,
    owner_id   BINARY(16) NOT NULL,
    role       VARCHAR(10) NOT NULL,
    created_at DATETIME(6) NOT NULL,
    CONSTRAINT shop_members_user_fk FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT shop_members_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE
);
CREATE INDEX shop_members_owner_idx ON shop_members (owner_id);

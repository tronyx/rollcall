-- An invite into a shop: the login named joins only when they accept it.
-- One invite per shop and login; a login may hold several, from different
-- shops. An invite runs out two weeks after it was sent.
CREATE TABLE shop_invites (
    owner_id   UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    user_id    UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    role       TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (owner_id, user_id)
);
CREATE INDEX shop_invites_user_idx ON shop_invites (user_id);

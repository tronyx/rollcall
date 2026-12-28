-- An invite into a shop: the login named joins only when they accept it.
-- One invite per shop and login; a login may hold several, from different
-- shops. An invite runs out two weeks after it was sent.
CREATE TABLE shop_invites (
    owner_id   BINARY(16) NOT NULL,
    user_id    BINARY(16) NOT NULL,
    role       VARCHAR(10) NOT NULL,
    created_at DATETIME(6) NOT NULL,
    PRIMARY KEY (owner_id, user_id),
    CONSTRAINT shop_invites_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT shop_invites_user_fk FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);
CREATE INDEX shop_invites_user_idx ON shop_invites (user_id);

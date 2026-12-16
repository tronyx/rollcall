-- The NFC tags on a spool, by serial number: upper-case hex with no
-- separators. A spool can have several; a tag is on one of its owner's
-- spools at a time. Takes over from spools.nfc_uid, which held one.
CREATE TABLE spool_tags (
    owner_id    BLOB NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    uid         TEXT NOT NULL,
    spool_id    BLOB NOT NULL REFERENCES spools (id) ON DELETE CASCADE,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now')),
    PRIMARY KEY (owner_id, uid)
);
CREATE INDEX spool_tags_spool_idx ON spool_tags (spool_id);
-- Finding a spool by a tag looks across owners, for spools shared with you.
CREATE INDEX spool_tags_uid_idx ON spool_tags (uid);

-- Each spool's tag comes along. Should two spools have had the same one,
-- the one changed last keeps it.
INSERT OR IGNORE INTO spool_tags (owner_id, uid, spool_id)
SELECT owner_id, uid, id FROM (
    SELECT owner_id, id, updated_at,
           upper(replace(replace(replace(nfc_uid, ':', ''), '-', ''), ' ', '')) AS uid
    FROM spools
    WHERE nfc_uid IS NOT NULL AND owner_id IS NOT NULL
) s
WHERE uid <> ''
ORDER BY updated_at DESC;

DROP INDEX spools_nfc_uid_idx;
ALTER TABLE spools DROP COLUMN nfc_uid;

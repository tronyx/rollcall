-- The NFC tags on a spool, by serial number: upper-case hex with no
-- separators. A spool can have several; a tag is on one of its owner's
-- spools at a time. Takes over from spools.nfc_uid, which held one.
CREATE TABLE spool_tags (
    owner_id    BINARY(16) NOT NULL,
    uid         VARCHAR(64) NOT NULL,
    spool_id    BINARY(16) NOT NULL,
    created_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    PRIMARY KEY (owner_id, uid),
    KEY spool_tags_spool_idx (spool_id),
    -- Finding a spool by a tag looks across owners, for spools shared with you.
    KEY spool_tags_uid_idx (uid),
    CONSTRAINT spool_tags_owner_fk FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT spool_tags_spool_fk FOREIGN KEY (spool_id) REFERENCES spools (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

-- Each spool's tag comes along. Should two spools have had the same one,
-- the one changed last keeps it.
INSERT IGNORE INTO spool_tags (owner_id, uid, spool_id)
SELECT owner_id, uid, id FROM (
    SELECT owner_id, id, updated_at,
           upper(replace(replace(replace(nfc_uid, ':', ''), '-', ''), ' ', '')) AS uid
    FROM spools
    WHERE nfc_uid IS NOT NULL AND owner_id IS NOT NULL
) s
WHERE uid <> ''
ORDER BY updated_at DESC;

DROP INDEX spools_nfc_uid_idx ON spools;
ALTER TABLE spools DROP COLUMN nfc_uid;

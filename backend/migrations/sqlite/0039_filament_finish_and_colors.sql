-- How a filament looks, for swatches that show it: a finish (matte, silk,
-- translucent and so on; NULL when unknown), the colors after the second
-- (hex codes with commas between; the first two stay in color_hex and
-- color_hex_secondary), and how several colors are carried: side by side
-- in the strand (coextruded) or one after another along it (gradient).

ALTER TABLE filaments ADD COLUMN finish TEXT CHECK (finish IN ('matte', 'glossy', 'silk', 'translucent', 'sparkle', 'glow', 'marble', 'wood', 'carbon'));
ALTER TABLE filaments ADD COLUMN multi_color TEXT CHECK (multi_color IN ('coextruded', 'gradient'));
ALTER TABLE filaments ADD COLUMN extra_color_hexes TEXT;

-- Filaments from before get the finish their names give away, so their
-- swatches show it at once: a word of the product line or the color that
-- starts with silk, matte, glow and so on, or a material that says it
-- (PLA-SILK, PETG-CF). The most telling word wins, as it does for new
-- filaments (Finish::guess); nothing is guessed where no word says.

UPDATE filaments SET finish = 'glow'
 WHERE finish IS NULL
   AND (lower(coalesce(product_name, '')) LIKE 'glow%'
       OR lower(coalesce(product_name, '')) LIKE '% glow%'
       OR lower(color_name) LIKE 'glow%'
       OR lower(color_name) LIKE '% glow%');
UPDATE filaments SET finish = 'sparkle'
 WHERE finish IS NULL
   AND (lower(coalesce(product_name, '')) LIKE 'galaxy%'
       OR lower(coalesce(product_name, '')) LIKE '% galaxy%'
       OR lower(color_name) LIKE 'galaxy%'
       OR lower(color_name) LIKE '% galaxy%'
       OR lower(coalesce(product_name, '')) LIKE 'sparkl%'
       OR lower(coalesce(product_name, '')) LIKE '% sparkl%'
       OR lower(color_name) LIKE 'sparkl%'
       OR lower(color_name) LIKE '% sparkl%'
       OR lower(coalesce(product_name, '')) LIKE 'glitter%'
       OR lower(coalesce(product_name, '')) LIKE '% glitter%'
       OR lower(color_name) LIKE 'glitter%'
       OR lower(color_name) LIKE '% glitter%');
UPDATE filaments SET finish = 'marble'
 WHERE finish IS NULL
   AND (lower(coalesce(product_name, '')) LIKE 'marble%'
       OR lower(coalesce(product_name, '')) LIKE '% marble%'
       OR lower(color_name) LIKE 'marble%'
       OR lower(color_name) LIKE '% marble%');
UPDATE filaments SET finish = 'wood'
 WHERE finish IS NULL
   AND (lower(coalesce(product_name, '')) LIKE 'wood%'
       OR lower(coalesce(product_name, '')) LIKE '% wood%'
       OR lower(color_name) LIKE 'wood%'
       OR lower(color_name) LIKE '% wood%');
UPDATE filaments SET finish = 'silk'
 WHERE finish IS NULL
   AND (lower(coalesce(product_name, '')) LIKE 'silk%'
       OR lower(coalesce(product_name, '')) LIKE '% silk%'
       OR lower(color_name) LIKE 'silk%'
       OR lower(color_name) LIKE '% silk%'
       OR material_id IN (SELECT id FROM materials WHERE code LIKE '%-SILK'));
UPDATE filaments SET finish = 'matte'
 WHERE finish IS NULL
   AND (lower(coalesce(product_name, '')) LIKE 'matte%'
       OR lower(coalesce(product_name, '')) LIKE '% matte%'
       OR lower(color_name) LIKE 'matte%'
       OR lower(color_name) LIKE '% matte%'
       OR material_id IN (SELECT id FROM materials WHERE code LIKE '%-MATTE'));
UPDATE filaments SET finish = 'translucent'
 WHERE finish IS NULL
   AND (lower(coalesce(product_name, '')) LIKE 'translucent%'
       OR lower(coalesce(product_name, '')) LIKE '% translucent%'
       OR lower(color_name) LIKE 'translucent%'
       OR lower(color_name) LIKE '% translucent%'
       OR lower(coalesce(product_name, '')) LIKE 'transparent%'
       OR lower(coalesce(product_name, '')) LIKE '% transparent%'
       OR lower(color_name) LIKE 'transparent%'
       OR lower(color_name) LIKE '% transparent%');
UPDATE filaments SET finish = 'translucent'
 WHERE finish IS NULL
   AND lower(color_name) IN ('clear', 'natural clear', 'crystal clear');
UPDATE filaments SET finish = 'carbon'
 WHERE finish IS NULL
   AND (lower(coalesce(product_name, '')) LIKE 'carbon fib%'
       OR lower(coalesce(product_name, '')) LIKE '% carbon fib%'
       OR lower(color_name) LIKE 'carbon fib%'
       OR lower(color_name) LIKE '% carbon fib%'
       OR material_id IN (SELECT id FROM materials WHERE code LIKE '%-CF'));

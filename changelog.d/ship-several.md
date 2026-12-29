### Added

- **Shop › Orders**: ship several orders at once. Tick orders that are ready to ship on the board and use **Ship (N)**. Give the carrier once for all of them and a tracking number for each. **Enter** moves on to the next box, so a barcode scanner can fill them in one after another. **Copy address** puts an order's address on the clipboard for its label. **Mark N shipped** ships them all.
- **API**: `POST /api/orders/{id}/status` takes `carrier` and `tracking` along with the `shipped` status. Each one left out is kept, and a blank one is cleared.

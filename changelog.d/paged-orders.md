### Changed

- **Shop › Orders**: The Orders page loads a page at a time and gets more as you scroll or press **Load more**, so it stays quick however many orders you have. Tabs, sorting, search and the counts still cover every order.
- **Shop › Orders**: An order's page no longer loads every order to suggest items you sold before.
- **Shop › Orders**: In the API, `GET /api/orders` takes `view`, `sort`, `limit` and `cursor`. New are `GET /api/orders/board`, for the counts, and `GET /api/orders/item-suggestions`. Without `limit`, the list is whole as before.

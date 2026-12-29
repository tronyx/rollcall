### Added

- **Prints** and **Shop › Orders**: a finished print that looks made for open orders now offers to count toward them, for example "Made for an order? Count 8 toward #7 · Ada (6), #8 (2)." **Count it** counts the whole split with one press, and **Not for an order** stops Rollcall asking about that print. Either one can be undone. Nothing is counted by itself.
  - **Which prints:** a print qualifies when it's finished and not failed, it's of a model that an open order still needs, it finished after that order was made, and it isn't counted toward any order yet.
  - **How many pieces:** the print's pieces, else its queue entry's pieces a copy, else 1.
  - **Where they go:** the items of a queue entry for the model come first, then the model's other open items, due first. Each item gets no more than it still needs.
  - **Where it shows:** under the print on the Prints page, and on the order's What's printed card.
  - **API:** `GET /api/orders/print-suggestions`, `POST /api/orders/print-suggestions/{print_id}/count` and `PUT /api/orders/print-suggestions/{print_id}/not-for-order`.

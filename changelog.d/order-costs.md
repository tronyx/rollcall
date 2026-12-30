### Added

- **API**: an order can hold what it cost you besides its prints: the fee kept from each payment, costs such as packaging, the minutes it took at your hourly rate, and the postage. `profit` takes them all off. Once the postage is filled in, `profit` counts the shipping you charged too. A payment method can have a fee of its own, which new payments made that way start from. The Shop's pages for these come next.

### Changed

- **Shop › Customers**: the file with everything kept about a customer no longer says what their orders cost you or made you.

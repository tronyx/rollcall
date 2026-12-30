### Added

- **Shop › Orders**: Stripe payment links, for now through the API. A link asks for an order's balance or deposit and takes one payment, which is recorded by itself with the fee Stripe took. A link whose amount is no longer right is closed, and refunds and disputes at Stripe are pointed out.

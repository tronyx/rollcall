### Fixed

- **Shop**: Saving an order page that was open while the order changed, in another tab or because Etsy moved it on, no longer puts back the old status, tracking and items. **Save changes** says the order changed and offers **Reload**. The API has the order's `version`: a `PUT` that sends it is refused with 409 if the order changed since.

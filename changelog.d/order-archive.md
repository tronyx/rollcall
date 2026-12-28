### Changed

- **Shop**: Orders are no longer deleted, so their numbers are never used again. **Archive order** hides a quote or a shipped, completed or cancelled order from every tab except the new **Archived** tab, and **Unarchive** brings it back. Archiving is kept in the order's history. In the API, `DELETE /api/orders/{id}` is gone; use `POST /api/orders/{id}/archive` and `/unarchive`, and orders have `archived_at`.

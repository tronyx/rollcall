### Added

- **Shop**: Each invoice or quote PDF you download or email is kept on the order. **Invoices sent** on the order lists them, with who each was emailed to and who gave it out, and opens the copy exactly as the customer got it. Backups keep the PDFs. In the API: `GET`, `POST /api/orders/{id}/documents` and `GET /api/orders/{id}/documents/{document_id}/file`.

//! A copy of each invoice or quote PDF given out, emailed or downloaded, as
//! the browser made it: what the customer was given can be found again,
//! whatever has changed on the order since. The file is in the uploads
//! folder, as `documents/<id>.pdf`.

use super::{By, MAX_PDF, history, lock_order};
use crate::{
    db::{Db, Tx, now, q},
    error::{AppError, AppResult},
    models::{KeepDocument, OrderDocument, OrderStatus},
};
use serde_json::json;
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// The folder in the uploads folder the PDFs are kept in.
pub const FOLDER: &str = "documents";

/// The PDF the browser sent, in base64: checked to be one, and at most 5 MB.
pub(super) fn decode_pdf(pdf: &str) -> AppResult<Vec<u8>> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(pdf.trim())
        .ok()
        .filter(|b| b.starts_with(b"%PDF-"))
        .ok_or_else(|| AppError::BadRequest("the attachment isn't a PDF".into()))?;
    if bytes.len() > MAX_PDF {
        return Err(AppError::BadRequest("the PDF is at most 5 MB".into()));
    }
    Ok(bytes)
}

/// Keeps the PDF on the order: written to the uploads folder, then recorded
/// with the order's history (`emailed` when it was sent, else
/// `downloaded`). The file is removed again if recording it fails.
pub(super) async fn keep(
    pool: &Db,
    uploads: &Path,
    by: By,
    order: Uuid,
    pdf: &[u8],
    sent_to: Option<&str>,
) -> AppResult<OrderDocument> {
    let (id, path) = write(uploads, pdf).await?;
    let kept = async {
        let mut tx = pool.begin().await?;
        record(&mut tx, by, order, id, pdf.len(), sent_to).await?;
        tx.commit().await?;
        AppResult::Ok(())
    }
    .await;
    if let Err(e) = kept {
        let _ = tokio::fs::remove_file(&path).await;
        return Err(e);
    }
    let mut docs = list(pool, by.shop, order).await?;
    docs.retain(|d| d.id == id);
    docs.pop().ok_or(AppError::NotFound("document"))
}

/// Writes a PDF to the uploads folder under a new id, not yet recorded.
pub(super) async fn write(uploads: &Path, pdf: &[u8]) -> AppResult<(Uuid, PathBuf)> {
    let dir = uploads.join(FOLDER);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("making {}: {e}", dir.display())))?;
    let id = Uuid::now_v7();
    let path = dir.join(file_name(id));
    tokio::fs::write(&path, pdf)
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("saving {}: {e}", path.display())))?;
    Ok((id, path))
}

fn file_name(id: Uuid) -> String {
    format!("{id}.pdf")
}

async fn record(
    tx: &mut Tx,
    by: By,
    order: Uuid,
    id: Uuid,
    size: usize,
    sent_to: Option<&str>,
) -> AppResult<()> {
    lock_order(tx, by.shop, order).await?;
    let kind = insert(tx, by, order, id, size, sent_to).await?;
    // Emailing records its own line in the history.
    if sent_to.is_none() {
        let changes = history::change("kind", json!(null), json!(kind));
        history::record(tx, by, "document", id, Some(order), "downloaded", changes).await?;
    }
    Ok(())
}

/// Records a written PDF on an order the caller has locked. Whether it's a
/// `quote` or an `invoice`.
pub(super) async fn insert(
    tx: &mut Tx,
    by: By,
    order: Uuid,
    id: Uuid,
    size: usize,
    sent_to: Option<&str>,
) -> AppResult<&'static str> {
    #[derive(sqlx::FromRow)]
    struct Of {
        number: i32,
        status: OrderStatus,
    }
    let of: Of = tx
        .one(q("SELECT number, status FROM orders WHERE id = $1").bind(order))
        .await?;
    let kind = if of.status == OrderStatus::Quote {
        "quote"
    } else {
        "invoice"
    };
    tx.run(
        q(
            "INSERT INTO order_documents (id, order_id, kind, number, file_name, size, sent_to, \
             actor_id, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(id)
        .bind(order)
        .bind(kind)
        .bind(of.number)
        .bind(file_name(id))
        .bind(size as i64)
        .bind(sent_to)
        .bind(by.actor)
        .bind(now()),
    )
    .await?;
    Ok(kind)
}

/// Keeps a PDF the browser made and downloaded.
pub async fn keep_download(
    pool: &Db,
    uploads: &Path,
    by: By,
    order: Uuid,
    input: &KeepDocument,
) -> AppResult<OrderDocument> {
    let pdf = decode_pdf(&input.pdf)?;
    keep(pool, uploads, by, order, &pdf, None).await
}

/// The PDFs kept on one of your orders, newest first. 404 when the order
/// isn't yours.
pub async fn list(pool: &Db, me: Uuid, order: Uuid) -> AppResult<Vec<OrderDocument>> {
    let mine: Option<Uuid> = pool
        .scalar_opt(
            q("SELECT id FROM orders WHERE id = $1 AND owner_id = $2")
                .bind(order)
                .bind(me),
        )
        .await?;
    if mine.is_none() {
        return Err(AppError::NotFound("order"));
    }
    Ok(pool
        .all(
            q(
                "SELECT d.id, d.kind, d.number, d.size, d.sent_to, u.username AS actor_name, \
                    EXISTS (SELECT 1 FROM quote_links l WHERE l.document_id = d.id) AS for_link, \
                    d.created_at \
             FROM order_documents d LEFT JOIN users u ON u.id = d.actor_id \
             WHERE d.order_id = $1 ORDER BY d.created_at DESC, d.id DESC",
            )
            .bind(order),
        )
        .await?)
}

/// Where one of the PDFs kept on your order is, with the name to download it
/// as, such as `Invoice 12.pdf`.
pub async fn file(
    pool: &Db,
    uploads: &Path,
    me: Uuid,
    order: Uuid,
    id: Uuid,
) -> AppResult<(PathBuf, String)> {
    #[derive(sqlx::FromRow)]
    struct Found {
        kind: String,
        number: i32,
        file_name: String,
    }
    let found: Option<Found> = pool
        .opt(
            q(
                "SELECT d.kind, d.number, d.file_name FROM order_documents d \
                 JOIN orders o ON o.id = d.order_id \
                 WHERE d.id = $1 AND d.order_id = $2 AND o.owner_id = $3",
            )
            .bind(id)
            .bind(order)
            .bind(me),
        )
        .await?;
    let found = found.ok_or(AppError::NotFound("document"))?;
    let what = if found.kind == "quote" {
        "Quote"
    } else {
        "Invoice"
    };
    Ok((
        uploads.join(FOLDER).join(found.file_name),
        format!("{what} {}.pdf", found.number),
    ))
}

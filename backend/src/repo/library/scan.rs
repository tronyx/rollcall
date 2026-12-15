//! Scanning the library folder for models.

use super::{NewFile, create, first_thumbnail, insert_files, own_files, remove_files};
use crate::{
    db::{Db, q},
    error::{AppError, AppResult},
    jobs::Progress,
    model_files,
    models::LibraryScan,
};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};
use uuid::Uuid;

/// Refuses a library folder that isn't there, saying how to set one.
pub async fn library_folder(root: &Path) -> AppResult<()> {
    let meta = tokio::fs::metadata(root).await;
    if !meta.as_ref().is_ok_and(|m| m.is_dir()) {
        return Err(AppError::BadRequest(format!(
            "the library folder ({}) doesn't exist. Set LIBRARY_DIR and mount your models there.",
            root.display()
        )));
    }
    Ok(())
}

/// Looks through the library folder: new models and files are added to
/// your library, and files that are gone are dropped. A model's files are
/// only read when they're new.
///
/// A file that turns up under a new name with the same contents (same
/// sha256) as one of the model's files that is gone was moved or renamed:
/// it keeps its place in the model, and so its id and the prints linked to
/// it. A folder that was renamed or moved keeps its model the same way:
/// the model with the most of its files gone and matching, and whose own
/// folder is gone, moves to the new folder with its name, tags, notes and
/// picture.
///
/// It runs as a background job: `progress` is told how many of the new
/// files are read, and a cancelled scan stops between two models, keeping
/// the ones it already added (the next scan goes on from there).
pub async fn scan(
    pool: &Db,
    me: Uuid,
    uploads: &Path,
    root: &Path,
    progress: &Progress,
) -> AppResult<LibraryScan> {
    library_folder(root).await?;
    progress.say("Looking through the library folder");
    let root_buf = root.to_path_buf();
    let found = tokio::task::spawn_blocking(move || model_files::walk_library(&root_buf))
        .await
        .map_err(anyhow::Error::from)??;

    // What's already known: every account's, so two admins scanning don't
    // add the same folder twice.
    #[derive(sqlx::FromRow)]
    struct Known {
        id: Uuid,
        file_name: String,
        model_id: Uuid,
        sha256: String,
    }
    let known: Vec<Known> = pool
        .all(q(
            "SELECT id, file_name, model_id, sha256 FROM model_files WHERE source = 'library'",
        ))
        .await?;
    #[derive(sqlx::FromRow)]
    struct KnownModel {
        id: Uuid,
        library_path: String,
    }
    let models: Vec<KnownModel> = pool
        .all(q(
            "SELECT id, library_path FROM models WHERE library_path IS NOT NULL",
        ))
        .await?;
    let by_path: HashMap<String, &KnownModel> =
        models.iter().map(|m| (m.library_path.clone(), m)).collect();
    let known_files: HashSet<&str> = known.iter().map(|k| k.file_name.as_str()).collect();
    let on_disk: HashSet<&str> = found
        .iter()
        .flat_map(|f| f.files.iter().map(String::as_str))
        .collect();
    let found_paths: HashSet<&str> = found.iter().map(|f| f.path.as_str()).collect();
    let is_gone = |k: &Known| {
        !on_disk.contains(k.file_name.as_str())
            && model_files::library_path(root, &k.file_name).is_none()
    };
    // The files that are gone, by their contents, for finding them again
    // under a new name. A file used for that isn't dropped below.
    let mut gone: HashMap<(Uuid, String), Vec<Uuid>> = HashMap::new();
    for k in known.iter().filter(|k| is_gone(k)) {
        gone.entry((k.model_id, k.sha256.clone()))
            .or_default()
            .push(k.id);
    }
    // A model whose own folder is gone, which a renamed folder can take.
    let mut moveable: HashSet<Uuid> = models
        .iter()
        .filter(|m| !found_paths.contains(m.library_path.as_str()))
        .map(|m| m.id)
        .collect();
    let mut kept: HashSet<Uuid> = HashSet::new();

    let mut out = LibraryScan::default();
    let is_new = |p: &&String| !known_files.contains(p.as_str());
    let total: u64 = found
        .iter()
        .map(|f| f.files.iter().filter(is_new).count() as u64)
        .sum();
    let mut read = 0u64;
    progress.phase("Reading new files", total);
    for f in &found {
        let new: Vec<&String> = f.files.iter().filter(is_new).collect();
        if new.is_empty() {
            continue;
        }
        // Between two models nothing is half done.
        progress.check()?;
        progress.say(format!("Reading {}", f.name));
        let (files, problems) = read_new(root, &new, progress, read, total).await;
        read += new.len() as u64;
        progress.at(read, total);
        out.problems.extend(problems);
        if files.is_empty() {
            continue;
        }
        // The model these belong to: the folder's own, or the one a
        // renamed folder had.
        let owner = match by_path.get(&f.path) {
            Some(m) => Some((m.id, false)),
            None => moved_from(&files, &gone, &moveable).map(|id| (id, true)),
        };
        let Some((model_id, moved)) = owner else {
            out.files_added += files.len();
            let thumb = first_thumbnail(uploads, root, &files).await;
            create(pool, me, &f.name, &files, thumb, Some(f.path.clone())).await?;
            out.models_added += 1;
            continue;
        };
        let mut tx = pool.begin().await?;
        if moved {
            // A second folder can't take the same model.
            moveable.remove(&model_id);
            tx.run(
                q("UPDATE models SET library_path = $1 WHERE id = $2")
                    .bind(&f.path)
                    .bind(model_id),
            )
            .await?;
        }
        let mut added = Vec::new();
        for file in files {
            let same = gone
                .get_mut(&(model_id, file.sha256.clone()))
                .and_then(Vec::pop);
            match same {
                Some(id) => {
                    tx.run(q(
                        "UPDATE model_files SET file_name = $1, original_name = $2 WHERE id = $3",
                    )
                    .bind(&file.file_name)
                    .bind(&file.original_name)
                    .bind(id))
                        .await?;
                    kept.insert(id);
                    out.files_moved += 1;
                }
                None => added.push(file),
            }
        }
        out.files_added += added.len();
        insert_files(&mut tx, model_id, &added).await?;
        tx.commit().await?;
    }

    // Files that are gone, and the scanned models left with none.
    progress.check()?;
    progress.say("Dropping files that are gone");
    let mut emptied = HashSet::new();
    for k in &known {
        if is_gone(k) && !kept.contains(&k.id) {
            pool.run(q("DELETE FROM model_files WHERE id = $1").bind(k.id))
                .await?;
            out.files_removed += 1;
            emptied.insert(k.model_id);
        }
    }
    for id in emptied {
        let left: i64 = pool
            .scalar(q("SELECT count(*) FROM model_files WHERE model_id = $1").bind(id))
            .await?;
        let scanned: Option<Option<String>> = pool
            .scalar_opt(q("SELECT library_path FROM models WHERE id = $1").bind(id))
            .await?;
        if left == 0 && matches!(scanned, Some(Some(_))) {
            let names = own_files(pool, &[id]).await?;
            pool.run(q("UPDATE models SET parent_id = NULL WHERE parent_id = $1").bind(id))
                .await?;
            pool.run(q("DELETE FROM models WHERE id = $1").bind(id))
                .await?;
            remove_files(uploads, &names).await;
        }
    }
    Ok(out)
}

/// The model whose gone files most of `files` are, by contents, if its
/// own folder is gone too: a folder that was renamed or moved.
fn moved_from(
    files: &[NewFile],
    gone: &HashMap<(Uuid, String), Vec<Uuid>>,
    moveable: &HashSet<Uuid>,
) -> Option<Uuid> {
    let mut hits: HashMap<Uuid, usize> = HashMap::new();
    for f in files {
        for ((model_id, sha256), left) in gone {
            if *sha256 == f.sha256 && !left.is_empty() && moveable.contains(model_id) {
                *hits.entry(*model_id).or_default() += 1;
            }
        }
    }
    // The most matches wins; a tie goes to the lowest id, so the same
    // folder always picks the same model.
    hits.into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
        .map(|(id, _)| id)
}

/// Hashes the new files of a found model, counting each for the job's
/// progress (`before` of `total` were read already).
async fn read_new(
    root: &Path,
    paths: &[&String],
    progress: &Progress,
    before: u64,
    total: u64,
) -> (Vec<NewFile>, Vec<String>) {
    let root = root.to_path_buf();
    let paths: Vec<String> = paths.iter().map(|p| (*p).clone()).collect();
    let progress = progress.clone();
    tokio::task::spawn_blocking(move || {
        let mut files = Vec::new();
        let mut problems = Vec::new();
        for (i, rel) in paths.into_iter().enumerate() {
            progress.at(before + i as u64, total);
            let Some(format) = model_files::format_of(&rel) else {
                continue;
            };
            match model_files::hash_file(&root.join(&rel)) {
                Ok((size, sha256)) => files.push(NewFile {
                    source: "library",
                    original_name: model_files::base_name(&rel).to_string(),
                    file_name: rel,
                    format,
                    size,
                    sha256,
                }),
                Err(e) => problems.push(format!("{rel}: {e:#}")),
            }
        }
        (files, problems)
    })
    .await
    .unwrap_or_default()
}

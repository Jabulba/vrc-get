/*
 * Copyright (c) 2023 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

use crate::utils::FileSystemTree;
use async_zip::base::write::ZipFileWriter;
use async_zip::{Compression, DeflateOption, ZipEntryBuilder};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::fs::File;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio_util::compat::Compat;

#[derive(Debug, Clone, Serialize)]
pub struct TauriCreateBackupProgress {
    total: usize,
    proceed: usize,
    last_proceed: String,
}

impl TauriCreateBackupProgress {
    /// The total number of entries to back up.
    pub fn total(&self) -> usize {
        self.total
    }

    /// The number of entries backed up so far.
    pub fn proceed(&self) -> usize {
        self.proceed
    }

    /// The most recent progress line — the current entry's relative
    /// path, "Collecting files" or "finalizing..." (the old dialog's
    /// `last_proceed`).
    pub fn last_proceed(&self) -> &str {
        &self.last_proceed
    }
}

#[derive(Debug)]
pub enum CompressError {
    Io(std::io::Error),
    Zip(async_zip::error::ZipError),
    TaskJoin(tokio::task::JoinError),
    Semaphore(tokio::sync::AcquireError),
}

impl From<std::io::Error> for CompressError {
    fn from(value: std::io::Error) -> Self {
        CompressError::Io(value)
    }
}

impl From<async_zip::error::ZipError> for CompressError {
    fn from(value: async_zip::error::ZipError) -> Self {
        CompressError::Zip(value)
    }
}

impl From<tokio::task::JoinError> for CompressError {
    fn from(value: tokio::task::JoinError) -> Self {
        CompressError::TaskJoin(value)
    }
}

impl From<tokio::sync::AcquireError> for CompressError {
    fn from(value: tokio::sync::AcquireError) -> Self {
        CompressError::Semaphore(value)
    }
}

struct CompressedData {
    bytes: Vec<u8>,
    crc32: u32,
    uncompressed_size: u64,
    _permit: Option<OwnedSemaphorePermit>,
}

struct WriteMessage {
    index: usize,
    relative_path: String,
    data: Option<CompressedData>,
}

impl WriteMessage {
    fn new(index: usize, relative_path: String, data: Option<CompressedData>) -> Self {
        Self {
            index,
            relative_path,
            data,
        }
    }
}

struct WriteState {
    zip: Option<ZipFileWriter<Compat<File>>>,
    compression: Compression,
    deflate_option: DeflateOption,
    next_write_idx: usize,
    pending: BTreeMap<usize, (String, Option<CompressedData>)>,

    rx: tokio::sync::mpsc::UnboundedReceiver<WriteMessage>,
}

impl WriteState {
    fn new(
        zip: ZipFileWriter<Compat<File>>,
        compression: Compression,
        deflate_option: DeflateOption,
        rx: tokio::sync::mpsc::UnboundedReceiver<WriteMessage>,
    ) -> Self {
        Self {
            zip: Some(zip),
            compression,
            deflate_option,
            next_write_idx: 0,
            pending: BTreeMap::new(),
            rx,
        }
    }

    async fn run(mut self) -> Result<(), CompressError> {
        while let Some(msg) = self.rx.recv().await {
            self.submit(msg.index, msg.relative_path, msg.data).await?;
        }
        self.finish().await
    }

    async fn submit(
        &mut self,
        idx: usize,
        relative_path: String,
        data: Option<CompressedData>,
    ) -> Result<(), CompressError> {
        self.pending.insert(idx, (relative_path, data));

        while let Some((name, entry_data)) = self.pending.remove(&self.next_write_idx) {
            if let Some(zip) = self.zip.as_mut() {
                match entry_data {
                    None => {
                        let entry = ZipEntryBuilder::new(name.into(), self.compression)
                            .deflate_option(self.deflate_option);
                        zip.write_entry_whole(entry.build(), b"").await?;
                    }
                    Some(cd) => {
                        let entry = ZipEntryBuilder::new(name.into(), self.compression)
                            .deflate_option(self.deflate_option)
                            .crc32(cd.crc32)
                            .uncompressed_size(cd.uncompressed_size);
                        zip.write_entry_whole_precompressed(entry.build(), &cd.bytes)
                            .await?;
                    }
                }
            }
            self.next_write_idx += 1;
        }
        Ok(())
    }

    async fn finish(&mut self) -> Result<(), CompressError> {
        if let Some(zip) = self.zip.take() {
            let mut writer = zip.close().await?;
            // tokio's buffered `File::poll_write` copies the bytes into an
            // internal buffer and returns `Ok(n)` before the write syscall
            // runs (the write is a pending blocking-pool task), and
            // async-zip's `close` ends with writes and never flushes — so
            // the final bytes (the end-of-central-directory header) are
            // still pending when the writer drops, racing every reader of
            // the archive. Drain the pending write before the file goes.
            tokio::io::AsyncWriteExt::flush(writer.get_mut()).await?;
        }
        Ok(())
    }
}

/// Compresses `tree` into a zip archive at `destination`, reporting progress via `on_progress`.
pub async fn parallel_compress_zip(
    tree: FileSystemTree,
    destination: PathBuf,
    compression: Compression,
    deflate_option: DeflateOption,
    on_progress: Arc<dyn Fn(TauriCreateBackupProgress) + Send + Sync>,
) -> Result<(), CompressError> {
    let total = tree.count_all();

    on_progress(TauriCreateBackupProgress {
        total,
        proceed: 0,
        last_proceed: "Collecting files".to_string(),
    });

    // Create and arm cleanup together. A cancelled caller may drop the task
    // before the blocking open returns. A collision must never own the path.
    let (file, mut partial) = tokio::task::spawn_blocking(move || {
        let path = std::path::absolute(destination)?;
        let file = std::fs::File::create_new(&path)?;
        Ok::<_, std::io::Error>((file, tempfile::TempPath::try_from_path(path)?))
    })
    .await??;
    let file = File::from_std(file);
    let writer = ZipFileWriter::with_tokio(file);

    let (sender, rx) = tokio::sync::mpsc::unbounded_channel();
    let write_state = WriteState::new(writer, compression, deflate_option, rx);

    // Keep the writer in this future so dropping it closes the archive
    // before the guard removes it, even if the workers are still running.
    let entries = compress_entries(
        tree,
        total,
        compression,
        deflate_option,
        on_progress,
        sender,
    );
    tokio::try_join!(write_state.run(), entries)?;
    partial.disable_cleanup(true);
    Ok(())
}

async fn compress_entries(
    tree: FileSystemTree,
    total: usize,
    compression: Compression,
    deflate_option: DeflateOption,
    on_progress: Arc<dyn Fn(TauriCreateBackupProgress) + Send + Sync>,
    sender: tokio::sync::mpsc::UnboundedSender<WriteMessage>,
) -> Result<(), CompressError> {
    let proceed = Arc::new(AtomicUsize::new(0));

    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let available_ram = {
        let free_memory = sysinfo::System::new()
            .map(|mut sys| {
                sys.refresh_memory();
                sys.free_memory()
            })
            // AFAIK and As of writing, this never fails
            .unwrap_or(100_000_000); // 100Mb

        // Since the maximum capacity of the semaphore is u32::MAX, it can only handle up to 4GB.
        // To circumvent this, we will use 1 permit for every 10 bytes, allowing for a capacity of up to 40GB.
        let available_ram: u32 = ((free_memory as f64 / 10.0 * 0.8) as u32) // 80% of free memory
            .max(1);

        log::info!(
            "Using {:.2} GB soft memory limit for compression",
            (available_ram as f64) * 10.0 / 1024.0 / 1024.0 / 1024.0
        );

        available_ram
    };

    let thread_semaphore = Arc::new(Semaphore::new(threads));
    let ram_semaphore = Arc::new(Semaphore::new(available_ram as usize));

    let mut workers = tokio::task::JoinSet::new();

    for (idx, entry) in tree.recursive().enumerate() {
        if entry.is_dir() {
            let relative_path = entry.relative_path().to_string();
            let _ = sender.send(WriteMessage::new(idx, relative_path.clone(), None));
            let p = proceed.fetch_add(1, Ordering::Relaxed) + 1;
            on_progress(TauriCreateBackupProgress {
                total,
                proceed: p,
                last_proceed: relative_path,
            });
        } else {
            let relative_path = entry.relative_path().to_string();
            let absolute_path = entry.absolute_path().to_path_buf();
            let file_size = tokio::fs::metadata(&absolute_path).await?.len();

            // Permit size is calculated as the number of 10-byte chunks, plus 1 for the remainder.
            // Since memory usage limiting is a soft limit, if the file size exceeds
            // the maximum capacity of the semaphore, fall back to acquiring that maximum capacity.
            let ram_permit_size = ((file_size as f64 / 10.0) as u32)
                .saturating_add(1)
                .min(available_ram);

            let thread_permit = thread_semaphore.clone().acquire_owned().await?;
            let mut ram_permit = ram_semaphore
                .clone()
                .acquire_many_owned(ram_permit_size)
                .await?;

            let sender = sender.clone();
            let on_progress = Arc::clone(&on_progress);
            let proceed = proceed.clone();

            workers.spawn(async move {
                let (compressed_bytes, crc32, uncompressed_size) = {
                    let raw_data = tokio::fs::read(&absolute_path).await?;
                    let crc32 = async_zip::base::write::crc32(&raw_data);
                    let uncompressed_size = raw_data.len() as u64;

                    let bytes = match compression {
                        Compression::Stored => raw_data,
                        _ => {
                            async_zip::base::write::compress(
                                &ZipEntryBuilder::new(relative_path.clone().into(), compression)
                                    .deflate_option(deflate_option)
                                    .build(),
                                &raw_data,
                            )
                            .await
                        }
                    };

                    (bytes, crc32, uncompressed_size)
                };

                drop(thread_permit);

                // split semaphore and release unused permits
                let remain_permit =
                    if let Some(new_permits) = ram_permit.split(compressed_bytes.len()) {
                        drop(ram_permit);
                        new_permits
                    } else {
                        // split() returns None if the compressed size exceeds available permits.
                        // This happens when a file is larger than the semaphore's max capacity,
                        // which is allowed as a soft limit at enqueue time. Keep all permits as-is
                        // rather than acquiring new ones, since doing so could deadlock.
                        ram_permit
                    };

                let compressed_data = CompressedData {
                    bytes: compressed_bytes,
                    crc32,
                    uncompressed_size,
                    _permit: Some(remain_permit),
                };

                let _ = sender.send(WriteMessage::new(
                    idx,
                    relative_path.clone(),
                    Some(compressed_data),
                ));

                let p = proceed.fetch_add(1, Ordering::Relaxed) + 1;
                on_progress(TauriCreateBackupProgress {
                    total,
                    proceed: p,
                    last_proceed: relative_path,
                });

                Ok::<_, CompressError>(())
            });
        }
    }

    drop(sender);

    while let Some(result) = workers.join_next().await {
        result??;
    }

    on_progress(TauriCreateBackupProgress {
        total,
        proceed: total,
        last_proceed: "finalizing...".to_string(),
    });

    Ok(())
}

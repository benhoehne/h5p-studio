use crate::{ExportError, Result};
use std::fs::{self, File};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// Writes a ZIP archive atomically (`tmp -> verify -> rename`). `fill` adds the entries using the
/// provided Deflate options.
pub(crate) fn write_zip_atomic<F>(zip_path: &Path, fill: F) -> Result<()>
where
    F: FnOnce(&mut ZipWriter<File>, SimpleFileOptions) -> Result<()>,
{
    if let Some(parent) = zip_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let tmp_name = format!(
        ".{}.{}.tmp",
        zip_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("export.zip"),
        uuid::Uuid::new_v4()
    );
    let tmp_path = zip_path.with_file_name(tmp_name);

    let write_res: Result<()> = (|| {
        let file = File::create(&tmp_path)?;
        let mut zip = ZipWriter::new(file);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        fill(&mut zip, opts)?;
        let finished = zip.finish()?;
        finished.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = File::open(&tmp_path)
        .map_err(ExportError::Io)
        .and_then(|f| {
            let _archive = ZipArchive::new(f)?;
            Ok(())
        })
    {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = fs::rename(&tmp_path, zip_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(ExportError::Io(err));
    }

    #[cfg(unix)]
    if let Some(parent) = zip_path.parent() {
        if !parent.as_os_str().is_empty() {
            if let Ok(dir) = File::open(parent) {
                let _ = dir.sync_all();
            }
        }
    }

    Ok(())
}

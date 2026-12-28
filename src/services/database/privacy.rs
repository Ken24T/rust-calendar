//! Limit Unix access without changing permissions on arbitrary working
//! directories or user-selected existing export folders.
use anyhow::Result;
use std::{fs, path::Path};

pub(crate) fn directory(path: &Path, managed: bool) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)?;
        if managed && !path.is_symlink() && path.metadata()?.permissions().mode() & 0o077 != 0 {
            fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
        }
    }
    #[cfg(not(unix))]
    {
        let _ = managed;
        fs::create_dir_all(path)?;
    }
    Ok(())
}

#[cfg(unix)]
fn restrict_existing(path: &Path) -> Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let metadata = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err.into()),
    };
    anyhow::ensure!(
        metadata.is_file() && metadata.nlink() == 1,
        "Expected a private calendar file"
    );
    if metadata.permissions().mode() & 0o077 != 0 {
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

pub(crate) fn database(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Do not open and close an existing SQLite file via another fd.
        // That could release process-wide POSIX locks on the file.
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
        {
            Ok(_) => (),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => restrict_existing(path)?,
            Err(err) => return Err(err.into()),
        }
        for suffix in ["-wal", "-shm", "-journal"] {
            restrict_existing(&super::sidecar(path, suffix))?;
        }
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

pub(super) fn calendar_directory(parent: &Path) -> Result<()> {
    let managed = directories::ProjectDirs::from("com", "KenBoyle", "RustCalendar")
        .is_some_and(|dirs| dirs.data_dir() == parent);
    directory(parent, managed)
}

//! Exclusive lifetime of one Git operation, independent of how long a
//! duplicated file handle remains open.
use std::fs::{File, TryLockError};

#[derive(Debug)]
pub(crate) struct GitLock(File);

impl GitLock {
    pub(crate) fn acquire(file: File) -> Result<Self, TryLockError> {
        file.try_lock()?;
        Ok(Self(file))
    }

    #[cfg(test)]
    pub(crate) fn duplicate_handle(&self) -> File {
        self.0.try_clone().unwrap()
    }
}

impl Drop for GitLock {
    fn drop(&mut self) {
        // Closing only our handle may leave the lock alive until the last
        // duplicate closes. Unlock the existing file, never unlink its path.
        let _ = self.0.unlock();
    }
}

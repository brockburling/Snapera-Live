//! Locked avatar files (`.svrm`): avatars downloaded from VRoid Hub, kept
//! encrypted the way VRoid Hub's own download kit keeps them, so they work
//! in Snapera but aren't loose `.vrm` files to copy and share.
//!
//! A locked file is `MAGIC`, a 12-byte nonce, then the VRM encrypted with
//! AES-256-GCM. Everything that reads avatar files goes through `read` (the
//! avatar's own readers and Bevy's, see `register`), so a locked avatar
//! works like any other.

use std::path::Path;

use bevy::asset::io::{AssetReader, AssetReaderError, AssetSourceBuilder, AssetSourceId, PathStream, Reader, VecReader};
use bevy::prelude::*;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};
use sha2::{Digest, Sha256};

/// The extension of a locked avatar.
pub const EXT: &str = "svrm";

const MAGIC: &[u8; 8] = b"SNAPLCK1";

fn key() -> LessSafeKey {
    let digest = Sha256::digest(b"Snapera locked avatars: VRoid Hub models stay inside Snapera.");
    LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &digest).expect("a 32-byte key"))
}

/// Whether a file is a locked avatar (by its extension).
pub fn is_locked(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXT))
}

/// Locks `plain` (a VRM file's bytes).
pub fn lock(plain: &[u8]) -> Result<Vec<u8>, String> {
    let mut nonce = [0u8; NONCE_LEN];
    SystemRandom::new().fill(&mut nonce).map_err(|_| "no randomness".to_owned())?;
    let mut sealed = plain.to_vec();
    key()
        .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::empty(), &mut sealed)
        .map_err(|_| "couldn't lock the avatar".to_owned())?;
    let mut out = Vec::with_capacity(MAGIC.len() + NONCE_LEN + sealed.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    Ok(out)
}

/// Opens a locked file's bytes.
pub fn unlock(locked: &[u8]) -> Option<Vec<u8>> {
    let rest = locked.strip_prefix(MAGIC.as_slice())?;
    let (nonce, sealed) = rest.split_at_checked(NONCE_LEN)?;
    let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
    let mut sealed = sealed.to_vec();
    let plain = key().open_in_place(nonce, Aad::empty(), &mut sealed).ok()?;
    let n = plain.len();
    sealed.truncate(n);
    Some(sealed)
}

/// Reads a file, unlocked if it's a locked avatar.
pub fn read(path: &Path) -> std::io::Result<Vec<u8>> {
    let bytes = std::fs::read(path)?;
    if is_locked(path) {
        unlock(&bytes).ok_or_else(|| std::io::Error::other("a locked avatar that doesn't open"))
    } else {
        Ok(bytes)
    }
}

/// The assets folder as Bevy reads it: people's own avatars, props and
/// scenes from the library (`snapera_shared::paths::library_dir`), the rest
/// from the program's own assets folder; locked avatars unlocked on the way.
/// Must be called before Bevy's own plugins are added.
pub fn register(app: &mut App, assets: &'static str) {
    app.register_asset_source(
        AssetSourceId::Default,
        AssetSourceBuilder::platform_default(assets, None).with_reader(move || {
            let root = snapera_shared::paths::library_dir();
            Box::new(Unlocking {
                files: bevy::asset::io::file::FileAssetReader::new(assets),
                library: bevy::asset::io::file::FileAssetReader::new(&root),
                root,
            })
        }),
    );
}

struct Unlocking {
    files: bevy::asset::io::file::FileAssetReader,
    library: bevy::asset::io::file::FileAssetReader,
    root: std::path::PathBuf,
}

impl Unlocking {
    /// Where a path is read from: the library or the program's own files.
    fn from(&self, path: &Path) -> &bevy::asset::io::file::FileAssetReader {
        if snapera_shared::paths::in_library(path) { &self.library } else { &self.files }
    }
}

impl AssetReader for Unlocking {
    async fn read<'a>(&'a self, path: &'a Path) -> Result<Box<dyn Reader + 'a>, AssetReaderError> {
        if is_locked(path) {
            let full = self.root.join(path);
            let bytes = read(&full).map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => AssetReaderError::NotFound(path.to_owned()),
                _ => AssetReaderError::Io(std::sync::Arc::new(e)),
            })?;
            return Ok(Box::new(VecReader::new(bytes)));
        }
        Ok(Box::new(self.from(path).read(path).await?))
    }

    async fn read_meta<'a>(&'a self, path: &'a Path) -> Result<Box<dyn Reader + 'a>, AssetReaderError> {
        Ok(Box::new(self.from(path).read_meta(path).await?))
    }

    async fn read_directory<'a>(&'a self, path: &'a Path) -> Result<Box<PathStream>, AssetReaderError> {
        self.from(path).read_directory(path).await
    }

    async fn is_directory<'a>(&'a self, path: &'a Path) -> Result<bool, AssetReaderError> {
        self.from(path).is_directory(path).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_and_unlocks() {
        let plain = b"glTF and the rest of an avatar".to_vec();
        let locked = lock(&plain).unwrap();
        assert!(locked.starts_with(MAGIC));
        assert!(!locked.windows(4).any(|w| w == b"glTF"), "not readable as it is");
        assert_eq!(unlock(&locked).unwrap(), plain);
        // Each lock is different (its own nonce), and a changed byte is caught.
        assert_ne!(lock(&plain).unwrap(), locked);
        let mut broken = locked.clone();
        *broken.last_mut().unwrap() ^= 1;
        assert!(unlock(&broken).is_none());
        assert!(unlock(b"glTF").is_none());
        assert!(is_locked(Path::new("avatars/VRoid Hub/A.SVRM")) && !is_locked(Path::new("a.vrm")));
    }
}

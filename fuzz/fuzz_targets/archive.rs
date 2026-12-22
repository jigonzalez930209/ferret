//! Broken and hostile archives.
#![no_main]
use std::io::Write as _;

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some((kind, body)) = data.split_first() else { return };
    let ext = ["zip", "tar", "tar.gz", "7z", "tar.xz", "tar.zst", "tar.bz2"][usize::from(*kind) % 7];
    let Ok(mut file) = tempfile::Builder::new().suffix(&format!(".{ext}")).tempfile() else { return };
    if file.write_all(body).is_ok() {
        let _ = ferret_core::archive::list(file.path(), None);
    }
});

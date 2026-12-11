//! Extension methods on foreign types reach the analyzer through the
//! definitions. At startup the server reads every `.aly` under the root,
//! collects the `impl` blocks on Instance classes and datatypes, and
//! writes a patched copy of each definitions file that mentions the
//! target. The injection itself lives in `alloy::extensions`, which
//! `alloy flux` shares.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use alloy::extensions::Extension;

use crate::lsp::log;

/// Every extension declared in the given files. The server answers no
/// request until this ends, so it reads on every core: the 1,259
/// sources of Strata took 1.8 s on one.
pub fn collect(files: &[PathBuf]) -> Vec<Extension> {
    alloy::build::par_map(files, |path| {
        std::fs::read_to_string(path)
            .map(|source| alloy::extensions::collect(&source))
            .unwrap_or_default()
    })
    .into_iter()
    .flatten()
    .collect()
}

/// The cache directory of one workspace. It carries the root, so the
/// definitions of one project never reach another project's analyzer.
/// It sits beside the mirror, which the proxy empties at startup, and
/// the purge of stale mirrors removes it by the same rule.
pub(crate) fn cache_dir(root: Option<&Path>) -> PathBuf {
    crate::lsp::proxy::definitions_dir(root)
}

/// A definitions file with the extensions injected and `Player.Character`
/// typed by the rig, written to the cache directory. The original path
/// comes back when nothing applies.
pub fn apply(
    path: &Path,
    exts: &[Extension],
    rig: &str,
    done: &mut HashSet<usize>,
    root: Option<&Path>,
) -> Result<PathBuf, String> {
    let before = done.len();
    let target = alloy::extensions::apply(path, exts, rig, done, &cache_dir(root))?;

    if done.len() > before {
        log::info(&format!(
            "{} extension methods injected into {}",
            done.len() - before,
            path.display()
        ));
    }

    Ok(target)
}

/// A definitions file that declares one helper table per primitive with
/// extensions. None when no primitive has an extension.
pub fn primitives_file(
    exts: &[Extension],
    done: &mut HashSet<usize>,
    root: Option<&Path>,
) -> Result<Option<PathBuf>, String> {
    let target = alloy::extensions::primitives_file(exts, done, &cache_dir(root))?;

    if let Some(t) = &target {
        log::info(&format!(
            "primitive extension helpers written to {}",
            t.display()
        ));
    }

    Ok(target)
}

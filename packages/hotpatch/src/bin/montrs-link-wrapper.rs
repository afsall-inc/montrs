// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Linker shim used by `montrs serve --hotpatch`.
//!
//! Set as `CARGO_TARGET_<TRIPLE>_LINKER`, this:
//! * in fat-link mode, and only for the tip link (its `/OUT:` matches
//!   `MONTRS_HOTPATCH_TIP_OUT`), archives the workspace rlibs and relinks with
//!   the hot-patch flags — this must happen here, while rustc's temporary
//!   objects still exist;
//! * otherwise records the link invocation (when `MONTRS_HOTPATCH_DIR` is set)
//!   and forwards to the real linker named by `MONTRS_REAL_LINKER`.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

fn real_linker() -> PathBuf {
    std::env::var_os("MONTRS_REAL_LINKER")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            if cfg!(windows) {
                PathBuf::from("link.exe")
            } else {
                PathBuf::from("cc")
            }
        })
}

fn flavor() -> montrs_hotpatch::tooling::LinkerFlavor {
    match std::env::var("MONTRS_HOTPATCH_FLAVOR").as_deref() {
        Ok("msvc") => montrs_hotpatch::tooling::LinkerFlavor::Msvc,
        Ok("gnu") => montrs_hotpatch::tooling::LinkerFlavor::Gnu,
        _ => montrs_hotpatch::tooling::flavor_from_triple(
            &std::env::var("HOST").unwrap_or_default(),
        ),
    }
}

/// Normalize a file stem for comparison: fold case and treat `-`/`_` as the
/// same separator, so `website-ssr` matches `website_ssr`.
fn normalize_stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase().replace('-', "_"))
        .unwrap_or_default()
}

/// Whether this invocation produces the tip binary the hot-patch target cares
/// about.
///
/// Cargo links the binary to `deps/<crate_name>.exe` (underscored, sometimes
/// hashed) and then hardlinks the dash-named path, so we compare file names,
/// not full paths.
fn is_tip(args: &[String]) -> bool {
    let Some(expected) = std::env::var_os("MONTRS_HOTPATCH_TIP_OUT") else {
        return false;
    };
    let expected = normalize_stem(Path::new(&expected));
    let Some(out) = montrs_hotpatch::tooling::link_output(args) else {
        return false;
    };
    let actual = normalize_stem(&out);
    actual == expected
        || actual
            .strip_prefix(&expected)
            .is_some_and(|rest| rest.starts_with('_'))
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let raw: Vec<String> = args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    // rustc hides long commands behind `@response-file`s; expand for inspection.
    let resolved = montrs_hotpatch::tooling::expand_response_args(&raw);
    let real = real_linker();

    if std::env::var_os("MONTRS_HOTPATCH_FATLINK").is_some()
        && is_tip(&resolved)
        && let Some(workspace) = std::env::var_os("MONTRS_HOTPATCH_WORKSPACE")
    {
        let capture = montrs_hotpatch::tooling::capture_dir();
        // Save the tip's fresh objects before rustc removes them, and record
        // the link (its /LIBPATH entries are reused when linking the patch).
        let _ = montrs_hotpatch::tooling::save_tip_objects(&capture, &resolved);
        let _ = montrs_hotpatch::tooling::capture_link(
            &montrs_hotpatch::tooling::LinkInvocation {
                args: resolved.clone(),
                cwd: std::env::current_dir().unwrap_or_default(),
                envs: montrs_hotpatch::tooling::capture_env_allowlist(),
            },
        );
        let archive = capture.join("fat.a");
        match montrs_hotpatch::tooling::fat_link_in_place(
            &real,
            flavor(),
            &resolved,
            Path::new(&workspace),
            &archive,
        ) {
            Ok(count) => {
                eprintln!(
                    "montrs: fat link complete ({count} workspace objects \
                     archived)."
                );
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("montrs: fat link failed: {e}");
                return ExitCode::from(1);
            }
        }
    }

    if std::env::var_os("MONTRS_HOTPATCH_DIR").is_some() {
        let invocation = montrs_hotpatch::tooling::LinkInvocation {
            args: resolved.clone(),
            cwd: std::env::current_dir().unwrap_or_default(),
            envs: montrs_hotpatch::tooling::capture_env_allowlist(),
        };
        let _ = montrs_hotpatch::tooling::capture_link(&invocation);
    }

    match Command::new(&real).args(&args).status() {
        Ok(status) => ExitCode::from(status.code().unwrap_or(1) as u8),
        Err(e) => {
            eprintln!(
                "montrs-link-wrapper: failed to run {}: {e}",
                real.display()
            );
            ExitCode::from(1)
        }
    }
}

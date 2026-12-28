//! Links DuckDB's own functions, which the official release has in libraries of their own, and tells it about them.

use std::path::PathBuf;

/// `core_functions` has nearly every function that SQL needs; the others read files.
const EXTENSIONS: [&str; 3] = ["core_functions", "parquet", "json"];

fn main() {
    println!("cargo:rerun-if-env-changed=DUCKDB_LIB_DIR");
    println!("cargo:rerun-if-changed=src/duckdb_extensions.c");
    let folder = PathBuf::from(std::env::var_os("DUCKDB_LIB_DIR").unwrap_or_default());
    for name in EXTENSIONS {
        let file = folder.join(format!("lib{name}_extension.a"));
        if !file.is_file() {
            println!("cargo:rerun-if-changed={}", file.display());
            panic!("DuckDB's library is not there ({}): run scripts/duckdb.sh once", file.display());
        }
    }
    cc::Build::new().file("src/duckdb_extensions.c").cargo_metadata(false).compile("dragonfly_duckdb");
    println!("cargo:rustc-link-search=native={}", std::env::var("OUT_DIR").expect("cargo sets it"));
    println!("cargo:rustc-link-search=native={}", folder.display());
    // Nothing names the function in this library, and a linker leaves out what nothing names.
    println!("cargo:rustc-link-lib=static:+whole-archive=dragonfly_duckdb");
    for name in EXTENSIONS {
        println!("cargo:rustc-link-lib=static:-bundle={name}_extension");
    }
    let apple = std::env::var("CARGO_CFG_TARGET_VENDOR").is_ok_and(|v| v == "apple");
    println!("cargo:rustc-link-lib={}", if apple { "c++" } else { "stdc++" });
}

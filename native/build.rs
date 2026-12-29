fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=wavpack/include/wavpack.h");
    println!("cargo:rerun-if-changed=wavpack/src");

    let sources = [
        "common_utils.c", "decorr_utils.c", "entropy_utils.c", "extra1.c",
        "extra2.c", "open_utils.c", "open_filename.c", "open_legacy.c",
        "open_raw.c", "pack.c", "pack_dns.c", "pack_floats.c", "pack_utils.c",
        "read_words.c", "tags.c", "tag_utils.c", "unpack.c", "unpack_floats.c",
        "unpack_seek.c", "unpack_utils.c", "write_words.c", "pack_dsd.c",
        "unpack_dsd.c",
    ];

    let mut build = cc::Build::new();
    build
        .include("wavpack/include")
        .include("wavpack/src")
        .define("HAVE___BUILTIN_CLZ", None)
        .define("_POSIX_C_SOURCE", Some("200809L"))
        .define("ENABLE_DSD", None)
        .flag_if_supported("-std=c99")
        .warnings(false);

    for source in sources {
        build.file(format!("wavpack/src/{source}"));
    }

    build.compile("wavpack");
    println!("cargo:rustc-link-lib=m");
}

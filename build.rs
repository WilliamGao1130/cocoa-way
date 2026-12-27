fn main() {
    #[cfg(target_os = "macos")]
    {
        // Keep native objects aligned with the Rust deployment target. The
        // bundled libxkbcommon must use the same value (scripts/build-xkbcommon.sh).
        let deployment_target =
            std::env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| "11.0".to_owned());
        let minimum_version_flag = format!("-mmacosx-version-min={deployment_target}");
        println!("cargo:rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");
        // Use pkg-config so Homebrew/Nix/other setups can resolve dependencies.
        check_pkg_config("xkbcommon", "libxkbcommon");
        // AetherGlass's native AetherLang output is checked in so source builds
        // and Homebrew don't need the compiler or a WebView at runtime.
        let field = "src/container_mode/glass/backdrop.c";
        println!("cargo:rerun-if-changed={field}");
        cc::Build::new()
            .file(field)
            .opt_level(2)
            .flag("-fno-builtin")
            .flag(&minimum_version_flag)
            .warnings(false)
            .compile("cocoa_way_glass");
        let opening = "src/container_mode/glass/opening.m";
        println!("cargo:rerun-if-changed={opening}");
        cc::Build::new()
            .file(opening)
            .flag("-fobjc-arc")
            .flag(&minimum_version_flag)
            .compile("cocoa_way_opening");
        println!("cargo:rustc-link-lib=framework=CoreGraphics");
        println!("cargo:rustc-link-lib=framework=AppKit");
    }
}

#[cfg(target_os = "macos")]
fn check_pkg_config(pkg: &str, brew_formula: &str) {
    if pkg_config::probe_library(pkg).is_ok() {
        return;
    }

    eprintln!();
    eprintln!("╔══════════════════════════════════════════════════════════════╗");
    eprintln!("║  ERROR: Missing dependency '{}'", pkg);
    eprintln!("╠══════════════════════════════════════════════════════════════╣");
    eprintln!("║  Make sure pkg-config can find it.                           ║");
    eprintln!("║                                                              ║");
    eprintln!("║  Homebrew:                                                   ║");
    eprintln!("║    brew install {}", brew_formula);
    eprintln!("║                                                              ║");
    eprintln!("║  Then rebuild:                                               ║");
    eprintln!("║    cargo clean && cargo build --release                      ║");
    eprintln!("╚══════════════════════════════════════════════════════════════╝");
    eprintln!();
    std::process::exit(1);
}

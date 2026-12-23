use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    windows_reactor_setup::as_self_contained();

    // `argus-app/build.rs` places a stub `msvcrt.lib` on the native link search path to
    // enforce static VC++ runtime linking. Cargo propagates `rustc-link-search` from
    // library dependencies to downstream binaries, but not `rustc-link-arg`, so we emit the
    // matching static VC++ CRT link args here (without `/DEPENDENTLOADFLAG:0x800`, since
    // self-contained WinAppSDK DLLs live next to the executable).
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        for lib in [
            "libvcruntimed.lib",
            "vcruntime.lib",
            "vcruntimed.lib",
            "libcmtd.lib",
            "msvcrt.lib",
            "msvcrtd.lib",
            "libucrt.lib",
            "libucrtd.lib",
        ] {
            println!("cargo:rustc-link-arg=/NODEFAULTLIB:{lib}");
        }
        for lib in ["libcmt.lib", "libvcruntime.lib", "ucrt.lib"] {
            println!("cargo:rustc-link-arg=/DEFAULTLIB:{lib}");
        }
    }

    // Bundle app-local VC++ runtime DLLs matching the target architecture so the binary runs
    // on clean Windows VMs without requiring a separate VC++ Redistributable install.
    if let Ok(out_dir) = env::var("OUT_DIR") {
        let out = PathBuf::from(out_dir);
        let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
        // OUT_DIR is target/[<triple>/]<profile>/build/<crate>-<hash>/out -> go up 3 levels.
        if let Some(target_dir) = out.ancestors().nth(3)
            && target_arch == env::consts::ARCH
        {
            let sys32 = PathBuf::from(r"C:\Windows\System32");
            for dll in ["vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll"] {
                let src = sys32.join(dll);
                let dst = target_dir.join(dll);
                if src.exists() && !dst.exists() {
                    let _ = fs::copy(&src, &dst);
                }
            }
        }
    }
}

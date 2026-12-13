use std::env;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=YY_THUNKS_OBJ");
    println!("cargo:rerun-if-env-changed=AIRHAND_SERVER");
    println!("cargo:rerun-if-env-changed=AIRHAND_SERVER_FP");

    let target = env::var("TARGET").unwrap_or_default();
    if target == "i686-pc-windows-msvc" {
        if let Ok(obj) = env::var("YY_THUNKS_OBJ")
            && !obj.trim().is_empty()
        {
            println!("cargo:rustc-link-arg={obj}");
        } else {
            let local_obj = PathBuf::from("yy-thunks").join("YY_Thunks_for_WinXP.obj");
            if local_obj.exists() {
                println!("cargo:rustc-link-arg={}", local_obj.display());
            }
        }
        println!("cargo:rustc-link-arg=/SUBSYSTEM:WINDOWS,5.01");
    }
}

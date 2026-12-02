//! Windows build step: puts the app icon (assets/icon/snapera.ico) and the
//! version into snapera-live.exe, for Explorer, the taskbar and shortcuts.

/// With DLSS built in, NVIDIA's library has to sit beside the program: copies
/// it there from the DLSS SDK the build was pointed at.
fn place_dlss_library() {
    println!("cargo:rerun-if-env-changed=DLSS_SDK");
    if std::env::var_os("CARGO_FEATURE_DLSS").is_none() {
        return;
    }
    let target = std::env::var("TARGET").unwrap_or_default();
    let (from, name) = if target.contains("windows") {
        ("lib/Windows_x86_64/rel", "nvngx_dlss.dll")
    } else {
        ("lib/Linux_x86_64/rel", "libnvidia-ngx-dlss.so.310.4.0")
    };
    let (Some(sdk), Some(out)) = (std::env::var_os("DLSS_SDK"), std::env::var_os("OUT_DIR")) else {
        return;
    };
    let library = std::path::Path::new(&sdk).join(from).join(name);
    // OUT_DIR is target/<profile>/build/<crate>-<hash>/out, or with newer
    // Cargo target/<profile>/build/<crate>/<hash>/out: the program is in the
    // folder that holds `build`.
    let Some(beside_program) = std::path::Path::new(&out)
        .ancestors()
        .find(|dir| dir.file_name().is_some_and(|name| name == "build"))
        .and_then(std::path::Path::parent)
    else {
        return;
    };
    match std::fs::copy(&library, beside_program.join(name)) {
        Ok(_) => {}
        Err(e) => println!(
            "cargo:warning=Couldn't copy {} beside the program ({e}): DLSS needs it there.",
            library.display()
        ),
    }
}

/// The keys and secrets Snapera's own sign-ins need, kept out of the code
/// (and out of git): from `secrets.env` beside the workspace (NAME=value
/// lines; the README's building section lists them), or the same names set in the
/// environment. Missing ones build as empty: those sites then can't be
/// signed in to or searched.
const SECRETS: [&str; 4] =
    ["SNAPERA_POLY_PIZZA_KEY", "SNAPERA_VROID_CLIENT_SECRET", "SNAPERA_YOUTUBE_CLIENT_SECRET", "SNAPERA_SKETCHFAB_CLIENT_SECRET"];

fn pass_secrets() {
    let file = std::path::Path::new("../secrets.env");
    println!("cargo:rerun-if-changed=../secrets.env");
    let text = std::fs::read_to_string(file).unwrap_or_default();
    for name in SECRETS {
        println!("cargo:rerun-if-env-changed={name}");
        let from_file = text.lines().find_map(|line| {
            let (key, value) = line.split_once('=')?;
            (key.trim() == name).then(|| value.trim().trim_matches('"').to_owned())
        });
        let value = std::env::var(name).ok().filter(|v| !v.is_empty()).or(from_file).unwrap_or_default();
        if value.is_empty() {
            println!("cargo:warning={name} isn't set (secrets.env): that site won't work in this build");
        }
        println!("cargo:rustc-env={name}={value}");
    }
}

fn main() {
    place_dlss_library();
    pass_secrets();
    println!("cargo:rerun-if-changed=../assets/icon/snapera.ico");
    #[cfg(windows)]
    {
        let target = std::env::var("TARGET").unwrap_or_default();
        if target.contains("windows") {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("../assets/icon/snapera.ico")
                .set("ProductName", "Snapera Live")
                .set("FileDescription", "Snapera Live");
            // A missing resource compiler shouldn't stop the build: the app
            // still sets its window icon itself.
            if let Err(e) = res.compile() {
                println!("cargo:warning=Couldn't put the app icon into snapera-live.exe: {e}");
            }
        }
    }
}

fn main() {
    #[cfg(feature = "native-calls")]
    native_calls();
    tauri_build::build()
}

/// The Windows program's calls: compile the layer around Agora's native Windows library and link the library.
#[cfg(feature = "native-calls")]
fn native_calls() {
    println!("cargo:rerun-if-changed=native/agora_shim.cpp");
    println!("cargo:rerun-if-env-changed=AGORA_SDK_DIR");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        panic!("native-calls needs the MSVC toolchain (Agora's library has a C++ interface)");
    }
    let sdk = std::path::PathBuf::from(std::env::var("AGORA_SDK_DIR").expect("set AGORA_SDK_DIR to the `sdk` folder of Agora's Video SDK for Windows"));
    cc::Build::new()
        .cpp(true)
        .std("c++14")
        .flag("/utf-8")
        .flag("/EHsc")
        .warnings(false)
        .include(sdk.join("high_level_api").join("include"))
        .file("native/agora_shim.cpp")
        .compile("kw_agora_shim");
    println!("cargo:rustc-link-search=native={}", sdk.join("x86_64").display());
    println!("cargo:rustc-link-lib=dylib=agora_rtc_sdk.dll");
}

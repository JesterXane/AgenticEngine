//! The web build's WebAssembly features (`DECISIONS.md`, "Older open questions answered").

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[cfg(target_arch = "wasm32")]
#[test]
fn the_web_build_uses_simd() {
    const { assert!(cfg!(target_feature = "simd128")) };
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn native_builds_arent_affected() {
    const { assert!(!cfg!(target_feature = "simd128")) };
}

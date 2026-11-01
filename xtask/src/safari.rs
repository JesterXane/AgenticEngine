//! Safari 26 WebAssembly gate (Phase 1 step 3, raised from Safari 15.0 in 3b-P step 3).
//!
//! Builds every engine crate's WebAssembly test binaries in release mode and validates each
//! one with binaryen's `wasm-opt` against the features Safari 26 has. Until a game's web
//! build exists, those binaries are the release `.wasm` that contains the engine code.
//!
//! `wasm-opt` accepts whatever features a module declares in its `target_features` custom
//! section, so a relaxed-SIMD build passes a direct check. The gate removes that section first, then
//! validates with only [`FEATURE_FLAGS`]. It edits the bytes itself instead of having
//! `wasm-opt` rewrite the module, because a rewrite can change the encoding: binaryen 132+
//! emits compact imports when all features are on, which the Safari-only check cannot parse.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The WebAssembly features Safari 26 has (`DECISIONS.md`, question 24; the versions are in
/// `docs/research/aaa-2d-features.md`, section 2.8): rustc's defaults, then SIMD (16.4),
/// exception handling (15.2 and 18.4), threads (14.1; the page needs COOP and COEP headers to
/// use them), tail calls (18.2), extended const (17.4) and GC (18.2). Not allowed: relaxed SIMD,
/// memory64, multi-memory and every later proposal. Whether the build turns SIMD or threads on
/// is a separate decision (question 25).
pub const FEATURE_FLAGS: [&str; 13] = [
    "--mvp-features",
    "--enable-mutable-globals",
    "--enable-reference-types",
    "--enable-sign-ext",
    "--enable-nontrapping-float-to-int",
    "--enable-bulk-memory",
    "--enable-multivalue",
    "--enable-simd",
    "--enable-exception-handling",
    "--enable-threads",
    "--enable-tail-call",
    "--enable-extended-const",
    "--enable-gc",
];

const HEADER: &[u8] = b"\0asm\x01\0\0\0";

/// Reads a LEB128 u32 at `*at`, advancing it.
fn read_leb(bytes: &[u8], at: &mut usize) -> Result<u32, String> {
    let mut value: u32 = 0;
    for shift in (0..35).step_by(7) {
        let byte = *bytes.get(*at).ok_or("truncated LEB128")?;
        *at += 1;
        value |= ((byte & 0x7f) as u32) << shift;
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err("LEB128 longer than 5 bytes".into())
}

/// `module` with every custom section called `name` removed; other bytes are unchanged.
pub fn strip_custom_section(module: &[u8], name: &str) -> Result<Vec<u8>, String> {
    if !module.starts_with(HEADER) {
        return Err("not a WebAssembly 1.0 binary".into());
    }
    let mut out = HEADER.to_vec();
    let mut at = HEADER.len();
    while at < module.len() {
        let start = at;
        let id = module[at];
        at += 1;
        let size = read_leb(module, &mut at)? as usize;
        let end = at.checked_add(size).filter(|&e| e <= module.len());
        let end = end.ok_or("section runs past the end of the module")?;
        let is_named = id == 0 && {
            let mut p = at;
            let len = read_leb(module, &mut p)? as usize;
            module.get(p..p + len) == Some(name.as_bytes())
        };
        if !is_named {
            out.extend_from_slice(&module[start..end]);
        }
        at = end;
    }
    Ok(out)
}

/// Decodes a JSON string body starting just after its opening quote.
fn json_string(s: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                }
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                other => out.push(other),
            },
            _ => out.push(c),
        }
    }
    None
}

/// The `executable` paths in `cargo --message-format=json` output.
pub fn executables(cargo_json: &str) -> Vec<PathBuf> {
    const KEY: &str = "\"executable\":\"";
    cargo_json
        .lines()
        .filter_map(|line| line.find(KEY).map(|i| &line[i + KEY.len()..]))
        .filter_map(json_string)
        .map(PathBuf::from)
        .collect()
}

/// Validates `wasm` against [`FEATURE_FLAGS`] after removing its `target_features` section.
/// The stripped copy is written next to it with the extension `safari-gate.wasm`.
pub fn validate(wasm: &Path, wasm_opt: &str) -> Result<(), String> {
    let bytes = std::fs::read(wasm).map_err(|e| format!("{}: {e}", wasm.display()))?;
    let stripped = strip_custom_section(&bytes, "target_features")?;
    let copy = wasm.with_extension("safari-gate.wasm");
    std::fs::write(&copy, stripped).map_err(|e| format!("{}: {e}", copy.display()))?;
    let output = Command::new(wasm_opt)
        .arg(&copy)
        .args(FEATURE_FLAGS)
        .output()
        .map_err(|e| format!("could not run {wasm_opt} (install binaryen): {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(stderr.lines().take(4).collect::<Vec<_>>().join("\n"))
    }
}

/// Builds the release WebAssembly test binaries with `cargo` and validates every one.
/// Returns how many passed, or the failures.
pub fn run(cargo: &str) -> Result<usize, String> {
    let output = Command::new(cargo)
        .args(["test", "--workspace", "--exclude", "xtask"])
        .args(["--target", "wasm32-unknown-unknown", "--release"])
        .args(["--no-run", "--message-format=json"])
        .output()
        .map_err(|e| format!("could not run cargo: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    let binaries = executables(&String::from_utf8_lossy(&output.stdout));
    if binaries.is_empty() {
        return Err("cargo built no WebAssembly binaries".into());
    }
    let failures: Vec<String> = binaries
        .iter()
        .filter_map(|wasm| {
            validate(wasm, "wasm-opt")
                .err()
                .map(|e| format!("{}:\n{e}", wasm.display()))
        })
        .collect();
    if failures.is_empty() {
        Ok(binaries.len())
    } else {
        Err(failures.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A LEB128-encoded u32.
    fn leb(mut n: u32) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            let byte = (n & 0x7f) as u8;
            n >>= 7;
            if n == 0 {
                out.push(byte);
                return out;
            }
            out.push(byte | 0x80);
        }
    }

    fn section(id: u8, body: &[u8]) -> Vec<u8> {
        [&[id][..], &leb(body.len() as u32), body].concat()
    }

    fn custom(name: &str, payload: &[u8]) -> Vec<u8> {
        section(
            0,
            &[&leb(name.len() as u32), name.as_bytes(), payload].concat(),
        )
    }

    /// rustc's `target_features` section declaring `+feature` for each name.
    fn target_features(names: &[&str]) -> Vec<u8> {
        let mut payload = leb(names.len() as u32);
        for name in names {
            payload.push(b'+');
            payload.extend(leb(name.len() as u32));
            payload.extend(name.as_bytes());
        }
        custom("target_features", &payload)
    }

    /// A module with one `() -> ()` function whose body is `code` (without the final `end`),
    /// one shared or plain memory, and the given trailing custom sections.
    fn module(code: &[u8], shared_memory: bool, trailing: &[Vec<u8>]) -> Vec<u8> {
        let memory: &[u8] = if shared_memory {
            &[1, 0x03, 1, 1]
        } else {
            &[1, 0x00, 1]
        };
        module_with_memories(code, memory, trailing)
    }

    /// [`module`] with its memory section's body given.
    fn module_with_memories(code: &[u8], memories: &[u8], trailing: &[Vec<u8>]) -> Vec<u8> {
        let mut m = b"\0asm\x01\0\0\0".to_vec();
        m.extend(section(1, &[1, 0x60, 0, 0]));
        m.extend(section(3, &[1, 0]));
        m.extend(section(5, memories));
        let body = [&[0u8][..], code, &[0x0b]].concat();
        m.extend(section(
            10,
            &[&[1u8][..], &leb(body.len() as u32), &body].concat(),
        ));
        for s in trailing {
            m.extend(s);
        }
        m
    }

    const NOP: &[u8] = &[0x01];
    /// `v128.const 0` then `drop`.
    const SIMD: &[u8] = &[
        0xfd, 0x0c, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x1a,
    ];
    /// `atomic.fence`.
    const ATOMIC: &[u8] = &[0xfe, 0x03, 0x00];
    /// Two `v128.const 0`, `i8x16.relaxed_swizzle` (0xfd 0x100), `drop`.
    const RELAXED_SIMD: &[u8] = &[
        0xfd, 0x0c, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xfd, 0x0c, 0, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xfd, 0x80, 0x02, 0x1a,
    ];
    /// `return_call 0`: the function tail-calls itself.
    const TAIL_CALL: &[u8] = &[0x12, 0x00];
    /// One memory with 64-bit addresses.
    const MEMORY64: &[u8] = &[1, 0x04, 1];
    /// Two plain memories.
    const TWO_MEMORIES: &[u8] = &[2, 0x00, 1, 0x00, 1];

    fn write_temp(name: &str, bytes: &[u8]) -> PathBuf {
        let dir = std::env::temp_dir().join("agentic-engine-safari-gate-tests");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn gate(name: &str, bytes: &[u8]) -> Result<(), String> {
        validate(&write_temp(name, bytes), "wasm-opt")
    }

    #[test]
    fn allows_exactly_what_safari_26_has() {
        assert_eq!(
            FEATURE_FLAGS,
            [
                "--mvp-features",
                "--enable-mutable-globals",
                "--enable-reference-types",
                "--enable-sign-ext",
                "--enable-nontrapping-float-to-int",
                "--enable-bulk-memory",
                "--enable-multivalue",
                "--enable-simd",
                "--enable-exception-handling",
                "--enable-threads",
                "--enable-tail-call",
                "--enable-extended-const",
                "--enable-gc",
            ]
        );
    }

    #[test]
    fn strip_removes_only_the_named_custom_section() {
        let kept = custom("name", b"x");
        let with = module(NOP, false, &[target_features(&["simd128"]), kept.clone()]);
        let without = module(NOP, false, &[kept]);
        assert_eq!(strip_custom_section(&with, "target_features"), Ok(without));
    }

    #[test]
    fn strip_leaves_a_module_without_that_section_unchanged() {
        let m = module(NOP, false, &[]);
        assert_eq!(strip_custom_section(&m, "target_features"), Ok(m));
    }

    #[test]
    fn strip_rejects_bytes_that_are_not_wasm() {
        assert!(strip_custom_section(b"not wasm", "target_features").is_err());
        let truncated = &module(NOP, false, &[])[..12];
        assert!(strip_custom_section(truncated, "target_features").is_err());
    }

    #[test]
    fn executables_come_from_cargo_json_messages() {
        let json = concat!(
            r#"{"reason":"compiler-artifact","executable":"C:\\t\\a-1.wasm","fresh":true}"#,
            "\n",
            r#"{"reason":"compiler-artifact","executable":null}"#,
            "\n",
            r#"{"reason":"build-finished","success":true}"#,
            "\n",
            r#"{"reason":"compiler-artifact","executable":"/t/b \"q\".wasm"}"#,
        );
        assert_eq!(
            executables(json),
            [
                PathBuf::from(r"C:\t\a-1.wasm"),
                PathBuf::from("/t/b \"q\".wasm")
            ]
        );
    }

    #[test]
    fn gate_accepts_a_module_using_no_disallowed_feature() {
        let m = module(NOP, false, &[target_features(&["simd128"])]);
        assert_eq!(gate("plain.wasm", &m), Ok(()));
    }

    #[test]
    fn gate_accepts_simd_threads_and_tail_calls() {
        assert_eq!(gate("simd.wasm", &module(SIMD, false, &[])), Ok(()));
        assert_eq!(gate("atomics.wasm", &module(ATOMIC, true, &[])), Ok(()));
        assert_eq!(
            gate("tail-call.wasm", &module(TAIL_CALL, false, &[])),
            Ok(())
        );
    }

    #[test]
    fn gate_rejects_relaxed_simd_even_when_the_module_declares_it() {
        let declared = [target_features(&["relaxed-simd"])];
        let m = module(RELAXED_SIMD, false, &declared);
        assert!(gate("relaxed-simd.wasm", &m).is_err());
    }

    #[test]
    fn gate_rejects_memory64_and_multiple_memories() {
        assert!(gate("memory64.wasm", &module_with_memories(NOP, MEMORY64, &[])).is_err());
        let two = module_with_memories(NOP, TWO_MEMORIES, &[]);
        assert!(gate("multi-memory.wasm", &two).is_err());
    }

    /// Why the gate strips `target_features`: `wasm-opt` accepts the features a module declares,
    /// so validating the file as built lets relaxed SIMD through.
    #[test]
    fn checking_without_stripping_would_miss_relaxed_simd() {
        let m = module(RELAXED_SIMD, false, &[target_features(&["relaxed-simd"])]);
        let path = write_temp("relaxed-simd-unstripped.wasm", &m);
        let status = std::process::Command::new("wasm-opt")
            .arg(&path)
            .args(FEATURE_FLAGS)
            .output()
            .expect("wasm-opt on PATH")
            .status;
        assert!(status.success());
    }

    /// The test modules are valid apart from the feature under test.
    #[test]
    fn test_modules_are_valid_with_all_features() {
        let plain: &[u8] = &[1, 0x00, 1];
        let shared: &[u8] = &[1, 0x03, 1, 1];
        for (name, code, memories) in [
            ("all-simd.wasm", SIMD, plain),
            ("all-atomics.wasm", ATOMIC, shared),
            ("all-relaxed-simd.wasm", RELAXED_SIMD, plain),
            ("all-tail-call.wasm", TAIL_CALL, plain),
            ("all-memory64.wasm", NOP, MEMORY64),
            ("all-multi-memory.wasm", NOP, TWO_MEMORIES),
        ] {
            let path = write_temp(name, &module_with_memories(code, memories, &[]));
            let status = std::process::Command::new("wasm-opt")
                .arg(&path)
                .arg("--all-features")
                .output()
                .expect("wasm-opt on PATH")
                .status;
            assert!(status.success(), "{name}");
        }
    }
}

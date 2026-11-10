//! The report's lines: printed natively as they come, and kept, so a web page (which has no console a
//! driver reads) can take them all at the end.

use std::sync::Mutex;

static KEPT: Mutex<String> = Mutex::new(String::new());

/// One line of the report.
pub fn line(text: String) {
    #[cfg(not(target_arch = "wasm32"))]
    println!("{text}");
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    kept.push_str(&text);
    kept.push('\n');
}

/// Every line kept so far, leaving none.
pub fn take() -> String {
    std::mem::take(&mut *KEPT.lock().unwrap_or_else(|e| e.into_inner()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn lines_are_kept_until_taken() {
        let _ = super::take();
        say!("a {}", 1);
        say!("b");
        assert_eq!(super::take(), "a 1\nb\n");
        assert_eq!(super::take(), "");
    }
}

//! Source guard for the vendored winit iOS geometry patch (SL-J10, M2).
//!
//! A desktop unit test cannot execute the iOS window implementation, so the simulator run is the
//! behavioural proof. This guard keeps the vendor and the patch from drifting apart: it fails if
//! the window is sized from the safe area again, which is the defect that stretched and cropped
//! the phone frame.

const WINDOW: &str = include_str!("../../vendor/winit/src/platform_impl/ios/window.rs");

#[test]
fn the_ios_host_reports_the_whole_window_not_the_safe_area() {
    // A Windows checkout converts the vendored source to CRLF, and `function_body` matches lines.
    let window = WINDOW.replace("\r\n", "\n");
    let inner_size = function_body(&window, "pub fn inner_size");
    assert!(
        inner_size.contains("self.screen_frame()"),
        "inner_size must measure the window, not the safe area"
    );
    assert!(
        !inner_size.contains("safe_area_screen_space"),
        "inner_size still sizes the surface to the safe area"
    );

    let inner_position = function_body(&window, "pub fn inner_position");
    assert!(
        inner_position.contains("self.screen_frame()"),
        "inner_position must report the window origin, not the safe-area origin"
    );
    assert!(
        !inner_position.contains("safe_area_screen_space"),
        "inner_position still reports the safe-area origin"
    );
}

fn function_body<'a>(source: &'a str, signature: &str) -> &'a str {
    let start = source.find(signature).unwrap_or_else(|| panic!("{signature} is missing"));
    let rest = &source[start..];
    let end = rest.find("\n    }\n").expect("the function has no closing brace") + "\n    }\n".len();
    &rest[..end]
}

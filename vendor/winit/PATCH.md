# Vendored `winit` 0.30.13 (SL-J10, M2)

This is `storytold/winit` at `a517b3846ee8457d84ee4975110bfda6797c44dc` (`craft/0.30.13`),
unchanged except for the iOS window geometry below. The upstream `PATCHES.md` in this directory
still describes every craft-suite patch carried by that revision.

## Why

On iOS the pinned winit returned the *safe area* rect from `Window::inner_size()` and
`Window::inner_position()`. eframe sizes the wgpu surface from `inner_size()`, but the window's
`CAMetalLayer` covers the whole window. On an iPhone 17 simulator (402x874 points, 62 pt top and
34 pt bottom insets) the surface was 402x778 while the layer was 402x874, so the presented frame
was scaled by about 1.12 and cropped at the edges; the shared shell's bottom bar fell outside the
surface. Reporting the safe area is egui-winit's job (`egui-winit/src/safe_area.rs` reads
`keyWindow.safeAreaInsets` independently), not the window's job.

## Changes

- `src/platform_impl/ios/window.rs`: `inner_size()` and `inner_position()` use the window's
  screen frame, matching `outer_size()`/`outer_position()`. `safe_area_screen_space()` is kept
  for the future `Window::safe_area` API and marked `#[allow(dead_code)]`, so the build stays
  warning-free.

Nothing else in the crate is modified.

## Removal

Drop this vendor directory and restore the git `[patch.crates-io] winit` entry once the workspace
moves to a winit release that reports window bounds from `inner_size()` and exposes `safe_area`
separately (winit 0.31), or once eframe sizes its surface from the full window.

## Verification

`cargo xtask ios sim` builds and launches the app on the booted iPhone 17 simulator; the
screenshot is the full 1206x2622 pixels with no horizontal crop and the shell's bottom bar inside
the window. `cargo test -p xtask the_ios_host_reports` is the source guard against dropping the
geometry patch while keeping the vendor.

Upstream: <https://github.com/storytold/winit/tree/craft/0.30.13>. Apache-2.0; the licence is in
`LICENSE`.

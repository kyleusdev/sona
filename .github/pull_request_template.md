## Summary

<!-- Describe what this PR changes and why. -->

## Type of Change

- [ ] Bug fix
- [ ] New feature
- [ ] Audio / DSP / Performance improvement
- [ ] UI / Animation / Customization
- [ ] Documentation / Chore

## Verification Checklist

- [ ] `cargo fmt --all -- --check` passes
- [ ] `cargo check --all-targets` passes with zero warnings
- [ ] `cargo test --workspace` passes
- [ ] No blocking I/O added on the UI thread
- [ ] No `iced::Shadow` introduced in UI styles
- [ ] Idle GUI CPU settles cleanly when paused

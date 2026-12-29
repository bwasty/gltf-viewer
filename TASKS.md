# Tasks

Backlog of planned work. Format: `# NUM [STATE] Title`.

---

# 1 [TODO] Modern release pipeline

Replace the broken third-party CI release setup with GitHub Actions.

- **Dead infrastructure to remove**: `.travis.yml`, `appveyor.yml`, `ci/` directory (before_deploy.sh, before_deploy.ps1, install.sh, script.sh), Travis/AppVeyor badges in README, `[badges.travis-ci]` section in Cargo.toml
- **New workflow**: on tag push, build release binaries for Linux/macOS/Windows and attach them to GitHub Releases
- **Tooling options**: cross-rs/cross, cargo-dist, taiki-e/upload-rust-binary-action
- **Done when**: pushing a semver tag produces binaries for all three platforms, old CI files are gone, README badges point to working CI

---

# 2 [IDEA] Quick video / animated GIF export

Render an animation to MP4 or GIF by exporting a frame sequence and stitching with ffmpeg.

- **Context**: headless mode already exists (`--screenshot`, `--headless`, `--count`); PR #74 adds `--animation` and `--time` for animation playback
- **Rough plan**: new `--video`/`--gif` flag writes numbered PNGs to a temp dir, then shells out to ffmpeg (e.g. `palettegen`/`paletteuse` for high-quality GIF)
- **Open questions**: fps/duration flags, which animation to render (all vs. `--animation N`), output file naming, whether to call ffmpeg or just document the command
- **Done when**: a single command renders an animation clip to MP4 or GIF

---

# 3 [DONE 2026-12-29] Revive for current Rust

PR #72 (glutin 0.29, GitHub Actions CI) and #73 (clippy uninit_vec fix) merged.

- **Leftover**: close issues #71, #67, #65, #12 (all fixed by #72); issue #70 left open as an alternative path (glutin 0.31 / winit 0.30, would drop headless support)

---

# 4 [REVIEW] PR #74 animations/skinning/morph targets

Adds glTF animation playback, linear blend skinning, and morph targets.

- **Owner review**: lgtm (2026-12-29)
- **Waiting for**: Alethe's review
- **PR**: https://github.com/bwasty/gltf-viewer/pull/74

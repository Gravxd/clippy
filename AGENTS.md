# Clippy Project Notes

## Changelogs (`apps/ui/src/changelog.ts`)

- Write all changelog entries in plain, simple, user-friendly language focused on what the user actually notices (e.g., lower CPU/RAM usage, smoother capture, faster saving).
- Avoid internal implementation details and technical jargon (no Win32 API names, D3D11/COM terms, buffer/slab internals, IPC/thread/wait mechanics, or heap fragmentation terminology).
- Keep entries concise; for maintenance releases with no major new features, simple bug-fix and performance bullets are preferred.

## Releases

- Bump the version consistently in:
  - `Cargo.toml` (and update `Cargo.lock`)
  - `apps/ui/package.json`
  - `apps/ui/src-tauri/tauri.conf.json`
  - `installer/clippy.iss`
  - `scripts/install-local.ps1`
- Run `bun run build` in `apps/ui` and `cargo test --workspace --locked` before tagging `v<version>`.

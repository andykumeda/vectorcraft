# VectorCraft assistant integration

Status: **Verified in source; not installed**, 2026-11-09. The desktop integration pins the
qualified shared assistant revision `476bd7ebd087aa057e04e41543994ee5fd1a3bb3`. Signed packaging,
managed delivery, and real two-device helper and document acceptance remain pending.

| Workstream | State | Evidence / remaining acceptance |
| --- | --- | --- |
| Window targeting | Verified in source | Sixteen focused assistant tests include panel epochs, view reuse, stale and cancelled delivery. Native helper and real-window acceptance remain open. Explicit assistant-initiated target transitions remain unsupported. |
| Shared assistant and live tools | Verified in source | The 0.1.7 controller, guarded UI transport and desktop-injected MCP adapter compile. Catalog parity, routing and cancellation pass focused tests; real helper acceptance remains open. |
| Draft and app updates | Verified in source | The panel guards unsaved input and in-flight work, while the integrated app routes updates to ArtCraft Launcher. Native acceptance is still required. |
| Packaging and acceptance | In progress | The packager validates the feature, protocol, source stamp and official tag ancestry. The managed adapter has a synthetic test; real signed package and two-device acceptance remain open. |
| Matching CLI and MCP delivery | Not started | No existing CLI or MCP registration was found on either host. Build and qualify the matching signed CLI; do not register an MCP server automatically. |

The shared assistant is version 0.1.7. Its controller supports a minimum helper version and checks
bridge protocol and `tools-v1` at handshake, and the shared merge has been published to the existing fork. Assistant label
translations have been drafted for the 27 non-English catalogs; language and accessibility checks,
headless parity, target-transition UX, resource/attribution review, and full test/WASM gates
remain open. The prototype's fixed panel binding deliberately requires closing and reopening it
before targeting another document or view. Assistant synthetic input now holds its response until
the app's root UI consumes the full sequence; stale, cancelled or unconfirmed input returns an
error. The focused suite passed the delivery, stale input, cancellation, earlier-settlement and headless UI regressions.
Helper-origin keyboard and text tools are hidden and rejected until helper-panel focus isolation
is proven; document commands remain available. Native menu-equivalent focus also needs testing.

Earlier, a candidate `cargo check` was stopped twice before reaching the app adapter because free space on
the internal system disk approached the agreed floor during concurrent builds, including when the
target was on the external task volume. A later external-target UI library `cargo check` and 15 focused assistant tests passed, as did the separate MCP routing regression. The desktop `cargo check -p vectorcraft --features assistant-integrated` passed against the local shared candidate.
No release is claimed for the current prototype.
Scoped Clippy passed for the UI, MCP and desktop packages with all targets, the
`assistant-integrated` feature, and `-D warnings`, using the then-unpublished local candidate.
After the Clippy fixes, the focused assistant UI suite was rerun: 15 passed, 0 failed;
workspace formatting and `git diff --check` also passed.
The existing installed applications and their profiles, documents, assistant settings and chats
were not changed.

## Final source qualification and delivery state

The integration retains VectorCraft's existing layered architecture: the UI owns the guarded
control queue, cancellation, document/window/epoch binding and fail-closed behavior; the desktop
binary injects an MCP-backed adapter. The adapter uses the existing MCP catalog and dispatch,
excluding assistant self-control and keyboard/text tools until focus isolation is proven. No
assistant host factory means an assistant turn fails closed. The CLI retains its bundled-font
default while library embedders can still opt out.

The final source passed all twelve `cargo xtask ci` gates: formatting, workspace Clippy, tests,
doctests, no-bundled-fonts, PDF dependencies, assets, brands, cursors, localization report,
layers and WASM. Feature-enabled desktop Clippy passed; sixteen focused assistant UI tests and
the desktop adapter's MCP catalog/dispatch, cancellation and self-control regression passed. The
upstream PDF 1.3 pattern test failed once during an earlier full run, then passed an entire
5,042-test engine rerun, 80 isolated repetitions and the later full CI. Its cause was not
conclusively established; no PDF code was changed. A previous offline run stopped at Clippy on a
missing locked crate, subsequently fetched without changing the lock. The first integration
enabled bundled fonts unexpectedly and violated the sibling UI/MCP layer rule; those issues were
fixed before the final run, without weakening either check.

Official v0.21.0 resolves to `11862f61198c8f62c0b22b6c9a331cc5950ac98d`, an ancestor of the
source base. The standard packager and managed adapter still require real signed-artifact and
installation validation. VectorCraft and its CLI are not installed on either host; no MCP server
is registered. No user configuration, document or installed application was changed. Live
helper handshake, model inference, document mutation/undo and two-device UI acceptance remain
unverified. A launcher adapter prototype passes a synthetic test only; it is not installed.

### Native panel width correction

A staged 0.21.0 native smoke exposed a clipped assistant: the resizable panel settled at 167
points, cutting off its header and composer. The host now enforces a 280-point minimum; a synthetic
native run at 1200 × 800 showed the complete controls. The focused assistant suite passed 17 tests,
including the panel-width regression; feature-enabled desktop Clippy passed. A synthetic SVG was
opened, edited and undone without saving, the helper process started, and the panel opened and
closed. A later guarded quit run exited normally; earlier quick quit attempts were inconclusive
because the harness did not verify the panel-close result or pending save state. No live model
inference or two-device acceptance was performed. The prior 12-gate CI result applies to the
preceding integration commit; this small layout correction was separately checked as above.

## AI5: v0.24.1 source reconciliation (2026-11-25)

This isolated candidate starts at the installed native build stamp
`92f54ec232883c2848e7a8c79cc8dc1c6e5c0854`, whose official base is v0.23.0
(`5d0e892e2419f63bc0ea3c743ddff2e81e15fd3a`), and merges official v0.24.1
(`f4922aa7ac99a4f6d56fc68a83a44945207ec610`). It retains the installed assistant
integration and minimum-width fix. The later large-document summary candidate
`4661b275ae4f585c789673701a259f3ecff31732` is intentionally not included: it is not
part of the installed build's provenance.

Core `craft-ui` uses the release's official `bb8320f5` revision. Only assistant
widget imports use the `craft-assistant-ui` alias for the existing fork revision
`476bd7ebd087aa057e04e41543994ee5fd1a3bb3`; the assistant controller/native family
retains that same pin. This avoids substituting the old fork's core UI for newer
upstream APIs. Both share the application's patched egui 0.37 dependency.
The command merge preserves assistant dispatch and the new touch-workspace state.
All 27 translated catalogs preserve the official release content byte-for-byte,
with exactly one retained Assistant translation each.

Static verification: workspace formatting check passed; the diff against the
official tag has no whitespace errors; installed host adapter, guarded dispatcher
and packager contents are unchanged. The broader merge diff includes upstream
trailing whitespace in dimension-help translations, which was not rewritten.
Full Cargo metadata resolution and an offline locked assistant-feature metadata
check passed. Only three official `bb8320f5` UI dependency entries were added by
resolution; no unrelated registry upgrades were requested. Feature-enabled
compilation, focused tests and native acceptance remain separate qualification steps. No installed application, managed
configuration, helper settings or user document was changed. No source was pushed.

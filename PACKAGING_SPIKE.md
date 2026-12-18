# Packaging Feasibility Spike: Windows `UserNotificationListener`

Status: **Evaluated (Conditional GO for dev prototype / NO-GO for un-signed general release)**

## Problem

SuperiorIsland currently ships as a standalone, unsigned portable Windows x64 executable (`superior-island.exe`). Microsoft's WinRT `Windows.UI.Notifications.Management.UserNotificationListener` API requires:

1. **Package identity** at runtime (an unpackaged Win32 `.exe` fails with `APPMODEL_ERROR_NO_PACKAGE` / missing identity).
2. **Manifest capability declaration** (`rescap:userNotificationListener`) in `AppxManifest.xml`.
3. **Explicit user consent** granted in Windows Settings (*Privacy & security → Notifications*) and prompted on first access.

Scraped UI Automation or undocumented shell hooks must **not** be used to bypass these controls.

## Local SDK Tooling Check

Verified on Windows build host (`Windows Kits\10\bin\10.0.26100.0\x64\`):

- `makeappx.exe` is available for MSIX / sparse package creation.
- `signtool.exe` is available for Authenticode code signing.

The `windows` 0.58 crate also exposes `UI_Notifications_Management` (`UserNotificationListener`) as an optional feature when an identity-bearing build target is ready.

## Packaging Options Compared

| Option | Keeps Portable `.exe`? | Grants Package Identity? | Signing Requirement | Verdict |
|---|---|---|---|---|
| **Portable `.exe` only (current)** | Yes | No | Optional (currently unsigned) | Cannot use `UserNotificationListener`; keep as default distribution until signing is solved. |
| **Sparse MSIX + External Location** | Yes (`superior-island.exe` stays standalone alongside `.msix`) | Yes, once registered via `Add-AppxPackage -ExternalLocation` | **Required** (cert must be trusted by user/machine store) | **Best dual-mode path**: preserves portable EXE while enabling opt-in notifications on signed installs. |
| **Full MSIX Package** | No (installed into `WindowsApps`) | Yes | **Required** (trusted CA, Microsoft Store, or sideloaded cert) | Cleanest consumer install UX once a trusted signing certificate is available. |

## Recommended Decision (Go / No-Go)

- **For general public releases right now: NO-GO on shipping signed notifications** until an Authenticode signing identity (e.g., Azure Trusted Signing or a public CA cert) is provisioned, because unsigned MSIX packages cannot be installed on standard Windows machines.
- **For local/dev prototyping: GO via Sparse MSIX (implemented)**:
  1. `src/notifications.rs` checks `GetCurrentPackageFullName` before calling `UserNotificationListener`, so the portable `superior-island.exe` remains safe and functional (reporting `RequiresPackageIdentity` / `"needs MSIX"` when unpackaged).
  2. `packaging/AppxManifest.xml` declares `uap10:AllowExternalContent`, `rescap:runFullTrust`, and `rescap:userNotificationListener` (validated via `makeappx.exe` `10.0.26100.9457`).
  3. `packaging/build-sparse-msix.ps1` packs the sparse `.msix` with `makeappx.exe pack /nv` and optionally signs with `signtool.exe`, ready for `Add-AppxPackage -Path <pkg.msix> -ExternalLocation <dir>`.
  4. `Style → Prefs` exposes the explicit opt-in `NOTIF LISTENER` toggle (`Settings.notifications_enabled`, defaulting to `false`).

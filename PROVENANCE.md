# Provenance and Licensing

This repository is an original implementation, not a copy of another project.
The architecture and README credit projects whose public work informed the
design.

## MIT sources

- WinUltra
- WindyLand
- Tomte
- Dynamic Island for Windows (devcode90 / Windhawk `dynamic-island-for-windows` v1.4.0)

MIT source may be reused with its copyright notice and license included.
This repository only uses MIT projects for architectural and UX inspiration;
no copied feature implementation is claimed.

## GPL source

- FluentFlyout is GPL-3.0-or-later.

Its source should not be copied into a MIT repository unless the combined
work is also GPL-compatible and the copied files retain GPL headers and
copyright notices. GPL concepts may be studied and independently reworked,
while the final implementation must use original code.

## Store-only proprietary sources

DeskHalo, NotchNook and other Microsoft Store apps are not open-source
implementations. Their publicly visible feature lists can inform UX ideas,
but source code and assets must not be copied.

## Current status

All Rust source files are original implementations written for SuperiorIsland using
Windows Win32, COM, WinRT, PDH, WIC, WASAPI, OLE Drag-and-Drop, Windows.Media.Ocr,
Windows.Devices.Radios, SetDeviceGammaRamp, WinHTTP, and Direct2D/DirectWrite APIs.
Architecture and UX concepts (such as dynamic idle sizing, DWM companion backdrop,
contrast-safe media accent extraction, gated WASAPI spectrum analysis, synced LRC
lyrics, calendar task highlighting, Game HUD, per-app mixer, microphone mute toggle,
radio/night-tint/focus controls, offline calculator/converter/color-picker/OCR/QR tools,
session LAN Drop, OLE drag-out, and on-demand Command & Lookup palette) draw
inspiration from the MIT-licensed projects above without copying GPL sources or assets.

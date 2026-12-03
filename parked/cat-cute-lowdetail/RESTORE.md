# Parked: cat-cute-lowdetail

This is the 145x39, 10-level ping-pong loop from 2026-11-28 — the small, sparse
cat whose animation read well. It is kept here so it can be restored if the
higher-detail version is not preferred.

Contents:
- `cat-clips.js` — the exact `window.CAT_CLIPS.loop` used by the app.
- `screenshot.png` — the 1:1 stage capture at review time.

To restore:

```powershell
Copy-Item parked\cat-cute-lowdetail\cat-clips.js ui-web\cat-clips.js -Force
& "$env:USERPROFILE\.cargo\bin\cargo.exe" build --release
```

Then start Portside as usual. The loop player, stage width and fit logic are
shared; `cat-clips.js` is the only cat data that differs.

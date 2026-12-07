# installer/ — All-in-One assembly (C4, ADR-007, P1 accepted)

This directory holds everything the Windows installer adds around the four
build artifacts:

```
RestaurantOS-Setup.exe  (NSIS via Tauri — built on a Windows machine)
├── bin/ros-server.exe        cargo build --release --features winsvc,embedded-pg
├── bin/RestaurantOS*.exe     Tauri bundles for POS / Admin / KDS
├── pg/                       optional: pre-seeded theseus PG17 archive (offline installs)
└── hooks.nsh                 NSIS custom install steps (this directory)
```

## What `hooks.nsh` implements

| Step | Mechanism | State |
|---|---|---|
| Stop + remove an older `RestaurantOS` service | `sc stop` / `sc delete` | implemented |
| Register the server as an auto-start service with crash-restart | `sc create … start= auto` + `sc failure …` | implemented |
| Firewall rule for the server port | `netsh advfirewall firewall add rule` | implemented |
| Machine environment for the service (SCM-injected) | `WriteRegMultiStr HKLM …\Services\RestaurantOS\Environment` | implemented |
| Generated secrets at install time | **TODO(M2)** — needs an NSIS crypto plugin or the rcgen helper binary; the operator sets `ROS_JWT_SECRET` in the registry Environment until then (production refuses published defaults) | TODO(M2) |
| Data locations | `%ProgramData%\RestaurantOS\{data,backups,logs,web}` — never `Program Files` | implemented |
| Local CA + server certificate | **TODO(M2)** — needs the rcgen helper binary (`ros-server --install-ca`); until then the installer writes `ROS_TLS_PROXY=false` and the admin sets certificates per docs/OPERATIONS §TLS, or the deploy stays behind a TLS-terminating proxy (`ROS_TLS_PROXY=true`) | TODO(M2) |
| Pre-seed the embedded PG archive for offline installs | copy `pg/*.zip` into `%ProgramData%\RestaurantOS\pg-cache` — requires pointing theseus's cache dir there | TODO(M2) |
| Uninstall keeps data by default; explicit double-confirm delete | implemented (checkbox + `DeleteRegValues`) | implemented |

## Assembly (on a Windows machine)

```powershell
npm ci
npm run build                      # web bundles for the five apps
cargo build --release --locked --features winsvc,embedded-pg   # ros-server.exe
bash scripts/package.sh suite      # assembles dist-packages/windows/suite/
# then build the Tauri installer with installer/hooks.nsh configured in
# tauri.conf.json > bundle > windows > nsis > installerHooks
```

## Service environment contract

The SCM injects the registry `Environment` values into the service process, so
`ros-server` finds its configuration without a shell: `ROS_ENV=production`,
`ROS_EMBEDDED_PG=true`, data/backup/log directories under `%ProgramData%`, the
generated `ROS_JWT_SECRET`, and `ROS_WEB_DIR` pointing at the bundled web UIs.
`sc failure` restarts the service after a crash (5 s backoff, reset daily).

First boot performs the embedded-PG download unless the archive was
pre-seeded; `superuser-password` lives next to the data directory (see the
C4 notes in docs/CHANGELOG).

; Restaurant OS — NSIS custom install hooks (C4 / ADR-007 / P1 accepted).
; Referenced from tauri.conf.json > bundle > windows > nsis > installerHooks.
;
; Contract: the service runs `bin/ros-server.exe` built with
; --features winsvc,embedded-pg. The server self-provisions its embedded
; PostgreSQL on first boot (see installer/README.md); the SCM injects the
; registry Environment below so no shell profile is needed.

!macro NSIS_HOOK_POSTINSTALL
  DetailPrint "RestaurantOS: registering the central server service…"

  ; Absolute paths used by the service and the firewall rule.
  Var /GLOBAL RosServerExe
  StrCpy $RosServerExe "$INSTDIR\bin\ros-server.exe"
  Var /GLOBAL RosDataRoot
  StrCpy $RosDataRoot "$COMMONPROGRAMDATA\RestaurantOS"

  ; Data lives in ProgramData (writable, ACL-protected) — never Program Files.
  CreateDirectory "$RosDataRoot\data"
  CreateDirectory "$RosDataRoot\backups"
  CreateDirectory "$RosDataRoot\logs"
  CreateDirectory "$RosDataRoot\web"
  ; accesscontrol: grant the service account (LocalSystem already has it;
  ; keep the directory ACLs as the installer left them).

  ; Stop + remove an older service from a previous installation (upgrade path).
  nsExec::ExecToLog 'sc stop RestaurantOS'
  Sleep 2000
  nsExec::ExecToLog 'sc delete RestaurantOS'

  ; Register as an auto-start service; SCM restarts it after a crash.
  nsExec::ExecToLog 'sc create RestaurantOS binPath= "$\"$RosServerExe$\"" start= auto DisplayName= "Restaurant OS Server"'
  nsExec::ExecToLog 'sc description RestaurantOS "Restaurant OS central server (modular monolith) — REST + WebSocket over the LAN"'
  nsExec::ExecToLog 'sc failure RestaurantOS reset= 86400 actions= restart/5000'

  ; Machine environment injected by the SCM into the service process.
  ; NOTE: this block is the single source of truth for the service config.
  ; TODO(M2): generate ROS_JWT_SECRET here (needs an NSIS crypto plugin or
  ; the rcgen/helper binary) — until then the operator sets it once via the
  ; registry Environment value; production refuses the published defaults
  ; (docs/DECISIONS D-24/P-series).
  nsExec::ExecToLog 'reg add "HKLM\SYSTEM\CurrentControlSet\Services\RestaurantOS\Environment" /v ROS_ENV /t REG_SZ /d production /f'
  nsExec::ExecToLog 'reg add "HKLM\SYSTEM\CurrentControlSet\Services\RestaurantOS\Environment" /v ROS_BIND_ADDR /t REG_SZ /d "0.0.0.0:8080" /f'
  nsExec::ExecToLog 'reg add "HKLM\SYSTEM\CurrentControlSet\Services\RestaurantOS\Environment" /v ROS_EMBEDDED_PG /t REG_SZ /d true /f'
  nsExec::ExecToLog 'reg add "HKLM\SYSTEM\CurrentControlSet\Services\RestaurantOS\Environment" /v ROS_EMBEDDED_PG_DATA_DIR /t REG_SZ /d "$RosDataRoot\data" /f'
  nsExec::ExecToLog 'reg add "HKLM\SYSTEM\CurrentControlSet\Services\RestaurantOS\Environment" /v ROS_BACKUP_DIR /t REG_SZ /d "$RosDataRoot\backups" /f'
  nsExec::ExecToLog 'reg add "HKLM\SYSTEM\CurrentControlSet\Services\RestaurantOS\Environment" /v ROS_LOG_DIR /t REG_SZ /d "$RosDataRoot\logs" /f'
  nsExec::ExecToLog 'reg add "HKLM\SYSTEM\CurrentControlSet\Services\RestaurantOS\Environment" /v ROS_WEB_DIR /t REG_SZ /d "$INSTDIR\web" /f'

  ; Firewall rule for the LAN port (admin rights: the installer runs elevated).
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="RestaurantOS Server"'
  nsExec::ExecToLog 'netsh advfirewall firewall add rule name="RestaurantOS Server" dir=in action=allow protocol=TCP localport=8080'

  DetailPrint "RestaurantOS: service registered (auto-start, crash-restart)."
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; Stop and remove the service; data is kept by default (P1 decision).
  nsExec::ExecToLog 'sc stop RestaurantOS'
  Sleep 2000
  nsExec::ExecToLog 'sc delete RestaurantOS'
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="RestaurantOS Server"'
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; Deliberately NO delete of $COMMONPROGRAMDATA\RestaurantOS — uninstalling
  ; the app must never destroy the restaurant's data (ADR-007 item 8). A
  ; full data wipe is an explicit, separate, double-confirmed action left to
  ; the operator (delete the folder by hand).
  DetailPrint "RestaurantOS: data kept in $COMMONPROGRAMDATA\RestaurantOS (delete by hand only)."
!macroend

; TODO(M2): local CA + server certificate generation (needs the rcgen helper
; binary), pre-seeded offline PG archive wiring, and the guided first-boot
; handoff that opens Administration instead of the console.

# LAN print agent (optional)

Restaurant OS already spools every receipt/kitchen ticket server-side. When the
server can reach the printer on TCP 9100 it sends jobs itself; when it cannot
(printer on another segment, server in a closet, USB/Ethernet bridge), run this
agent on any machine that *can* reach both the server and the printer.

It is a thin client of the documented print spool API — it never touches the
database and holds no printer logic beyond writing bytes to a socket.

## Run

```bash
export ROS_SERVER=http://192.168.1.10:8080
export ROS_USERNAME=owner
export ROS_PASSWORD='********'
export ROS_PRINTER_HOST=192.168.1.60
export ROS_PRINTER_PORT=9100          # default 9100
export ROS_POLL_MS=3000               # default 3000
# Paired device (required once any device is authorized on the installation):
export ROS_DEVICE_ID=…                 # from POST /api/v1/devices/register
export ROS_DEVICE_TOKEN=…              # shown once, at registration

node tools/print-agent/index.mjs          # continuous
node tools/print-agent/index.mjs --once   # drain the queue once (cron/systemd timer)
```

Requirements: Node 20+ (built-in `fetch`), no npm dependencies.

## Pair the agent (device gate)

The server refuses password logins that do not come from an authorized device.
Register the agent once and authorize it like any other device:

```bash
curl -s -X POST "$ROS_SERVER/api/v1/devices/register" \
  -H 'Content-Type: application/json' \
  -d '{"name":"print-agent","app_type":"admin"}'
# → { device_id, device_token }  (token is shown once)
```

Then authorize `print-agent` in Admin → Devices and export both values.
The agent prints the same steps and exits with code 2 if it is run without them
on a gated installation.

## Behaviour

- Signs in with username/password (plus the paired device) and re-signs in automatically on `401`.
- Leases jobs with `POST /print/jobs/claim { worker, limit }` (ROS-PRINT-001): the server
  hands over the raw ESC/POS payload plus a lease, so two agents never print the same ticket.
- Writes each leased job's bytes to the printer socket, then reports the outcome with
  `POST /print/jobs/{id}/mark`: `sent` on success.
- A printer error marks the job `failed` with the message, so the Admin console
  and reprint button show the real reason (nothing is silently retried).
- `Ctrl+C` stops after the current job.

The account used needs `printing.view` and `printing.print`. Use a dedicated
user with only those permissions if you want the agent's token to be minimal.

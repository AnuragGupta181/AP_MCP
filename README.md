# AP_MCP

AP_MCP is a [Model Context Protocol](https://modelcontextprotocol.io) server for
[ArduPilot](https://ardupilot.org) vehicles. It lets an AI assistant such as Claude read from,
fly and configure ArduPilot vehicles over MAVLink, with the limits on what the assistant may do
enforced by the server, not by the prompt.

## Status

Early preview. By default the server is read-only. Started with `--profile flight` it can also
arm, fly and configure a simulated vehicle; commanding real hardware takes a second switch,
`--allow-real-vehicle`. Flight tools are tested on Copter only. See [Safety](#safety) before
using it on a real vehicle.

## Build

Install Rust with [rustup](https://rustup.rs), then:

```
cargo build --release
```

The binary is `target/release/ap_mcp` (`ap_mcp.exe` on Windows). On Linux the serial-port
support needs `libudev` first: `sudo apt-get install libudev-dev pkg-config`.

## Run against SITL

Start a simulated vehicle:

```
sim_vehicle.py -v Copter
```

`sim_vehicle.py` sends MAVLink to UDP port 14550, which is where `ap_mcp` listens by default.
An MCP host starts the server for you (see below). To try it by hand, use the MCP inspector:

```
npx @modelcontextprotocol/inspector target/release/ap_mcp --connection udpin:0.0.0.0:14550
```

If a ground station is already using port 14550, connect to SITL's second serial port instead
with `--connection tcpout:127.0.0.1:5762`.

The server starts whether or not a vehicle is present. Until one is heard, every tool answers
with a message saying which address it is waiting on, or why that address could not be opened
(for example, another program already holds the UDP port).

## Connection strings

| Link | `--connection` |
|---|---|
| UDP, vehicle or ground station sends to us (default) | `udpin:0.0.0.0:14550` |
| UDP, we send first | `udpout:192.168.1.10:14550` |
| TCP | `tcpout:127.0.0.1:5762` |
| USB or telemetry radio, Linux | `serial:/dev/ttyACM0:115200` |
| USB or telemetry radio, Windows | `serial:COM5:115200` |

To run alongside Mission Planner, keep Mission Planner connected to the vehicle and forward
MAVLink from it: press Ctrl-F, choose "MAVLink", select "UDP Client", and send to
`127.0.0.1:14550`. Then use the default `udpin:0.0.0.0:14550`.

On a shared link like this, requests from `ap_mcp` reach the vehicle on the ground station's
channel. See [Safety](#safety) for what it sends and how to stop it sending stream requests.

## Add it to an MCP host

Claude Desktop, Claude Code and Cursor share this configuration shape:

```json
{
  "mcpServers": {
    "ardupilot": {
      "command": "/full/path/to/ap_mcp",
      "args": ["--connection", "udpin:0.0.0.0:14550"]
    }
  }
}
```

Add `"--profile", "flight"` to `args` to let the assistant fly a simulated vehicle.

Run `ap_mcp --help` for all options.

## Tools

Read-only profile (the default):

| Tool | What it does |
|---|---|
| `get_vehicle_state` | Mode, armed and flying flags, position, attitude, battery, GPS, the age of each reading, and whether the link is alive |
| `get_health_summary` | Pre-arm result, faulty sensors, failsafe, GPS fix and recent warnings in one call |
| `wait_until` | Wait for the vehicle to be armed or disarmed, flying or landed, in a mode or at a height |
| `get_status_messages` | The vehicle's recent text messages, such as pre-arm failures |
| `get_parameter`, `list_parameters` | One parameter by name, or all of them by prefix |
| `search_parameters` | Search ArduPilot's parameter documentation by words |
| `get_mission` | Download the stored mission |
| `list_vehicles`, `list_links`, `list_serial_ports` | What is connected, and what could be |
| `connect`, `disconnect` | Open or close another MAVLink connection while running |

Added by `--profile flight`:

| Tool | What it does |
|---|---|
| `arm`, `disarm` | Arm or disarm; the vehicle's own checks apply and are never forced |
| `arm_and_takeoff`, `takeoff` | Take off to a height |
| `goto`, `move_relative` | Fly to a latitude and longitude, or by a distance along the vehicle's own axes |
| `move_velocity` | Fly at a velocity for up to 30 seconds, then stop |
| `set_yaw`, `set_speed`, `set_mode` | Turn, set ground speed, change mode |
| `hold`, `land`, `return_to_launch` | Stop, land or come home |
| `set_parameter` | Change a parameter, checked against its documented range |
| `set_mission`, `clear_mission`, `set_current_mission_item` | Replace, remove or step through the mission |

Every tool takes an optional `system_id`, needed only when more than one vehicle is connected.
Tools that change the vehicle report the state measured afterwards, and movement tools wait for
the vehicle to arrive (up to `--motion-wait-s`, 30 by default).

Parameter documentation is downloaded from autotest.ardupilot.org on first use and kept for a
week. It describes the latest ArduPilot release, which may differ from the vehicle's firmware.
Use `--param-docs <file>` to supply your own `apm.pdef.json`, or `--no-param-docs` to download
nothing.

## Safety

An assistant can be wrong, and can be talked into things. So the rules below are applied by the
server on every call; none of them depends on what the assistant was told.

- **Read-only unless asked.** Without `--profile flight`, tools that change a vehicle are not
  listed and cannot be called.
- **Simulators only unless asked twice.** In the flight profile those tools still refuse to act
  on a vehicle that is not a simulator, unless the server was also started with
  `--allow-real-vehicle`. A simulator is recognised by its `SIM_*` parameters, not by the
  connection string, and is asked again every 30 seconds and whenever it reappears. The check is
  made on the same link the command is sent on.
- **Limits.** Heights above `--max-altitude-m` (30), positions further than `--max-distance-m`
  (200) from where the vehicle's position estimate started, and speeds above `--max-speed-m-s`
  (10) are refused, never shortened. Every position in a mission is checked the same way.
  `move_velocity` is refused when flying that long would end outside the limits, watches the
  position while it flies and stops early if a limit is passed, the mode changes or the vehicle
  stops being heard.
- **Modes.** `set_mode` selects only modes the autopilot flies by itself (on a Copter: GUIDED,
  LOITER, BRAKE, LAND, RTL, SMART_RTL). AUTO needs `--allow-auto-mode`. Pilot-flown modes are
  refused.
- **Protected parameters.** Fence, failsafe, arming-check, avoidance and system-ID parameters
  (`FENCE_*`, `FS_*`, `*_FS_*`, `ARMING_*`, `AFS_*`, `AVOID_*`, `BRD_SAFETY*`, `THR_FAILSAFE`,
  `DISARM_DELAY`, the `SYSID` parameters) cannot be changed. This list cannot be complete: other
  parameters, such as waypoint speed or return altitude, also change how the vehicle flies.
- **Missions.** Only navigation commands the limits understand can be uploaded, with heights
  above home; commands that move servos, switch the fence or set home are refused. A mission
  cannot be replaced, cleared or re-pointed while the vehicle is armed in AUTO.
- **Known state only.** Movements are checked against the vehicle's position, so they are
  refused when that position is more than a few seconds old or the heartbeat has stopped.
- **No forcing.** Arming never bypasses pre-arm checks; a refusal comes back with the vehicle's
  own reason. Disarming is refused in flight.
- **Stopping is never held back.** `hold`, `land` and `return_to_launch` skip the limits and are
  marked so that an MCP host need not ask before running them.

These reduce risk; they do not remove it. Configure the autopilot's own geofence and failsafes,
keep a pilot with a transmitter ready, and test in SITL first.

What the server sends without being asked:

- its own heartbeat, once a second. By default it presents itself as a companion computer
  (system ID 250), so a ground station on the same link keeps its role and its failsafe keeps
  working; a companion may not use 255, the ground station's ID. Start it with `--role gcs` to
  present it as a ground station instead (system ID 254, or 255 with `--source-system 255`).
- stream requests (`MAV_CMD_SET_MESSAGE_INTERVAL`, 4 Hz) for position, attitude, battery and GPS
  messages, but only for those the vehicle is not already sending two seconds after it is found.
  Messages a ground station has already set up are left at its rates. A requested message is
  added to the link it was asked on, so on a slow telemetry radio shared with a ground station
  use `--telemetry-hz 0` to send no stream requests at all.

## Contributing

Changes come in through pull requests. Commit messages follow ArduPilot's style: a prefix naming
the part changed, then what changed, for example `ap_mcp_mavlink: add mission download`.

CI runs these, so run them before pushing:

```
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo deny check licenses
```

CI also runs the server against ArduCopter SITL built from ArduPilot `master`. To do the same
on Ubuntu:

```
tests/clone_ardupilot.sh              # shallow clone into target/ardupilot
tests/install_ardupilot_prereqs.sh    # first time only
tests/build_ardupilot_sitl.sh
tests/run_sitl_tests.sh
```

Each script takes another ArduPilot checkout as its first argument, and `ARDUPILOT_REPOSITORY`
or `ARDUPILOT_REF` choose a fork or branch when cloning. With a simulator you have already
built, set `AP_MCP_SITL_BIN` to the `arducopter` binary and run
`cargo test -p ap_mcp --test sitl -- --ignored`. Each simulated vehicle logs to
`target/tmp/sitl/<test>/arducopter.log`.

The workspace has three crates under `crates/`: `ap_mcp_core` (vehicle state, the backend trait,
the safety rules and the skill registry), `ap_mcp_mavlink` (the MAVLink backend) and `ap_mcp`
(the skills, the MCP server and the binary).

## Licence

GPL-3.0-or-later. See [LICENSE](LICENSE).

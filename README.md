# AP_MCP

AP_MCP is a [Model Context Protocol](https://modelcontextprotocol.io) server for
[ArduPilot](https://ardupilot.org) vehicles. It lets an AI assistant such as Claude read from,
fly and configure ArduPilot vehicles over MAVLink.

## Status

Early preview. By default the server has full access: it can arm, fly and configure any vehicle
it is connected to, real or simulated. Restrictions such as read-only tools, simulators only and
altitude, distance and speed limits are switched on with flags. Flight tools are tested on
Copter only. See [Safety](#safety) before using it on a real vehicle.

## Quick start

1. **Get the executable.** Either download it, or the `.mcpb` bundle that contains it, from a
   release or from the artifacts of a pull request's Release run, or [build it](#build).
2. **Start a vehicle.** For a simulator, Mission Planner's Simulation tab or `sim_vehicle.py`
   both work; see [Run against SITL](#run-against-sitl).
3. **Add the server to your assistant**, giving it the MAVLink connection. See
   [Add it to an MCP host](#add-it-to-an-mcp-host). For a simulator on the same computer the
   connection is usually `tcpout:127.0.0.1:5762`.
4. **Ask.** "What state is the vehicle in?", then "take off to 10 metres".

## Build

Install Rust with [rustup](https://rustup.rs), then:

```
cargo build --release
```

The binary is `target/release/ap_mcp` (`ap_mcp.exe` on Windows).

- **Linux:** the serial-port support needs `libudev` first:
  `sudo apt-get install libudev-dev pkg-config`.
- **Windows:** rustup offers to install the Visual Studio C++ build tools, which the build
  needs; accept. Then run `cargo build --release` in the folder holding this README.
- **macOS:** the Xcode command line tools (`xcode-select --install`).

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
with `--connection tcpout:127.0.0.1:5762`. That is also the address to use with the simulator
Mission Planner starts from its Simulation tab: Mission Planner itself holds port 5760, and
5762 is free for `ap_mcp`.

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

The host starts `ap_mcp` itself and talks to it over its standard input and output. You tell
the host where the executable is and which MAVLink connection to use, with the `--connection`
flag or the `AP_MCP_CONNECTION` environment variable. The examples use SITL's second serial
port, `tcpout:127.0.0.1:5762`, which leaves port 5760 free for MAVProxy or another ground
station.

Tested so far with Claude Code and Claude Desktop on Linux.

### Claude Code

Either add it from the command line:

```
claude mcp add ardupilot -- /full/path/to/ap_mcp --connection tcpout:127.0.0.1:5762
```

or put this in a `.mcp.json` file at the top of your project (the same text is in
[`examples/mcp_servers.json`](examples/mcp_servers.json), ready to copy and edit):

```json
{
  "mcpServers": {
    "ardupilot": {
      "command": "/full/path/to/ap_mcp",
      "args": ["--connection", "tcpout:127.0.0.1:5762"]
    }
  }
}
```

Start `claude`, and `/mcp` shows whether the server is connected.

### Claude Desktop

Add the same `ardupilot` entry under `mcpServers` in `claude_desktop_config.json`, keeping
anything already in the file, then quit Claude Desktop completely and start it again:

| System | File |
|---|---|
| Linux | `~/.config/Claude/claude_desktop_config.json` |
| macOS | `~/Library/Application Support/Claude/claude_desktop_config.json` |
| Windows | `%APPDATA%\Claude\claude_desktop_config.json` |

On Windows the command is the full path to `ap_mcp.exe`, with each backslash doubled. If the
server does not appear, `mcp-server-ardupilot.log` in Claude Desktop's `logs` folder says why.

On Windows and macOS there is also a bundle, which needs no file editing: open Settings,
Extensions, and install `ap_mcp-win32.mcpb` or `ap_mcp-darwin.mcpb`. The executable is inside
it and the install dialog asks for the MAVLink connection. Claude Desktop on Linux has no
Extensions page, so use the config file there.

There are three ways to get a bundle:

- **From the repository.** [`mcpb/bundles/`](mcpb/bundles) holds a bundle built at the last
  release, so it can be older than the code beside it.
- **From a build on GitHub.** Every pull request and every run of the Release workflow builds
  the bundle and the bare executable for Windows, macOS and Linux and attaches them to the run
  as artifacts. A version tag also publishes them as a release.
- **Build it yourself**, for the system you are on:

  ```
  cargo build --release
  python3 mcpb/pack.py
  ```

  On Windows the second command is `python mcpb\pack.py`. It asks nothing and writes
  `target/ap_mcp-<system>.mcpb` from [`mcpb/manifest.json`](mcpb/manifest.json) and the
  executable just built.

### Other hosts

Cursor (`.cursor/mcp.json`) and other hosts that read an `mcpServers` entry take the same
JSON. Any program that can start a process and speak MCP over its input and output can use the
server. Hosts that can only reach a server over the network are not supported yet.

### Options

Use `"env": {"AP_MCP_CONNECTION": "..."}` in place of `args` if you prefer. Add
`"--profile", "readonly"` to `args` for an assistant that can look but not touch. Run
`ap_mcp --help` for all options.

## Tools

Tools that only read, which are all that `--profile readonly` offers:

| Tool | What it does |
|---|---|
| `get_vehicle_state` | Firmware version, mode, armed and flying flags, position, attitude, battery, GPS, the age of each reading, and whether the link is alive |
| `get_health_summary` | Pre-arm result, faulty sensors, failsafe, GPS fix and recent warnings in one call |
| `wait_until` | Wait for the vehicle to be armed or disarmed, flying or landed, in a mode or at a height |
| `get_status_messages` | The vehicle's recent text messages, such as pre-arm failures |
| `get_parameter`, `list_parameters` | One parameter by name, or all of them by prefix. A name the vehicle does not have is answered with the similar names it does have |
| `search_parameters` | Search the parameter documentation for the vehicle's firmware version by words, marking which results the vehicle has |
| `get_mission` | Download the stored mission |
| `list_vehicles`, `list_links`, `list_serial_ports` | What is connected, and what could be |
| `connect`, `disconnect` | Open or close another MAVLink connection while running |

Tools that change the vehicle:

| Tool | What it does |
|---|---|
| `arm`, `disarm` | Arm or disarm; the vehicle's own checks decide |
| `force_arm`, `force_disarm` | Arm past the pre-arm checks, or stop the motors at once even in flight |
| `arm_and_takeoff`, `takeoff` | Take off to a height |
| `goto`, `move_relative` | Fly to a latitude and longitude, or by a distance along the vehicle's own axes |
| `move_velocity` | Fly at a velocity for up to 30 seconds, then stop |
| `set_yaw`, `set_speed`, `set_mode` | Turn, set ground speed, change to any mode |
| `hold`, `land`, `return_to_launch` | Stop, land or come home |
| `set_parameter` | Change a parameter, checked against its documented range |
| `set_mission`, `clear_mission`, `set_current_mission_item` | Replace, remove or step through the mission; any mission command, by name or number |
| `start_mission` | Start the stored mission from the ground or in flight, arming first if needed |

Every tool takes an optional `system_id`, needed only when more than one vehicle is connected.
Tools that change the vehicle report the state measured afterwards, and movement tools wait for
the vehicle to arrive (up to `--motion-wait-s`, 30 by default).

### Direct commands

The server also offers MCP prompts, which hosts show as slash commands, for the things you may
want done at once without describing them:

| Command | Tool it calls |
|---|---|
| `rtl` | `return_to_launch` |
| `land` | `land` |
| `hold` | `hold` |
| `disarm` | `disarm` |
| `force_disarm` | `force_disarm` |
| `force_arm` | `force_arm` |

In Claude Code they appear as `/mcp__ardupilot__rtl` and so on. Each takes an optional
`system_id`. A direct command still goes through the assistant: it is a fixed instruction to
call that one tool straight away, not a path around the assistant. If the assistant is in the
middle of something, interrupt it first. Keep a transmitter or ground station as the real
emergency stop.

Parameter documentation is downloaded from autotest.ardupilot.org on first use. A vehicle on a
stable release gets that release's documentation, which is kept on disk for good. Any other
vehicle, such as a development build, gets the latest, which is fetched again after a week.
Parameters are renamed between releases (`ARMING_CHECK` became `ARMING_SKIPCHK`), so the
releases already on disk are also used to say that a name the vehicle does not have belongs to
another release. Use `--param-docs <file>` to supply your own `apm.pdef.json` or `apm.pdef.xml`,
or `--no-param-docs` to download nothing.

## Safety

The server does what the assistant asks. An assistant can be wrong, and can be talked into
things, so on a real vehicle configure the autopilot's own geofence and failsafes, keep a pilot
with a transmitter ready, and test in SITL first.

Some things hold however the server is started:

- **Known state only.** Movements are worked out from the vehicle's position, so they are
  refused when that position is more than a few seconds old or the heartbeat has stopped.
- **The vehicle decides on arming.** `arm` and `disarm` are sent without the force option, so
  the vehicle's own checks apply and a refusal comes back with its reason. Forcing is a
  separate, plainly named tool: `force_arm` skips the pre-arm checks, and `force_disarm` stops
  the motors even in flight, so a flying vehicle falls.
- **Missions in flight.** A mission cannot be replaced, cleared or re-pointed while the vehicle
  is armed in AUTO.
- **Stopping is never held back.** `hold`, `land` and `return_to_launch` skip every restriction
  below and are marked so that an MCP host need not ask before running them.

Restrictions are opt-in. Each is applied by the server on every call, whatever the assistant
was told:

| Flag | Effect |
|---|---|
| `--profile readonly` | Tools that change a vehicle are not listed and cannot be called |
| `--simulators-only` | Those tools refuse to act on a vehicle that is not a simulator. A simulator is recognised by its `SIM_*` parameters, and is asked again every 30 seconds and whenever it reappears |
| `--max-altitude-m <m>` | Heights above this are refused, never shortened |
| `--max-distance-m <m>` | Positions further than this from where the vehicle's position estimate started are refused |
| `--max-speed-m-s <m/s>` | Speeds above this are refused |
| `--autonomous-modes-only` | `set_mode` selects only modes the autopilot flies by itself (on a Copter: GUIDED, LOITER, BRAKE, LAND, RTL, SMART_RTL, AUTO) |
| `--protect-parameters` | Fence, failsafe, arming-check, avoidance and system-ID parameters (`FENCE_*`, `FS_*`, `*_FS_*`, `ARMING_*`, `AFS_*`, `AVOID_*`, `BRD_SAFETY*`, `THR_FAILSAFE`, `DISARM_DELAY`, the `SYSID` parameters) cannot be changed |

With limits set, every position in an uploaded mission is checked the same way, and
`move_velocity` is refused when flying that long would end outside them and stops early if one
is passed.

What the server sends without being asked:

- its own heartbeat, once a second. By default it presents itself as a companion computer
  (system ID 250), so a ground station on the same link keeps its role and its failsafe keeps
  working; a companion may not use 255, the ground station's ID. Start it with `--role gcs` to
  present it as a ground station instead (system ID 254, or 255 with `--source-system 255`).
- one request for the firmware version (`MAV_CMD_REQUEST_MESSAGE` for `AUTOPILOT_VERSION`) when
  a vehicle appears, repeated a few times if it goes unanswered.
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

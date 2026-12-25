# AM Telemetry

A telemetry recorder and viewer for Automobilista 2. It receives the UDP data of the game, records each lap, and shows
the laps in a local web interface. No account and no internet connection are necessary.

## Start

```sh
cargo run --release              # then open http://127.0.0.1:8086
cargo run --release -- --demo    # a simulated car, no game necessary
```

In Automobilista 2, open **Options → System**. Set **UDP Protocol Version** to **Project CARS 2** and **UDP Frequency**
to a value from 1 to 3.

The app can run on the game computer or on a different computer in the same network. The game sends its data to the
local network on UDP port 5606. The firewall must permit this port.

| Option | Function |
| --- | --- |
| `--http 0.0.0.0:8086` | Opens the interface to other computers. There is no password, so use it only in a network that you trust. |
| `--udp-port 5606` | Changes the UDP port. |
| `--data-dir DIR` | Changes the lap folder. |

## Pages

- **Telemetry**: the track map, the traces, the delta and the corner table against a reference lap. Drag on a trace to
  zoom. Double-click to reset. Use Space to play and the arrow keys to move.
- **Live**: the current lap against your best lap.
- **Library**: all laps, with filters. Export a lap to share it, or import a lap from a different driver.

## Code

- `src/protocol.rs`: the packet parser
- `src/recorder.rs`: finds complete laps in the packet stream
- `src/store.rs`: the lap files
- `src/server.rs`: the web server and the API
- `src/demo.rs`: the simulated car
- `ui/`: the interface, which the compiler puts into the program

## Tests

```sh
cargo test                  # backend
node --test ui/tests/*.js   # frontend, no packages necessary
```

To check the style and common mistakes (`rustfmt` and `clippy`) before each commit, do this once for each clone:

```sh
git config core.hooksPath .githooks
```

The fonts in `ui/fonts` have the SIL Open Font License.

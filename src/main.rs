mod demo;
mod protocol;
mod recorder;
mod server;
mod store;

use anyhow::{Context, Result};
use clap::Parser;
use recorder::{Lap, LapMeta, Recorder};
use serde::Serialize;
use socket2::{Domain, Socket, Type};
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::broadcast;

/// Telemetry recorder and viewer for Automobilista 2.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// Address of the web interface. Use 0.0.0.0:8086 to open it from other computers.
    #[arg(long, default_value = "127.0.0.1:8086")]
    http: SocketAddr,
    /// UDP port on which the game sends its data.
    #[arg(long, default_value_t = 5606)]
    udp_port: u16,
    /// Folder for the recorded laps.
    #[arg(long)]
    data_dir: Option<PathBuf>,
    /// Use a simulated car. Demo laps go to a separate folder.
    #[arg(long)]
    demo: bool,
}

#[derive(Default, Clone, Serialize)]
struct Status {
    connected: bool,
    demo: bool,
    udp_port: u16,
    data_dir: String,
    source: Option<IpAddr>,
    /// Received packets for each packet type, 0 to 8.
    packets: [u64; 9],
    /// Packets that the app could not read.
    rejected: u64,
    #[serde(skip)]
    last_packet: Option<Instant>,
}

pub struct App {
    pub store: Mutex<store::Store>,
    pub events: broadcast::Sender<Arc<str>>,
    status: Mutex<Status>,
}

impl App {
    fn new(store: store::Store, udp_port: u16, demo: bool) -> Self {
        let data_dir = store.dir().display().to_string();
        Self {
            status: Mutex::new(Status { demo, udp_port, data_dir, ..Default::default() }),
            store: Mutex::new(store),
            events: broadcast::channel(64).0,
        }
    }

    fn status(&self) -> Status {
        let mut s = self.status.lock().unwrap().clone();
        s.connected = s.last_packet.is_some_and(|t| t.elapsed() < Duration::from_secs(12));
        s
    }

    fn save(&self, lap: Lap) -> Result<LapMeta> {
        let meta = self.store.lock().unwrap().add(lap)?;
        self.send("lap", &meta);
        Ok(meta)
    }

    fn send(&self, kind: &str, data: &impl Serialize) {
        if self.events.receiver_count() > 0 {
            let text = serde_json::json!({ "type": kind, "data": data }).to_string();
            // An error means only that no page is open.
            let _ = self.events.send(text.into());
        }
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let mut dir = match args.data_dir {
        Some(d) => d,
        None => directories::ProjectDirs::from("", "", "am-telemetry")
            .context("cannot find the home folder; use --data-dir")?
            .data_dir()
            .join("laps"),
    };
    if args.demo {
        dir = dir.join("demo");
    }
    let store = store::Store::open(dir)?;
    let socket = if args.demo { UdpSocket::bind("127.0.0.1:0")? } else { game_socket(args.udp_port)? };
    socket.set_read_timeout(Some(Duration::from_millis(500)))?;
    let port = socket.local_addr()?.port();

    let app = Arc::new(App::new(store, port, args.demo));

    let listener =
        tokio::net::TcpListener::bind(args.http).await.with_context(|| format!("cannot open {}", args.http))?;
    if args.demo {
        if app.store.lock().unwrap().laps().is_empty() {
            fill_demo_library(&app)?;
        }
        std::thread::spawn(move || run_demo(port));
    }
    let receiver = app.clone();
    std::thread::spawn(move || receive(socket, &receiver));

    println!("AM Telemetry: open http://{} in your browser", listener.local_addr()?);
    println!("Waiting for {} on UDP port {port}", if args.demo { "the demo car" } else { "Automobilista 2" });
    axum::serve(listener, server::router(app))
        // Open live pages must not stop the app from closing, so do not wait for them.
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
            std::process::exit(0);
        })
        .await?;
    Ok(())
}

fn game_socket(port: u16) -> Result<UdpSocket> {
    let s = Socket::new(Domain::IPV4, Type::DGRAM, None)?;
    // Other telemetry programs can use the same port at the same time.
    s.set_reuse_address(true)?;
    s.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)).into())
        .with_context(|| format!("cannot open UDP port {port}"))?;
    Ok(s.into())
}

/// Reads packets until the process stops.
fn receive(socket: UdpSocket, app: &App) {
    let mut recorder = Recorder::default();
    let mut buf = [0u8; 2048];
    let mut last_frame = Instant::now();
    loop {
        let mut lap = recorder.poll(now_ms());
        match socket.recv_from(&mut buf) {
            Ok((n, from)) => {
                let parsed = protocol::parse(&buf[..n]);
                {
                    let mut s = app.status.lock().unwrap();
                    match parsed {
                        Err(protocol::ParseError::TooShort) => s.rejected += 1,
                        _ => {
                            if let Some(count) = s.packets.get_mut(buf[10] as usize) {
                                *count += 1;
                            }
                            s.last_packet = Some(Instant::now());
                            s.source = Some(from.ip());
                        }
                    }
                }
                if let Ok(packet) = parsed {
                    let is_tick = matches!(packet, protocol::Packet::Timings(_));
                    lap = lap.or(recorder.handle(packet, now_ms()));
                    if is_tick && last_frame.elapsed() >= Duration::from_millis(30) {
                        last_frame = Instant::now();
                        app.send("frame", &recorder.live());
                    }
                }
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
            Err(e) => {
                eprintln!("UDP error: {e}");
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        if let Some(lap) = lap
            && let Err(e) = app.save(lap)
        {
            eprintln!("error: cannot save the lap: {e:#}");
        }
    }
}

fn run_demo(port: u16) {
    let Ok(socket) = UdpSocket::bind("127.0.0.1:0") else { return };
    let mut demo = demo::Demo::new(now_ms() as u32);
    let mut next = Instant::now();
    loop {
        for packet in demo.tick() {
            let _ = socket.send_to(&packet, ("127.0.0.1", port));
        }
        next += Duration::from_micros(16_667);
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
}

/// Drives some laps at high speed, so that the demo library is not empty.
fn fill_demo_library(app: &App) -> Result<()> {
    let (mut demo, mut recorder) = (demo::Demo::new(7), Recorder::default());
    let ticks = 60 * 60 * 9;
    let start = now_ms() - ticks * 1000 / 60;
    for i in 0..ticks {
        for bytes in demo.tick() {
            if let Ok(packet) = protocol::parse(&bytes)
                && let Some(lap) = recorder.handle(packet, start + i * 1000 / 60)
            {
                app.save(lap)?;
            }
        }
    }
    Ok(())
}

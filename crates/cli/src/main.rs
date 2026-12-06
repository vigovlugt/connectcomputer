use std::{error::Error as StdError, path::PathBuf, process::ExitCode};

use clap::{Parser, Subcommand};
use connect_computer_core::{
    Client, ClientEvent, Computer, EndpointId, Host, HostEvent, HostInfo, Port, PortMapping,
    Protocol, Result,
};
use tokio::sync::broadcast::{Receiver, error::RecvError};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[arg(
        long,
        global = true,
        value_name = "PATH",
        help = "File to load the endpoint key from, created if it does not exist"
    )]
    endpoint_key_file: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "Host this computer so others can connect to it")]
    Host {
        #[arg(
            required = true,
            value_name = "PORT[/PROTOCOL]",
            value_parser = parse_port,
            help = "Ports to expose, e.g. 25565 or 25565/tcp; the protocol defaults to tcp"
        )]
        ports: Vec<Port>,
        #[arg(
            long,
            value_name = "ENDPOINT_ID",
            help = "Only allow this client to connect; can be repeated. Without it, anyone with the endpoint id can connect"
        )]
        allow: Vec<EndpointId>,
    },
    #[command(about = "Connect to a hosted computer")]
    Connect {
        #[arg(help = "Id of the computer to connect to")]
        computer_id: EndpointId,
        #[arg(
            short = 'p',
            long = "port",
            value_name = "LOCAL:REMOTE",
            value_parser = parse_port_mapping,
            help = "Listen on LOCAL for the host's REMOTE port, e.g. 30000:25565; can be repeated. Ports without a mapping use the same local port"
        )]
        ports: Vec<PortMapping>,
    },
}

fn parse_port(value: &str) -> std::result::Result<Port, String> {
    let (number, protocol) = value.split_once('/').unwrap_or((value, "tcp"));
    let number = number
        .parse()
        .map_err(|_| format!("invalid port '{number}'"))?;
    let protocol = match protocol {
        "tcp" => Protocol::Tcp,
        "udp" => Protocol::Udp,
        _ => {
            return Err(format!(
                "invalid protocol '{protocol}', expected tcp or udp"
            ));
        }
    };
    Ok(Port { number, protocol })
}

fn parse_port_mapping(value: &str) -> std::result::Result<PortMapping, String> {
    let (local, remote) = value
        .split_once(':')
        .ok_or("expected LOCAL:REMOTE, e.g. 30000:25565")?;
    let local = local
        .parse()
        .map_err(|_| format!("invalid local port '{local}'"))?;
    let remote = remote
        .parse()
        .map_err(|_| format!("invalid remote port '{remote}'"))?;
    Ok(PortMapping { local, remote })
}

fn describe(error: &dyn StdError) -> String {
    let mut description = error.to_string();
    let mut source = error.source();
    while let Some(error) = source {
        description.push_str(&format!(": {error}"));
        source = error.source();
    }
    description
}

fn print_host_event(event: &HostEvent) {
    match event {
        HostEvent::ClientConnected { client_id } => {
            println!("client {} connected", client_id.fmt_short())
        }
        HostEvent::ClientDisconnected { client_id } => {
            println!("client {} disconnected", client_id.fmt_short())
        }
        HostEvent::ClientRejected { client_id } => {
            println!("client {client_id} rejected: not in the allow list")
        }
        HostEvent::HandshakeFailed { error } => {
            println!("client handshake failed: {}", describe(&**error))
        }
    }
}

fn print_client_event(event: &ClientEvent) {
    match event {
        ClientEvent::ForwardOpened { forward } => println!("host opened {}", forward.port),
        ClientEvent::ForwardClosed { forward } => println!("host closed {}", forward.port),
        ClientEvent::Listening {
            forward,
            local_addr,
        } => println!("forwarding {local_addr} -> {}", forward.port),
        ClientEvent::ListenFailed { forward, error, .. } => {
            println!("cannot forward {}: {}", forward.port, describe(&**error))
        }
        ClientEvent::StoppedListening {
            forward,
            local_addr,
        } => println!("stopped forwarding {local_addr} -> {}", forward.port),
        ClientEvent::StreamOpened { forward, peer } => {
            println!("{peer} -> {} opened", forward.port)
        }
        ClientEvent::StreamClosed {
            forward,
            peer,
            error,
        } => match error {
            None => println!("{peer} -> {} closed", forward.port),
            Some(error) => println!("{peer} -> {} failed: {}", forward.port, describe(&**error)),
        },
        ClientEvent::Disconnected => println!("disconnected"),
    }
}

async fn print_events<T: Clone>(mut events: Receiver<T>, print: impl Fn(&T) -> bool) {
    loop {
        match events.recv().await {
            Ok(event) => {
                if !print(&event) {
                    return;
                }
            }
            Err(RecvError::Lagged(missed)) => println!("missed {missed} events"),
            Err(RecvError::Closed) => return,
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match Computer::bind(cli.endpoint_key_file.as_deref()).await {
        Ok(computer) => {
            let result = tokio::select! {
                result = run(&computer, cli.command) => result,
                _ = tokio::signal::ctrl_c() => {
                    println!("shutting down");
                    Ok(())
                }
            };
            computer.close().await;
            result
        }
        Err(error) => Err(error),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {}", describe(&error));
            ExitCode::FAILURE
        }
    }
}

async fn run(computer: &Computer, command: Command) -> Result<()> {
    println!("endpoint id: {}", computer.id());
    match command {
        Command::Host { ports, allow } => {
            computer.online().await;
            let allowed = (!allow.is_empty()).then(|| allow.into_iter().collect());
            let mut host = Host::new(computer, ports, allowed);
            tokio::spawn(print_events(host.handle().subscribe(), |event| {
                print_host_event(event);
                true
            }));
            for forward in host.forwards() {
                println!("exposing {}", forward.port);
            }
            match host.allowed() {
                Some(allowed) => {
                    for client_id in allowed {
                        println!("allowing {client_id}");
                    }
                }
                None => {
                    println!("warning: no --allow given, anyone with the endpoint id can connect")
                }
            }
            println!("listening");
            host.run().await;
        }
        Command::Connect { computer_id, ports } => {
            println!("connecting to {}", computer_id.fmt_short());
            let client = Client::connect(computer, computer_id, ports).await?;
            println!("connected to {}", client.host_id().fmt_short());
            print_ports(client.host_info());
            let printer = tokio::spawn(print_events(client.handle().subscribe(), |event| {
                print_client_event(event);
                !matches!(event, ClientEvent::Disconnected)
            }));
            client.run().await?;
            let _ = printer.await;
        }
    }

    Ok(())
}

fn print_ports(host_info: &HostInfo) {
    let ports: Vec<String> = host_info
        .forwards
        .iter()
        .map(|forward| forward.port.to_string())
        .collect();
    println!("open ports: {}", ports.join(", "));
}

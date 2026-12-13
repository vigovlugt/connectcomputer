use std::{
    collections::HashMap,
    error::Error as StdError,
    path::{Path, PathBuf},
    process::ExitCode,
};

use clap::{ArgGroup, Parser, Subcommand};
use connectcomputer_core::{
    Client, ClientEvent, Computer, EndpointId, Host, HostEvent, HostInfo, PathKind, Port,
    PortMapping, Protocol, Result, secret_key,
};
use tokio::sync::broadcast::{Receiver, error::RecvError};

#[derive(Parser)]
#[command(name = "connectcomputer", version, about)]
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
    #[command(group(ArgGroup::new("access").required(true).args(["allow", "allow_all"])))]
    Host {
        #[arg(
            short = 'p',
            long = "port",
            required = true,
            value_name = "PORT[/PROTOCOL]",
            value_parser = parse_port,
            help = "Port to expose, e.g. 25565 or 25565/tcp; can be repeated. The protocol defaults to tcp"
        )]
        ports: Vec<Port>,
        #[arg(
            long,
            value_name = "ENDPOINT_ID",
            help = "Only allow this client to connect; can be repeated"
        )]
        allow: Vec<EndpointId>,
        #[arg(
            long,
            conflicts_with = "allow",
            help = "Allow anyone with the endpoint id to connect"
        )]
        allow_all: bool,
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
    #[command(about = "Print the endpoint id of this computer")]
    Whoami,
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

fn print_host_event(event: &HostEvent, kinds: &mut HashMap<EndpointId, PathKind>) {
    match event {
        HostEvent::ClientConnected { client } => println!("client {client} connected"),
        HostEvent::ClientDisconnected { client } => {
            kinds.remove(&client.id);
            println!("client {client} disconnected")
        }
        HostEvent::ClientPathChanged { client, path } => {
            if kinds.insert(client.id, path.kind) != Some(path.kind) {
                println!("client {client} connection: {path}")
            }
        }
        HostEvent::ClientRejected { client_id } => {
            println!("client {client_id} rejected: not in the allow list")
        }
        HostEvent::HandshakeFailed { error } => {
            println!("client handshake failed: {}", describe(&**error))
        }
    }
}

fn print_client_event(event: &ClientEvent, kind: &mut Option<PathKind>) {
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
        ClientEvent::PathChanged { path } => {
            if kind.replace(path.kind) != Some(path.kind) {
                println!("connection: {path}")
            }
        }
        ClientEvent::Disconnected => println!("disconnected"),
    }
}

async fn print_events<T: Clone>(mut events: Receiver<T>, mut print: impl FnMut(&T) -> bool) {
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
    let key_file = cli.endpoint_key_file.as_deref();
    let result = match cli.command {
        Command::Whoami => {
            secret_key::load(key_file).map(|secret_key| println!("{}", secret_key.public()))
        }
        Command::Host {
            ports,
            allow,
            allow_all,
        } => {
            with_computer(key_file, async |computer| {
                host(computer, ports, allow, allow_all).await
            })
            .await
        }
        Command::Connect { computer_id, ports } => {
            with_computer(key_file, async |computer| {
                connect(computer, computer_id, ports).await
            })
            .await
        }
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {}", describe(&error));
            ExitCode::FAILURE
        }
    }
}

async fn with_computer(
    key_file: Option<&Path>,
    command: impl AsyncFnOnce(&Computer) -> Result<()>,
) -> Result<()> {
    let computer = Computer::bind(key_file).await?;
    println!("endpoint id: {}", computer.id());
    let result = tokio::select! {
        result = command(&computer) => result,
        _ = tokio::signal::ctrl_c() => {
            println!("shutting down");
            Ok(())
        }
    };
    computer.close().await;
    result
}

async fn host(
    computer: &Computer,
    ports: Vec<Port>,
    allow: Vec<EndpointId>,
    allow_all: bool,
) -> Result<()> {
    computer.online().await;
    let allowed = (!allow_all).then(|| allow.into_iter().collect());
    let mut host = Host::new(computer, ports, allowed);
    let mut kinds = HashMap::new();
    tokio::spawn(print_events(host.handle().subscribe(), move |event| {
        print_host_event(event, &mut kinds);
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
        None => println!("allowing anyone with the endpoint id to connect"),
    }
    println!("listening");
    host.run().await;
    Ok(())
}

async fn connect(
    computer: &Computer,
    computer_id: EndpointId,
    ports: Vec<PortMapping>,
) -> Result<()> {
    println!("connecting to {}", computer_id.fmt_short());
    let client = Client::connect(computer, computer_id, ports).await?;
    println!("connected to {}", client.host().name);
    let mut kind = client.path().map(|path| path.kind);
    if let Some(path) = client.path() {
        println!("connection: {path}");
    }
    print_ports(client.host_info());
    let printer = tokio::spawn(print_events(client.handle().subscribe(), move |event| {
        print_client_event(event, &mut kind);
        !matches!(event, ClientEvent::Disconnected)
    }));
    client.run().await?;
    let _ = printer.await;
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

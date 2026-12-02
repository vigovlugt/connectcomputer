use std::path::PathBuf;

use clap::{Parser, Subcommand, ValueEnum};
use connect_computer_core::{Application, EndpointId, Protocol as CoreProtocol, Result};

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
        #[arg(help = "Port to expose")]
        port: u16,
        #[arg(help = "Protocol of the port")]
        protocol: Protocol,
    },
    #[command(about = "Connect to a hosted computer")]
    Connect {
        #[arg(help = "Id of the computer to connect to")]
        computer_id: EndpointId,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Protocol {
    Tcp,
    Udp,
}

impl From<Protocol> for CoreProtocol {
    fn from(protocol: Protocol) -> Self {
        match protocol {
            Protocol::Tcp => CoreProtocol::Tcp,
            Protocol::Udp => CoreProtocol::Udp,
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let mut app = Application::new();
    app.bind(cli.endpoint_key_file.as_deref()).await?;

    match cli.command {
        Command::Host { port, protocol } => {
            println!("endpoint id: {}", app.endpoint()?.id());
            app.online().await?;
            println!("listening");
            app.host(port, protocol.into()).await?;
        }
        Command::Connect { computer_id } => {
            println!("connecting to {computer_id}");
            app.connect(computer_id).await?;
            println!("connection closed");
        }
    }

    Ok(())
}

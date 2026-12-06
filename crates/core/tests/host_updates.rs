use std::{collections::HashSet, path::PathBuf, sync::Arc, time::Duration};

use connect_computer_core::{
    Client, ClientEvent, Computer, Error, Host, Port, PortMapping, Protocol,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::broadcast::Receiver,
    time::timeout,
};

const TIMEOUT: Duration = Duration::from_secs(30);

fn key_file(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "connect-computer-test-{}-{name}.key",
        std::process::id()
    ))
}

async fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

async fn wait_for(events: &mut Receiver<ClientEvent>, matches: impl Fn(&ClientEvent) -> bool) {
    timeout(TIMEOUT, async {
        while !matches(&events.recv().await.unwrap()) {}
    })
    .await
    .expect("timed out waiting for client event");
}

#[tokio::test(flavor = "multi_thread")]
async fn ports_open_and_close_dynamically() {
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = Port {
        number: server.local_addr().unwrap().port(),
        protocol: Protocol::Tcp,
    };
    tokio::spawn(async move {
        loop {
            let (mut tcp, _) = server.accept().await.unwrap();
            tokio::spawn(async move {
                tcp.write_all(b"hello").await.unwrap();
                let _ = tcp.read(&mut [0; 1]).await;
            });
        }
    });

    let host_computer = Computer::bind(Some(&key_file("host"))).await.unwrap();
    host_computer.online().await;
    let host = Arc::new(Host::new(&host_computer, Vec::new(), None));
    tokio::spawn({
        let host = host.clone();
        async move { host.run().await }
    });

    let client_computer = Computer::bind(Some(&key_file("client"))).await.unwrap();
    let client = Client::new(&client_computer);
    let mut events = client.subscribe();
    let session = client.connect(host_computer.id()).await.unwrap();
    assert!(session.host_info().forwards.is_empty());
    let local = free_port().await;
    let mappings = vec![PortMapping {
        local,
        remote: port.number,
    }];
    tokio::spawn(async move { session.run(&mappings).await });

    let forward = host.open_forward(port);
    wait_for(
        &mut events,
        |event| matches!(event, ClientEvent::Listening { forward: opened, .. } if opened.id == forward),
    )
    .await;

    let mut tcp = TcpStream::connect(("127.0.0.1", local)).await.unwrap();
    let mut greeting = [0; 5];
    timeout(TIMEOUT, tcp.read_exact(&mut greeting))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&greeting, b"hello");

    assert!(host.close_forward(forward));
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::StoppedListening { forward: closed, error: None, .. } if closed.id == forward)
    })
    .await;

    let read = timeout(TIMEOUT, tcp.read(&mut [0; 1])).await.unwrap();
    assert!(matches!(read, Ok(0) | Err(_)));
    assert!(TcpStream::connect(("127.0.0.1", local)).await.is_err());

    let reopened = host.open_forward(port);
    assert_ne!(reopened, forward);
    wait_for(
        &mut events,
        |event| matches!(event, ClientEvent::Listening { forward: opened, .. } if opened.id == reopened),
    )
    .await;
    let mut tcp = TcpStream::connect(("127.0.0.1", local)).await.unwrap();
    timeout(TIMEOUT, tcp.read_exact(&mut greeting))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&greeting, b"hello");

    client_computer.close().await;
    host_computer.close().await;
    let _ = std::fs::remove_file(key_file("host"));
    let _ = std::fs::remove_file(key_file("client"));
}

#[tokio::test(flavor = "multi_thread")]
async fn removed_clients_are_disconnected() {
    let host_computer = Computer::bind(Some(&key_file("allow-host"))).await.unwrap();
    host_computer.online().await;
    let host_id = host_computer.id();
    let host = Arc::new(Host::new(&host_computer, Vec::new(), None));
    tokio::spawn({
        let host = host.clone();
        async move { host.run().await }
    });

    let client_computer = Computer::bind(Some(&key_file("allow-client")))
        .await
        .unwrap();
    let client_id = client_computer.id();
    let client = Client::new(&client_computer);
    let mut events = client.subscribe();
    let session = client.connect(host_id).await.unwrap();
    tokio::spawn(async move { session.run(&[]).await });

    host.set_allowed(Some(HashSet::from([host_id])));
    wait_for(&mut events, |event| {
        matches!(
            event,
            ClientEvent::Disconnected { error: Some(error), .. }
                if matches!(**error, Error::NotAllowedByHost)
        )
    })
    .await;
    assert!(matches!(
        client.connect(host_id).await,
        Err(Error::NotAllowedByHost)
    ));

    host.set_allowed(Some(HashSet::from([client_id])));
    client.connect(host_id).await.unwrap();

    client_computer.close().await;
    host_computer.close().await;
    let _ = std::fs::remove_file(key_file("allow-host"));
    let _ = std::fs::remove_file(key_file("allow-client"));
}

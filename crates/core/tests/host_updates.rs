use std::{collections::HashSet, path::PathBuf, sync::Arc, time::Duration};

use connect_computer_core::{Application, ClientEvent, Error, Port, PortMapping, Protocol};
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

    let mut host_app = Application::new();
    host_app.bind(Some(&key_file("host"))).await.unwrap();
    host_app.online().await.unwrap();
    let host = Arc::new(host_app.host(Vec::new(), None).unwrap());
    tokio::spawn({
        let host = host.clone();
        async move { host.run().await }
    });

    let mut client_app = Application::new();
    client_app.bind(Some(&key_file("client"))).await.unwrap();
    let client = client_app.client().unwrap();
    let mut events = client.subscribe();
    let session = client
        .connect(host_app.endpoint().unwrap().id())
        .await
        .unwrap();
    assert!(session.host_info().ports.is_empty());
    let local = free_port().await;
    let mappings = vec![PortMapping {
        local,
        remote: port.number,
    }];
    tokio::spawn(async move { session.run(&mappings).await });

    host.open_port(port);
    wait_for(
        &mut events,
        |event| matches!(event, ClientEvent::Listening { remote, .. } if *remote == port),
    )
    .await;

    let mut tcp = TcpStream::connect(("127.0.0.1", local)).await.unwrap();
    let mut greeting = [0; 5];
    timeout(TIMEOUT, tcp.read_exact(&mut greeting))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&greeting, b"hello");

    host.close_port(port);
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::StoppedListening { remote, error: None, .. } if *remote == port)
    })
    .await;

    let read = timeout(TIMEOUT, tcp.read(&mut [0; 1])).await.unwrap();
    assert!(matches!(read, Ok(0) | Err(_)));
    assert!(TcpStream::connect(("127.0.0.1", local)).await.is_err());

    host.open_port(port);
    wait_for(
        &mut events,
        |event| matches!(event, ClientEvent::Listening { remote, .. } if *remote == port),
    )
    .await;
    let mut tcp = TcpStream::connect(("127.0.0.1", local)).await.unwrap();
    timeout(TIMEOUT, tcp.read_exact(&mut greeting))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&greeting, b"hello");

    client_app.close().await;
    host_app.close().await;
    let _ = std::fs::remove_file(key_file("host"));
    let _ = std::fs::remove_file(key_file("client"));
}

#[tokio::test(flavor = "multi_thread")]
async fn removed_clients_are_disconnected() {
    let mut host_app = Application::new();
    host_app.bind(Some(&key_file("allow-host"))).await.unwrap();
    host_app.online().await.unwrap();
    let host_id = host_app.endpoint().unwrap().id();
    let host = Arc::new(host_app.host(Vec::new(), None).unwrap());
    tokio::spawn({
        let host = host.clone();
        async move { host.run().await }
    });

    let mut client_app = Application::new();
    client_app
        .bind(Some(&key_file("allow-client")))
        .await
        .unwrap();
    let client_id = client_app.endpoint().unwrap().id();
    let client = client_app.client().unwrap();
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

    client_app.close().await;
    host_app.close().await;
    let _ = std::fs::remove_file(key_file("allow-host"));
    let _ = std::fs::remove_file(key_file("allow-client"));
}

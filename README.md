# connect.computer

```sh
python3 -m http.server 8000
cargo cli -- --endpoint-key-file /tmp/host.key host -p 8000/tcp --allow-all
cargo cli -- --endpoint-key-file /tmp/client.key connect <endpoint-id> -p 9000:8000
curl localhost:9000
```

```sh
./tests/integration.sh
```

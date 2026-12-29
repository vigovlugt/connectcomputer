<p align="center">
    <picture>
        <source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.svg">
        <source media="(prefers-color-scheme: light)" srcset="assets/logo.svg">
        <img alt="connectcomputer" width="600" src="assets/logo.svg">
    </picture>
</p>

<p align="center">
    <a href="https://github.com/vigovlugt/connectcomputer/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/vigovlugt/connectcomputer?label=release&labelColor=262626&color=f54900"></a>
    <a href="https://github.com/vigovlugt/connectcomputer/releases"><img alt="Total downloads" src="https://img.shields.io/github/downloads/vigovlugt/connectcomputer/total?label=downloads&labelColor=262626&color=f54900"></a>
    <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-f54900?labelColor=262626"></a>
</p>

connectcomputer is a program to share services on your computer with other people, without port forwarding. Use it to:

- Host your computer. Share your game server, web app, SSH port with other computers, without port forwarding, a public IP or a VPN
- Connect to someone else's computer. Access their ports from your own PC without a VPN
- Allow only specific people to access your services
- Connections are fully peer-to-peer instead of running through a third party service when possible, meaning connections are
  - Direct and fast
  - Private
  - Independent
- No need to create an account or sign up anywhere
- End-to-end encryption protects your data
- Comes as a desktop GUI and a CLI

**Install**

Windows: [Download the installer](https://github.com/vigovlugt/connectcomputer/releases/latest/download/connectcomputer-setup-x86_64-windows.exe)

_You may get a "Windows protected your PC" warning, but you can safely ignore it (check https://virustotal.com) by clicking "More info" and then "Run anyway"._

Linux: [GUI download](https://github.com/vigovlugt/connectcomputer/releases/latest/download/connectcomputer-gui-x86_64-linux) [CLI download](https://github.com/vigovlugt/connectcomputer/releases/latest/download/connectcomputer-cli-x86_64-linux)

**CLI usage**

- connectcomputer whoami: print your computer ID that others can connect to you by
- connectcomputer host -p 25565 --allow-all: share port 25565 with anyone who has your ID
- connectcomputer host -p 22 -p 8080 --allow `<ID>`: share ports only with specific computers
- connectcomputer connect `<ID>`: reach every port the host is sharing on localhost

**Issues**
connectcomputer does not support UDP port sharing _yet_

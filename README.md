# Nexus Launcher 0.6.0

Nexus is an independent, native Linux launcher for supported Microsoft Store PC games. It is not an official Microsoft or Xodus product.

## Install and set up

Use a 64-bit x86 Linux desktop with glibc 2.36 or newer, a web browser for Microsoft sign-in, and enough free space for the games and their runtime. Download the 0.6.0 AppImage and its checksum from [Releases](https://github.com/domsvoboda/nexus-launcher/releases). In the download folder:

```sh
sha512sum -c Nexus-0.6.0-x86_64.AppImage.sha512sum
chmod +x Nexus-0.6.0-x86_64.AppImage
./Nexus-0.6.0-x86_64.AppImage
```

If the AppImage cannot mount via FUSE, launch it with `--appimage-extract-and-run`.

Choose a games folder in the setup screen and sign in with Microsoft through the browser offered by Nexus. The launcher can download [Nexus Backend](https://github.com/domsvoboda/nexus-backend) when needed. Install **Standard Runtime** from Settings. **CachyOS Runtime** is optional. Open an eligible PC game in your library or search to start its installation.

Not every Microsoft Store PC game is supported. Downloading a title does not guarantee that it will run. This AppImage is a manual download, not an in-app upgrade from 0.5.1. Keep the 0.5.1 AppImage and your existing game and save folders intact.

## Build from source

Install rootless [Podman](https://podman.io/docs/installation) on x86-64 Linux. From a clean source checkout or an extracted source ZIP, run `bash build-appimage.sh`. The script uses a pinned Debian 12 builder and does not publish its output.

## License

MIT. See [LICENSE](LICENSE) and [Lucide notices](assets/icons/LICENSE-lucide.txt).

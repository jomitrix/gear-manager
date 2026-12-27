# Maintainer: jomi
pkgname=gear-manager
pkgver=3.0.0
pkgrel=1
pkgdesc="Gestione unificata 100% Rust nativo per periferiche desk setup (Logitech G515, Razer DeathAdder V3, Razer BlackShark V2)"
arch=('x86_64' 'aarch64')
url="https://github.com/jomi/gear-manager"
license=('MIT')
depends=('gtk4')
optdepends=(
    'openrazer-daemon: controllo DPI, polling rate e batteria per mouse Razer DeathAdder V3'
    'wireplumber: monitoraggio volume e stato microfono PipeWire per cuffie'
    'libnotify: notifiche desktop native per batteria scarica (fallback automatico su busctl)'
    'upower: lettura batteria cuffie BlackShark V2 in modalità Bluetooth'
)
makedepends=('cargo')
install=gear-manager.install

build() {
    cd "$startdir"
    # 1. Native Rust daemon & CLI (zero GTK4 linkage -> ~4.8 MB RAM in background)
    cargo build --release --locked --bin gear-manager

    # 2. Native Rust GTK4 GUI (pure IPC client, zero Python)
    cargo build --release --locked --no-default-features --features gui --bin gear-gui
}

package() {
    cd "$startdir"
    # Native Rust daemon & CLI binaries
    install -Dm755 target/release/gear-manager "$pkgdir/usr/bin/gear-manager"
    ln -sf gear-manager "$pkgdir/usr/bin/gear-daemon"
    ln -sf gear-manager "$pkgdir/usr/bin/gear-ctl"

    # Native Rust GTK4 GUI binary
    install -Dm755 target/release/gear-gui "$pkgdir/usr/bin/gear-gui"

    # Systemd user service for native autostart & supervision
    install -Dm644 gear-daemon.service "$pkgdir/usr/lib/systemd/user/gear-daemon.service"

    # Regole udev per accesso non root alle periferiche (Logitech + Razer)
    install -Dm644 70-gear-manager.rules "$pkgdir/usr/lib/udev/rules.d/70-gear-manager.rules"

    # Script di installazione udev ausiliario
    install -Dm755 install-udev.sh "$pkgdir/usr/share/gear-manager/install-udev.sh"

    # Desktop file
    install -Dm644 gear-manager.desktop "$pkgdir/usr/share/applications/gear-manager.desktop"

    # Icona applicazione
    install -Dm644 assets/icon.svg "$pkgdir/usr/share/icons/hicolor/scalable/apps/gear-manager.svg"

    # Licenza
    install -Dm644 LICENSE "$pkgdir/usr/share/licenses/$pkgname/LICENSE"
}

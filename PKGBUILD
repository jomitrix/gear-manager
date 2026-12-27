# Maintainer: jomi
pkgname=gear-manager
pkgver=2.1.0
pkgrel=3
pkgdesc="Gestione unificata periferiche desk setup (Logitech G515, Razer DeathAdder V3, Razer BlackShark V2)"
arch=('x86_64' 'aarch64')
url="https://github.com/jomi/gear-manager"
license=('MIT')
depends=('python' 'python-pyqt6')
optdepends=(
    'openrazer-daemon: controllo DPI, polling rate e batteria per mouse Razer DeathAdder V3'
    'wireplumber: monitoraggio volume e stato microfono PipeWire per cuffie'
    'libnotify: notifiche desktop native per batteria scarica (fallback automatico su busctl)'
)
makedepends=('cargo' 'python-build' 'python-installer' 'python-wheel' 'python-setuptools')
install=gear-manager.install

build() {
    cd "$startdir"
    # Build native Rust binary (daemon & CLI)
    cargo build --release --locked

    # Build Python package (pure IPC PyQt6 GUI)
    rm -rf dist build *.egg-info
    if python -c "import build" &>/dev/null; then
        python -m build --wheel --no-isolation
    else
        python setup.py build
    fi
}

package() {
    cd "$startdir"
    # Install Python GUI
    if [ -d dist ] && compgen -G "dist/*.whl" > /dev/null; then
        python -m installer --destdir="$pkgdir" dist/*.whl
    else
        python setup.py install --root="$pkgdir" --optimize=1 --skip-build
    fi

    # Install native Rust gear-manager binary & symlinks
    install -Dm755 target/release/gear-manager "$pkgdir/usr/bin/gear-manager"
    ln -sf gear-manager "$pkgdir/usr/bin/gear-daemon"
    ln -sf gear-manager "$pkgdir/usr/bin/gear-ctl"

    # Systemd user service for native autostart & supervision
    install -Dm644 gear-daemon.service "$pkgdir/usr/lib/systemd/user/gear-daemon.service"

    # Regole udev per accesso non root alle periferiche (Logitech + Razer)
    install -Dm644 70-gear-manager.rules "$pkgdir/usr/lib/udev/rules.d/70-gear-manager.rules"

    # Script di installazione udev ausiliario
    install -Dm755 install-udev.sh "$pkgdir/usr/share/gear-manager/install-udev.sh"

    # Desktop file
    install -Dm644 gear-manager.desktop "$pkgdir/usr/share/applications/gear-manager.desktop"

    # Icona applicazione
    install -Dm644 gear_manager/assets/icon.svg "$pkgdir/usr/share/icons/hicolor/scalable/apps/gear-manager.svg"

    # Licenza
    install -Dm644 LICENSE "$pkgdir/usr/share/licenses/$pkgname/LICENSE"
}

# Maintainer: jomi
pkgname=gear-manager
pkgver=2.0.0
pkgrel=1
pkgdesc="Gestione unificata periferiche desk setup (Logitech G515, Razer DeathAdder V3, Razer BlackShark V2)"
arch=('x86_64' 'aarch64')
url="https://github.com/jomi/g515-tkl-manger"
license=('MIT')
depends=('python' 'python-pyqt6')
optdepends=(
    'openrazer-daemon: supporto avanzato per mouse Razer DeathAdder'
    'python-openrazer: client OpenRazer per Python'
    'wireplumber: monitoraggio e controllo volume PipeWire per cuffie'
)
provides=('g515-manager')
conflicts=('g515-manager')
replaces=('g515-manager')
makedepends=('cargo' 'python-build' 'python-installer' 'python-wheel' 'python-setuptools')

build() {
    cd "$startdir"
    # Build native Rust binary (daemon & CLI)
    cargo build --release --locked

    # Build Python package (GUI)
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
    ln -sf gear-manager "$pkgdir/usr/bin/g515-ctl"

    # Regole udev per accesso non root alle periferiche (Logitech + Razer)
    install -Dm644 70-gear-manager.rules "$pkgdir/usr/lib/udev/rules.d/70-gear-manager.rules"
    ln -sf 70-gear-manager.rules "$pkgdir/usr/lib/udev/rules.d/70-logitech-g515.rules"

    # Script di installazione udev ausiliario
    install -Dm755 install-udev.sh "$pkgdir/usr/share/gear-manager/install-udev.sh"

    # Desktop files
    install -Dm644 gear-manager.desktop "$pkgdir/usr/share/applications/gear-manager.desktop"
    ln -sf gear-manager.desktop "$pkgdir/usr/share/applications/g515-manager.desktop"

    # Icone applicazione
    install -Dm644 gear_manager/assets/icon.svg "$pkgdir/usr/share/icons/hicolor/scalable/apps/gear-manager.svg"
    install -Dm644 gear_manager/assets/icon.svg "$pkgdir/usr/share/icons/hicolor/scalable/apps/g515-manager.svg"

    # Licenza
    install -Dm644 LICENSE "$pkgdir/usr/share/licenses/$pkgname/LICENSE"
}
